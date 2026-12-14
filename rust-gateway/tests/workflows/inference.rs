use super::{Value, Worker, json, post, reply};
const CHAT: &str = "chat/completions";
const MODEL: &str = "gpt-5.4-mini";
const CLAUDE: &str = "claude-haiku-4-5-20251001";
const GEMINI: &str = "gemini-3.1-flash-lite";
fn messages() -> Value {
    json!([{"role":"user","content":"test"}])
}
fn lookup() -> Value {
    json!({"name":"lookup","parameters":{"type":"object","properties":{"item":{"type":"string"}}}})
}
fn balance(w: &mut Worker, owner: &str) -> i64 {
    w.get(owner, "credits", 200)["available_micro_gbp"]
        .as_i64()
        .unwrap()
}
fn charge(channel: &Value) -> i64 {
    channel["micro_gbp"].as_i64().unwrap()
}
fn preview(w: &mut Worker, key: &str, body: Value, status: u16) -> Value {
    w.call(key, "POST", "routing/preview", body, status)
}
fn calls(w: &mut Worker, settings: Value) -> Value {
    w.send(json!({"provider":settings}))
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn extraction_validation_and_billed_schema_failures() {
    let (mut w, owner, key) = Worker::start().seed_client();
    let task = json!({"model":MODEL,"input":r#"{"quantity":5}"#,"schema":{"type":"object","additionalProperties":false,"required":["quantity"],"properties":{"quantity":{"type":"integer"}}}});
    let initial = balance(&mut w, &owner);
    let path = "extractions";
    calls(&mut w, json!({}));
    w.call(&owner, "POST", path, task.clone(), 403);
    let mut invalid = task.clone();
    invalid["schema"]["required"] = json!(["missing"]);
    w.call(&key, "POST", path, invalid, 400);
    let mut invalid = task.clone();
    invalid["provider"] = json!([]);
    w.call(&key, "POST", path, invalid, 400);
    assert_eq!(calls(&mut w, json!({})), json!([]));
    let extracted = w.call(&key, "POST", path, task.clone(), 200);
    assert_eq!(extracted["output"]["quantity"], 5);
    assert_eq!(extracted["usage"]["total_tokens"], 24);
    assert_eq!(
        extracted["usage"]["prompt_tokens_details"]["cached_tokens"],
        0
    );
    assert_eq!(charge(&extracted["channel"]), 26);
    for input in [
        "bad",
        r#"{"quantity":3.5}"#,
        r#"{"quantity":5,"extra":true}"#,
    ] {
        let mut req = post(&key, path, task.clone());
        req["body"]["input"] = json!(input);
        let response = w.send(req);
        let data = reply(&response, 502);
        assert_eq!(response["headers"]["x-should-retry"], "false");
        assert_eq!(charge(&data["channel"]), 26);
        assert_eq!(
            data["channel"]["request"].as_str().unwrap(),
            response["headers"]["x-channel-request-id"]
        );
    }
    assert_eq!(balance(&mut w, &owner), initial - 4 * 26);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn tool_preview_and_anthropic_history() {
    let (mut w, owner, key) = Worker::start().seed_client();
    let tool = json!({"type":"function","function":lookup()});
    let body = json!({"messages":messages(),"model":CLAUDE,"tools":[tool],"tool_choice":{"type":"function","function":{"name":"lookup"}},"parallel_tool_calls":false});
    calls(&mut w, json!({}));
    let plan = preview(
        &mut w,
        &key,
        json!({"models":[MODEL,GEMINI],"messages":messages(),"tools":[tool]}),
        200,
    );
    assert_eq!(plan["routes"].as_array().unwrap().len(), 1);
    assert_eq!(plan["routes"][0]["provider"], "openai");
    let mut duplicate = body.clone();
    duplicate["tools"] = json!([tool, tool]);
    preview(&mut w, &key, duplicate, 400);
    let mut sampling = body.clone();
    sampling["temperature"] = json!(0.2);
    sampling["top_p"] = json!(0.4);
    preview(&mut w, &key, sampling, 400);
    preview(
        &mut w,
        &key,
        json!({"model":MODEL,"messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":"https://example.test/img"}},{"type":"text","text":"question"}]}]}),
        400,
    );
    let compressed = preview(
        &mut w,
        &key,
        json!({"model":MODEL,"messages":[{"role":"user","content":"£".repeat(3000)}],"plugins":[{"id":"context-compression"}]}),
        200,
    );
    assert_eq!(compressed["original_message_bytes"], 6000);
    assert!(compressed["forwarded_message_bytes"].as_u64().unwrap() <= 4096);
    assert_eq!(compressed["retained_message_indices"], json!([0]));
    assert_eq!(calls(&mut w, json!({})), json!([]));
    let first = w.call(&key, "POST", CHAT, body, 200);
    assert_eq!(first["choices"][0]["finish_reason"], "tool_calls");
    let mut history = messages();
    history
        .as_array_mut()
        .unwrap()
        .push(first["choices"][0]["message"].clone());
    calls(&mut w, json!({}));
    let initial = balance(&mut w, &owner);
    let missing = w.call(
        &key,
        "POST",
        CHAT,
        json!({"model":CLAUDE,"messages":history}),
        400,
    );
    assert_eq!(missing["missing_tool_call_ids"], json!(["x"]));
    assert_eq!(balance(&mut w, &owner), initial);
    assert_eq!(calls(&mut w, json!({})), json!([]));
    history
        .as_array_mut()
        .unwrap()
        .push(json!({"role":"tool","tool_call_id":"x","content":"ok"}));
    let second = w.call(
        &key,
        "POST",
        CHAT,
        json!({"model":CLAUDE,"messages":history}),
        200,
    );
    assert_eq!(second["choices"][0]["message"]["content"], "received");
}
#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn hosted_clock_receipts_and_rejected_followup() {
    let (mut w, owner, key) = Worker::start().seed_client();
    let clock = json!({"model":MODEL,"messages":messages(),"tools":[{"type":"openrouter:datetime","parameters":{"timezone":"Asia/Kathmandu"}}]});
    calls(&mut w, json!({}));
    let plan = preview(&mut w, &key, clock.clone(), 200);
    assert_eq!(plan["hosted_tool"]["max_billable_model_calls"], 2);
    let mut disabled = clock.clone();
    disabled["tool_choice"] = json!("none");
    assert_eq!(
        preview(&mut w, &key, disabled, 200)["hosted_tool"]["max_billable_model_calls"],
        1
    );
    let mut streaming = clock.clone();
    streaming["stream"] = json!(true);
    preview(&mut w, &key, streaming, 400);
    let mut invalid = clock.clone();
    invalid["tools"][0]["parameters"]["timezone"] = json!("Invalid/Place");
    preview(&mut w, &key, invalid, 400);
    assert_eq!(calls(&mut w, json!({})), json!([]));
    let initial = balance(&mut w, &owner);
    let answer = w.call(&key, "POST", CHAT, clock.clone(), 200);
    assert_eq!(answer["choices"][0]["message"]["content"], "clock received");
    let receipts = answer["tool_receipts"].as_array().unwrap();
    assert_eq!(receipts.len(), 2);
    assert_ne!(receipts[0]["request"], receipts[1]["request"]);
    assert_eq!(
        balance(&mut w, &owner),
        initial - receipts.iter().map(charge).sum::<i64>()
    );
    let response = w.call(
        &key,
        "POST",
        "responses",
        json!({"model":MODEL,"input":"hi","tools":clock["tools"]}),
        200,
    );
    assert_eq!(response["tool_receipts"].as_array().unwrap().len(), 2);
    assert_eq!(
        response["output"][0]["content"][0]["text"],
        "clock received"
    );
    calls(&mut w, json!({"rejectClock":true}));
    let before = balance(&mut w, &owner);
    let failed = w.call(&key, "POST", CHAT, clock, 429);
    assert_eq!(failed["failed_stage"], "datetime_followup");
    assert_eq!(failed["billing_status"], "released");
    assert_eq!(failed["tool_receipts"].as_array().unwrap().len(), 1);
    assert_eq!(
        balance(&mut w, &owner),
        before - charge(&failed["tool_receipts"][0])
    );
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn locked_defaults_retry_attribution_and_hold_expiry() {
    let (mut w, owner, key) = Worker::start().seed_client();
    let settings = json!({"model":"channel/auto","locked":true,"sort":"","cost_tier":"low","allowed_models":["google/*"],"excluded_models":[]});
    let path = "routing/settings";
    calls(&mut w, json!({}));
    w.call(&key, "POST", path, settings.clone(), 403);
    w.call(&owner, "POST", path, settings, 200);
    assert_eq!(w.get(&owner, path, 200)["settings"]["locked"], true);
    let automatic = preview(&mut w, &key, json!({"messages":messages()}), 200);
    assert_eq!(automatic["routes"][0]["provider"], "google");
    assert!(
        automatic["routing_decision"]["price_comparison"][0]["estimated_cost_usd_nano"]
            .as_u64()
            .unwrap()
            > 0
    );
    preview(
        &mut w,
        &key,
        json!({"messages":messages(),"model":"channel/auto","plugins":[{"id":"auto-router"}]}),
        400,
    );
    let multi = json!({"messages":messages(),"models":[MODEL,GEMINI]});
    let with_provider = |provider: Value| {
        let mut value = multi.clone();
        value["provider"] = provider;
        value
    };
    for provider in [json!({"zdr":true}), json!({"max_price":{"prompt":0}})] {
        preview(&mut w, &key, with_provider(provider), 400);
    }
    let ordered = preview(
        &mut w,
        &key,
        with_provider(json!({"order":["google"]})),
        200,
    );
    assert_eq!(ordered["routes"][0]["provider"], "google");
    let single = with_provider(json!({"allow_fallbacks":false}));
    assert_eq!(
        preview(&mut w, &key, single.clone(), 200)["routes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    w.call(
        &key,
        "POST",
        "messages/preview",
        json!({"model":MODEL,"messages":messages(),"max_tokens":8}),
        200,
    );
    w.call(
        &key,
        "POST",
        "responses/preview",
        json!({"input":"test","models":multi["models"]}),
        200,
    );
    assert_eq!(calls(&mut w, json!({"status":429})), json!([]));
    let initial = balance(&mut w, &owner);
    let mut req = post(&key, CHAT, multi.clone());
    req["headers"]["x-channel-metadata"] = json!("enabled");
    let answer = reply(&w.send(req), 200);
    let channel = &answer["channel"];
    assert_eq!(channel["provider"], "google");
    assert_eq!(channel["routing_decision"]["max_provider_attempts"], 2);
    assert_eq!(channel["attempts"][0]["retry_after_seconds"], 7);
    assert_eq!(channel["attempts"].as_array().unwrap().len(), 2);
    assert_eq!(channel["attempts"][0]["outcome"], "unavailable");
    assert_eq!(channel["attempts"][1]["outcome"], "served");
    let expected = initial - charge(channel);
    assert_eq!(balance(&mut w, &owner), expected);
    assert_eq!(
        calls(&mut w, json!({"status":429})),
        json!([
            "api.frankfurter.dev",
            "api.openai.com",
            "generativelanguage.googleapis.com"
        ])
    );
    let limited = w.call(&key, "POST", CHAT, single, 429);
    assert_eq!(limited["code"], "provider_rate_limited");
    let one = json!(["api.frankfurter.dev", "api.openai.com"]);
    assert_eq!(calls(&mut w, json!({"status":429,"demand":true})), one);
    let mut req = post(&key, CHAT, multi.clone());
    req["headers"]["x-openrouter-title"] = json!(" Channel test ");
    req["headers"]["x-title"] = json!("fallback");
    let busy = reply(&w.send(req), 503);
    assert_eq!(busy["code"], "model_high_demand");
    assert_eq!(busy["billing_status"], "released");
    let waits: Vec<_> = busy["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["retry_after_seconds"].as_u64().unwrap())
        .collect();
    assert_eq!(waits, [7, 15]);
    assert_eq!(
        w.sql(
            "SELECT title FROM request_apps WHERE request=?",
            json!([busy["request"]])
        )[0]["title"],
        "Channel test"
    );
    assert_eq!(balance(&mut w, &owner), expected);
    calls(&mut w, json!({"status":500}));
    let pending = w.call(&key, "POST", CHAT, multi, 502);
    assert_eq!(pending["billing_status"], "pending");
    assert_eq!(
        pending["attempts"].as_array().unwrap().last().unwrap()["outcome"],
        "uncertain"
    );
    assert_eq!(calls(&mut w, json!({})), one);
    w.sql(
        "UPDATE reservations SET recorded_at=datetime('now','-11 minutes') WHERE request=?",
        json!([pending["request"]]),
    );
    w.send(json!({"ticks":1}));
    assert_eq!(balance(&mut w, &owner), expected);
}

fn stream(w: &mut Worker, key: &str, path: &str, mut body: Value) -> (String, String) {
    body["stream"] = json!(true);
    let r = w.send(post(key, path, body));
    assert_eq!(r["status"], 200, "{r}");
    assert!(
        r["headers"]["content-type"]
            .as_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let id = r["headers"]["x-channel-request-id"].as_str().unwrap();
    assert!(!id.is_empty());
    (id.to_owned(), r["text"].as_str().unwrap().to_owned())
}
fn frames(text: &str) -> Vec<Value> {
    text.trim()
        .split("\n\n")
        .map(|frame| serde_json::from_str(frame.split_once("data: ").unwrap().1).unwrap())
        .collect()
}
#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn streamed_chat_and_response_events() {
    let (mut w, owner, key) = Worker::start().seed_client();
    for model in [MODEL, CLAUDE, GEMINI] {
        let initial = balance(&mut w, &owner);
        let (id, text) = stream(
            &mut w,
            &key,
            CHAT,
            json!({"model":model,"messages":messages(),"stream_options":{"include_usage":false}}),
        );
        let mut chunks = frames(text.trim_end().strip_suffix("\n\ndata: [DONE]").unwrap());
        let last = chunks.pop().unwrap();
        assert_eq!(last["channel"]["request"], id);
        assert!(last.get("usage").is_none());
        let content: String = chunks
            .iter()
            .filter_map(|chunk| chunk["choices"][0]["delta"]["content"].as_str())
            .collect();
        assert_eq!(content, "hello world");
        assert_eq!(balance(&mut w, &owner), initial - charge(&last["channel"]));
    }
    let mut tool = lookup();
    tool["type"] = json!("function");
    let (_, text) = stream(
        &mut w,
        &key,
        "responses",
        json!({"model":MODEL,"input":"hi","tools":[tool]}),
    );
    let events = frames(&text);
    assert_eq!(
        events
            .iter()
            .map(|e| e["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "response.created",
            "response.in_progress",
            "response.output_item.added",
            "response.function_call_arguments.delta",
            "response.function_call_arguments.done",
            "response.output_item.done",
            "response.completed"
        ]
    );
    let output = &events.last().unwrap()["response"]["output"][0];
    assert_eq!(output["arguments"], "{}");
    assert_eq!(output["call_id"], "abc");
    let (_, text) = stream(
        &mut w,
        &key,
        "responses",
        json!({"model":MODEL,"input":"hi"}),
    );
    let events = frames(&text);
    assert_eq!(events[0]["type"], "response.created");
    let last = events.last().unwrap();
    assert_eq!(last["type"], "response.completed");
    assert_eq!(
        last["response"]["output"][0]["content"][0]["text"],
        "hello world"
    );
    assert_eq!(last["response"]["usage"]["total_tokens"], 24);
    w.call(
        &key,
        "POST",
        CHAT,
        json!({"model":MODEL,"messages":messages(),"stream_options":{}}),
        400,
    );
    w.call(&key,"POST",CHAT,json!({"model":MODEL,"messages":messages(),"stream":true,"stream_options":{"include_usage":1}}),400);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn cancelled_stream_settles_and_broken_stream_expires_once() {
    let (mut w, owner, key) = Worker::start().seed_client();
    let body = json!({"model":MODEL,"messages":messages(),"stream":true});
    let mut req = post(&key, CHAT, body.clone());
    req["stream"] = json!("cancelImmediately");
    let cancelled = w.send(req);
    assert_eq!(cancelled["status"], 200);
    assert!(
        cancelled["headers"]["content-type"]
            .as_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let settled = |w: &mut Worker, id: &str| {
        w.sql(
            "SELECT actual FROM settlements WHERE request=?",
            json!([id]),
        )
    };
    let id = cancelled["headers"]["x-channel-request-id"]
        .as_str()
        .unwrap();
    for _ in 0..50 {
        if settled(&mut w, id) != json!([]) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(settled(&mut w, id), json!([{"actual":26}]));
    calls(&mut w, json!({"interrupt":true}));
    let (id, text) = stream(&mut w, &key, CHAT, body);
    assert!(text.contains(r#""billing_status":"pending""#));
    assert_eq!(settled(&mut w, &id), json!([]));
    w.send(json!({"ticks":1}));
    assert_eq!(settled(&mut w, &id), json!([]));
    let held = balance(&mut w, &owner);
    let maximum = w.sql(
        "SELECT maximum FROM reservations WHERE request=?",
        json!([id]),
    )[0]["maximum"]
        .as_i64()
        .unwrap();
    w.sql(
        "UPDATE reservations SET recorded_at=datetime('now','-11 minutes') WHERE request=?",
        json!([id]),
    );
    w.send(json!({"ticks":2}));
    assert_eq!(balance(&mut w, &owner), held + maximum);
    assert_eq!(settled(&mut w, &id), json!([{"actual":0}]));
}
