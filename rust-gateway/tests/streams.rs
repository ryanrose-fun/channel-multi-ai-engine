use channel_gateway::{
    provider::{Events, ROUTES, Route},
    stream::Decoder,
};
use serde_json::json;
fn route(provider: &str) -> Route {
    *ROUTES.iter().find(|r| r.provider == provider).unwrap()
}
#[test]
fn openai_events() {
    let r = route("openai");
    let mut decoder = Decoder::default();
    let mut parser = Events::default();
    let mut received = Vec::new();
    for v in [
        json!({"id":"fixture","model":r.model,"choices":[{"delta":{"content":"£"}}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call","function":{"name":"f","arguments":"{"}}]}}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"-1","function":{"arguments":"}"}}]},"finish_reason":"tool_calls"}]}),
        json!({"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":8}}),
    ] {
        for byte in format!("data: {v}\r\n\r\n").as_bytes() {
            for record in parser.feed(&[*byte]).unwrap() {
                if let Some(chunk) = decoder.event(r, &record).unwrap() {
                    received.push(chunk)
                }
            }
        }
    }
    parser.finish().unwrap();
    assert_eq!(received.len(), 3);
    decoder.event(r, "[DONE]").unwrap();
    let result = decoder.finish(r, "openai").unwrap();
    assert_eq!(result.nano, 43500);
    let turn = &result.data["choices"][0]["message"];
    assert_eq!(turn["content"], "£");
    assert_eq!(turn["tool_calls"][0]["id"], "call-1");
    assert_eq!(turn["tool_calls"][0]["function"]["arguments"], "{}");
}
#[test]
fn incomplete_or_missing_usage_is_never_billable() {
    let r = route("openai");
    for (done, usage) in [(true, false), (false, true)] {
        let mut d = Decoder::default();
        let mut v = json!({"id":"x","choices":[{"delta":{"content":"a"},"finish_reason":"stop"}]});
        if usage {
            v["usage"] = json!({"prompt_tokens":12,"completion_tokens":2})
        }
        d.event(r, &v.to_string()).unwrap();
        if done {
            d.event(r, "[DONE]").unwrap();
        }
        assert!(d.finish(r, "openai").is_err())
    }
    let mut d = Decoder::default();
    assert!(
        d.event(
            route("anthropic"),
            r#"{"type":"content_block_stop","index":0}"#
        )
        .is_err()
    );
}
#[test]
fn gemini_thought_tokens_are_counted_but_hidden() {
    let r = route("google");
    let mut d = Decoder::default();
    let v = json!({"responseId":"x","candidates":[{"content":{"parts":[{"text":"hidden","thought":true},{"text":"public"}]},"finishReason":"MAX_TOKENS"}],"usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":2,"thoughtsTokenCount":4,"totalTokenCount":9}});
    let c = d.event(r, &v.to_string()).unwrap().unwrap();
    assert_eq!(c["choices"][0]["delta"]["content"], "public");
    assert_eq!(c["choices"][0]["finish_reason"], "length");
    let result = d.finish(r, "google").unwrap();
    assert_eq!(result.output, 6);
    assert_eq!(result.data["choices"][0]["message"]["content"], "public");
}
#[test]
fn claude_requires_final_usage_and_stop() {
    let r = route("anthropic");
    let mut d = Decoder::default();
    for v in [
        json!({"type":"message_start","message":{"id":"a","usage":{"input_tokens":2},"content":[]}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}),
        json!({"type":"message_stop"}),
    ] {
        d.event(r, &v.to_string()).unwrap();
    }
    let result = d.finish(r, "anthropic").unwrap();
    assert_eq!(result.data["choices"][0]["message"]["content"], "ok");
    assert_eq!(result.nano, 17000);
}
