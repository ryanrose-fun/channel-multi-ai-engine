use channel_gateway::{
    conversation::prepare,
    provider::{ROUTES, Route},
    stream::Decoder,
};
use serde_json::{Value as V, json};
fn route(provider: &str) -> Route {
    *ROUTES.iter().find(|r| r.provider == provider).unwrap()
}
fn question() -> V {
    json!({"role":"user","content":"hi"})
}
fn history() -> V {
    json!({"messages":[question(),{"role":"assistant","content":null,"tool_calls":[
 {"id":"f","type":"function","function":{"name":"foo","arguments":"{}"}},
 {"id":"g","type":"function","function":{"name":"bar","arguments":"{\"n\":1}"}}]},
 {"role":"tool","tool_call_id":"g","content":"bad","is_error":true},
 {"role":"tool","tool_call_id":"f","content":"ok"}]})
}
#[test]
fn parallel_tool_results() {
    let mut b = history();
    let claude = route("anthropic").payload(&b).unwrap();
    let openai = route("openai").payload(&b).unwrap();
    assert_eq!(claude["messages"][1]["content"][1]["input"]["n"], 1);
    assert_eq!(claude["messages"][2]["content"][0]["is_error"], true);
    assert_eq!(claude["messages"][2]["content"][1]["tool_use_id"], "f");
    assert_eq!(
        serde_json::from_str::<V>(openai["messages"][2]["content"].as_str().unwrap()).unwrap(),
        json!({"content":"bad","is_error":true})
    );
    assert!(route("google").payload(&b).is_err());
    b["messages"].as_array_mut().unwrap().pop();
    let err = prepare(&b).err().unwrap();
    assert_eq!(err["code"], "missing_tool_results");
    assert_eq!(err["missing_tool_call_ids"], json!(["f"]));
    b["messages"][1]["tool_calls"][1]["id"] = json!("f");
    assert!(prepare(&b).is_err());
}
#[test]
fn tool_settings() {
    let mut b = json!({"messages":[question()],"tools":[{"type":"function","function":{"name":"foo","strict":true}}],"tool_choice":{"type":"function","function":{"name":"foo"}},"parallel_tool_calls":false,"stream":true});
    let payload = route("anthropic").payload(&b).unwrap();
    assert_eq!(payload["tools"][0]["eager_input_streaming"], true);
    assert_eq!(
        payload["tool_choice"],
        json!({"type":"tool","name":"foo","disable_parallel_tool_use":true})
    );
    assert_eq!(route("openai").payload(&b).unwrap()["tools"], b["tools"]);
    for (k, v) in [
        ("parallel_tool_calls", json!(1)),
        (
            "tool_choice",
            json!({"type":"function","function":{"name":"bar"}}),
        ),
        ("tools", json!([b["tools"][0], b["tools"][0]])),
    ] {
        let mut bad = b.clone();
        bad[k] = v;
        assert!(prepare(&bad).is_err())
    }
    b["tools"][0]["function"]["description"] = json!("£".repeat(2048));
    assert!(prepare(&b).is_err())
}
#[test]
fn compression_keeps_complete_exchanges() {
    let turns = (0..33)
        .map(|i| json!({"role":if i%2==0{"user"}else{"assistant"},"content":i.to_string()}))
        .collect::<Vec<_>>();
    let mut b = json!({"messages":turns});
    assert!(prepare(&b).is_err());
    b["plugins"] = json!([{"id":"context-compression"},{"id":"auto-router"}]);
    let p = prepare(&b).unwrap();
    assert_eq!(p.info["messages_removed"], 2);
    assert_eq!(p.body["messages"][16]["content"], "18");
    assert_eq!(p.body["plugins"], json!([{"id":"auto-router"}]));
    b["messages"] =
        json!([{"role":"developer","content":"12345"},{"role":"user","content":"🍏".repeat(1500)}]);
    let p = prepare(&b).unwrap();
    let s = p.body["messages"][1]["content"].as_str().unwrap();
    assert!(s.len() <= 4091 && s.contains("[...]") && s.starts_with('🍏') && s.ends_with('🍏'));
    assert_eq!(p.info["original_message_bytes"], 6000);
    let mut b = history();
    b["messages"][0]["content"] = json!("x".repeat(4100));
    b["plugins"] = json!([{"id":"context-compression"}]);
    assert_eq!(prepare(&b).err().unwrap()["code"], "tool_turn_too_large");
    b["messages"]
        .as_array_mut()
        .unwrap()
        .extend([json!({"role":"assistant","content":"done"}), question()]);
    assert_eq!(
        prepare(&b).unwrap().info["retained_message_indices"],
        json!([5])
    );
}
#[test]
fn image_and_sampling() {
    let mut b = json!({"messages":[{"role":"user","content":[{"type":"text","text":"hi"},{"type":"image_url","image_url":{"url":"data:image/png;base64,YQ=="}}]}],"temperature":0.3,"stop":"END"});
    assert_eq!(
        route("anthropic").payload(&b).unwrap()["messages"][0]["content"][1]["source"]["data"],
        "YQ=="
    );
    assert_eq!(
        route("google").payload(&b).unwrap()["contents"][0]["parts"][1]["inlineData"]["mimeType"],
        "image/png"
    );
    assert!(route("openai").payload(&b).is_err());
    b["top_p"] = json!(0.2);
    assert!(route("anthropic").payload(&b).is_err());
    for key in ["temperature", "top_p", "stop"] {
        b.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(
        route("openai").payload(&b).unwrap()["messages"][0]["content"][1]["image_url"]["detail"],
        "low"
    );
    b["messages"][0]["content"][1]["image_url"]["url"] = json!("https://example.org/image");
    assert_eq!(prepare(&b).err().unwrap()["message_index"], 0)
}
#[test]
fn schema_and_format() {
    let mut b = json!({"messages":[question()],"response_format":{"type":"json_schema","json_schema":{"name":"example","strict":true,"schema":{"type":"object","additionalProperties":false}}}});
    let schema = &b["response_format"]["json_schema"]["schema"];
    assert_eq!(
        &route("google").payload(&b).unwrap()["generationConfig"]["responseJsonSchema"],
        schema
    );
    assert_eq!(
        &route("anthropic").payload(&b).unwrap()["output_config"]["format"]["schema"],
        schema
    );
    b["response_format"]["json_schema"]["strict"] = json!(false);
    assert!(route("openai").payload(&b).is_err());
}
#[test]
fn streamed_tool_arguments_reassembled() {
    let mut d = Decoder::default();
    let r = route("anthropic");
    let mut args = String::new();
    for v in [
        json!({"type":"message_start","message":{"id":"a","usage":{"input_tokens":2},"content":[]}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"tool","name":"lookup","input":{}}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"n\":"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"2}"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":3}}),
        json!({"type":"message_stop"}),
    ] {
        if let Some(chunk) = d.event(r, &v.to_string()).unwrap() {
            args.push_str(
                chunk["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"]
                    .as_str()
                    .unwrap_or_default(),
            )
        }
    }
    let c = d.finish(r, "anthropic").unwrap().data["choices"][0].clone();
    assert_eq!(args, "{\"n\":2}");
    assert_eq!(c["finish_reason"], "tool_calls");
    assert_eq!(c["message"]["tool_calls"][0]["function"]["arguments"], args);
    assert!(c["message"]["content"].is_null());
}

#[test]
fn developer_instruction_must_be_first_and_unique() {
    let developer = json!({"role":"developer","content":"Use British English."});
    let system = json!({"role":"system","content":"Use British English."});
    let prepared = prepare(&json!({"messages":[developer,question()]})).unwrap();
    assert_eq!(prepared.body["messages"], json!([system, question()]));
    for messages in [
        json!([question(), developer, question()]),
        json!([system, developer, question()]),
    ] {
        assert!(prepare(&json!({"messages":messages})).is_err());
    }
}
