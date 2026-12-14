use super::*;

fn tools() -> Value {
    json!([{"type":"function","function":{"name":"stock","parameters":{"type":"object","properties":{}}}}])
}
fn assistant() -> Value {
    json!({"role":"assistant","content":null,"tool_calls":[{"id":"stock-1","type":"function","function":{"name":"stock","arguments":"{}"}}]})
}
fn result(id: &str, text: &str) -> Value {
    json!({"role":"tool","tool_call_id":id,"content":text})
}
fn auto(messages: Value) -> Value {
    json!({"model":"channel/auto","messages":messages})
}
fn completion(id: &str, message: Value, input: u64, output: u64) -> Value {
    json!({"body":{"id":id,"model":OPEN,"choices":[{"message":message,"finish_reason":if message["tool_calls"].is_array(){"tool_calls"}else{"stop"}}],"usage":{"prompt_tokens":input,"completion_tokens":output,"total_tokens":input+output}}})
}
fn balance(w: &mut Worker) -> i64 {
    let row = &w.wallet()[0];
    assert_eq!(row["held"], 0);
    row["available"].as_i64().unwrap()
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn parallel_results_and_two_turn_billing() {
    let (mut w, _, client) = setup();
    let key = &client;
    let user = question()[0].clone();
    let one = result("stock-1", "7");
    let two = result("stock-2", "19");
    let mut parallel = assistant();
    let mut call = parallel["tool_calls"][0].clone();
    call["id"] = json!("stock-2");
    parallel["tool_calls"].as_array_mut().unwrap().push(call);
    let chat = "chat/completions";
    let preview = "routing/preview";
    let mut def = tools()[0]["function"].clone();
    def["type"] = json!("function");
    w.script(vec![]);
    w.call(key,"POST","responses",json!({"model":"channel/auto","input":"Stock?","tools":[def],"tool_choice":{"type":"function","name":"stock","parallel_tool_calls":false}}),400);
    w.call(key,"POST",chat,json!({"model":"channel/auto","messages":[user],"tools":tools(),"tool_choice":{"type":"function","function":{"name":"stock","parallel_tool_calls":false}}}),400);
    let mut with_tools = auto(question());
    with_tools["tools"] = tools();
    let follow = auto(json!([user, assistant(), one]));
    for mut body in [with_tools.clone(), follow.clone()] {
        let plan = w.call(key, "POST", preview, body.clone(), 200);
        let routes = plan["routes"].as_array().unwrap();
        assert!(!routes.is_empty() && routes.iter().all(|r| r["provider"] != "google"));
        body["model"] = json!(GOOGLE);
        assert_eq!(
            w.call(key, "POST", chat, body, 400)["error"],
            "No eligible provider"
        );
    }
    let mut long = vec![json!({"role":"system","content":"Keep units"})];
    for _ in 0..16 {
        long.extend([user.clone(), json!({"role":"assistant","content":"OK"})]);
    }
    long.extend([user.clone(), parallel.clone(), two.clone(), one.clone()]);
    let plugins = json!([{"id":"context-compression"}]);
    let compressed =
        |messages: Value, p: Value| json!({"model":"channel/auto","messages":messages,"plugins":p});
    let plan = w.call(
        key,
        "POST",
        preview,
        compressed(json!(long), plugins.clone()),
        200,
    );
    assert_eq!(
        plan["retained_message_indices"],
        json!(std::iter::once(0).chain(7..37).collect::<Vec<_>>())
    );
    let mut missing = long.clone();
    missing.pop();
    let mut interrupted = missing.clone();
    interrupted.push(user.clone());
    for (messages, p, code) in [
        (json!(missing), plugins.clone(), "missing_tool_results"),
        (json!(interrupted), plugins.clone(), "missing_tool_results"),
        (json!(long), json!([]), "tool_history_limit"),
        (
            json!([user, assistant(), result("stock-1", &"x".repeat(4096))]),
            plugins.clone(),
            "tool_turn_too_large",
        ),
    ] {
        let fail = w.call(key, "POST", preview, compressed(messages, p), 400);
        assert_eq!(fail["code"], code);
        if code == "missing_tool_results" {
            assert_eq!(fail["missing_tool_call_ids"], json!(["stock-1"]));
        }
    }
    for messages in [
        json!([user, parallel, two, one]),
        json!([user, parallel, one, two]),
    ] {
        w.call(key, "POST", preview, auto(messages), 200);
    }
    for messages in [
        json!([user, parallel, one]),
        json!([user, parallel, two, two]),
        json!([user, parallel, one, user, two]),
    ] {
        w.call(key, "POST", chat, auto(messages), 400);
    }
    w.captured(&[]);
    assert_eq!(balance(&mut w), 1000000);
    with_tools["tool_choice"] = json!("required");
    w.script(vec![quote(), completion("first", assistant(), 20, 5)]);
    let first = w.inference(key, chat, with_tools, false, 200);
    assert_eq!(first["choices"][0]["message"], assistant());
    assert_eq!(w.captured(&[FX, OA])[1]["body"]["tools"], tools());
    w.script(vec![
        quote(),
        completion("last", json!({"role":"assistant","content":"7"}), 20, 5),
    ]);
    w.call(
        key,
        "POST",
        chat,
        auto(json!([user, assistant(), result("wrong", "7")])),
        400,
    );
    let last = w.inference(key, chat, follow.clone(), false, 200);
    assert_eq!(
        w.captured(&[FX, OA])[1]["body"]["messages"],
        follow["messages"]
    );
    assert_eq!(last["choices"][0]["message"]["content"], "7");
    assert_ne!(first["channel"]["request"], last["channel"]["request"]);
    assert_eq!(
        1000000 - balance(&mut w),
        first["channel"]["micro_gbp"].as_i64().unwrap()
            + last["channel"]["micro_gbp"].as_i64().unwrap()
    );
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn anthropic_tool_translation_and_strictness() {
    let (mut w, _, client) = setup();
    let key = &client;
    let chat = "chat/completions";
    let block = json!({"type":"tool_use","id":"call-1","name":"stock","input":{"sku":"A17"}});
    let mut selection = claude_result("choice", "tool_use", "", 7, 5);
    selection["body"]["content"] = json!([block]);
    w.script(vec![quote(), selection]);
    let first=w.inference(key,chat,json!({"model":CLAUDE,"messages":question(),"temperature":0,"tools":tools(),"tool_choice":"required","parallel_tool_calls":false}),false,200);
    let sent = &w.captured(&[FX, ANT])[1]["body"];
    assert_eq!(sent["temperature"], 0);
    assert_eq!(
        sent["tools"][0]["input_schema"],
        tools()[0]["function"]["parameters"]
    );
    assert!(sent["tools"][0].get("eager_input_streaming").is_none());
    assert_eq!(
        sent["tool_choice"],
        json!({"type":"any","disable_parallel_tool_use":true})
    );
    assert_eq!(first["channel"]["micro_gbp"], 25);
    assert_eq!(balance(&mut w), 999975);
    let choice = &first["choices"][0];
    assert_eq!(choice["finish_reason"], "tool_calls");
    assert_eq!(
        serde_json::from_str::<Value>(
            choice["message"]["tool_calls"][0]["function"]["arguments"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        json!({"sku":"A17"})
    );
    let user = question()[0].clone();
    let native = |content: Value| json!({"model":CLAUDE,"max_tokens":32,"messages":[user,{"role":"assistant","content":[block]},{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-1","content":content}]}]});
    for (path, body) in [
        (
            chat,
            json!({"model":CLAUDE,"top_p":0.8,"messages":[user,choice["message"],result("call-1","37")]}),
        ),
        (
            "messages",
            native(json!([{"type":"text","text":"3"},{"type":"text","text":"7"}])),
        ),
    ] {
        w.script(vec![
            quote(),
            claude_result(&path.replace('/', "-"), "end_turn", "37", 11, 2),
        ]);
        let answer = w.inference(key, path, body, false, 200);
        let sent = &w.captured(&[FX, ANT])[1]["body"];
        assert_eq!(
            sent["messages"][1],
            json!({"role":"assistant","content":[block]})
        );
        assert_eq!(
            sent["messages"][2],
            json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"call-1","content":"37"}]})
        );
        assert!(sent.get("temperature").is_none());
        if path == chat {
            assert_eq!(sent["top_p"], 0.8);
            assert_eq!(answer["choices"][0]["message"]["content"], "37");
            assert_ne!(answer["channel"]["request"], first["channel"]["request"]);
            assert_eq!(answer["channel"]["micro_gbp"], 16);
            assert_eq!(balance(&mut w), 999959);
        } else {
            assert!(sent.get("top_p").is_none());
            assert_eq!(answer["content"][0]["text"], "37");
        }
    }
    w.call(
        key,
        "POST",
        "messages",
        native(json!([{"type":"image"}])),
        400,
    );
    w.call(
        key,
        "POST",
        "routing/preview",
        json!({"model":CLAUDE,"messages":question(),"temperature":0,"top_p":0.8}),
        400,
    );
    let strict = |value: Value| json!({"model":CLAUDE,"messages":question(),"max_tokens":24,"tools":[{"name":"stock","input_schema":{"type":"object","properties":{},"additionalProperties":false},"strict":value}]});
    w.script(vec![
        quote(),
        claude_result("strict", "end_turn", "OK", 7, 1),
    ]);
    w.call(key, "POST", "messages", strict(json!("true")), 400);
    w.inference(key, "messages", strict(json!(true)), false, 200);
    assert_eq!(
        w.captured(&[FX, ANT])[1]["body"]["tools"][0]["strict"],
        true
    );
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn hosted_clock_receipts_and_failed_followup() {
    let (mut w, _, key) = setup();
    let mut first = claude_result("clock", "tool_use", "", 7, 5);
    first["body"]["content"] =
        json!([{"type":"tool_use","id":"clock1","name":"channel_datetime","input":{}}]);
    let tools = json!([{"type":"openrouter:datetime","parameters":{"timezone":"Europe/London"}}]);
    let chat = json!({"model":CLAUDE,"messages":question(),"tools":tools});
    for (path, body, pointer) in [
        (
            "chat/completions",
            chat.clone(),
            "/choices/0/message/content",
        ),
        (
            "responses",
            json!({"model":CLAUDE,"input":"What time is it?","tools":tools}),
            "/output/0/content/0/text",
        ),
        (
            "messages",
            json!({"model":CLAUDE,"messages":question(),"tools":tools,"max_tokens":64}),
            "/content/0/text",
        ),
    ] {
        let before = balance(&mut w);
        w.script(vec![
            quote(),
            first.clone(),
            quote(),
            claude_result("received", "end_turn", "Clock received", 7, 5),
        ]);
        let reply = w.inference(&key, path, body, false, 200);
        assert_eq!(reply.pointer(pointer).unwrap(), "Clock received");
        let rows = w.captured(&[FX, ANT, FX, ANT]);
        assert_eq!(rows[1]["body"]["tools"][0]["name"], "channel_datetime");
        let content = &rows[3]["body"]["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["content"][0]["content"];
        assert_eq!(
            serde_json::from_str::<Value>(content.as_str().unwrap()).unwrap()["timezone"],
            "Europe/London"
        );
        assert_eq!(reply["tool_receipts"].as_array().unwrap().len(), 2);
        for i in 0..2 {
            assert_eq!(reply["tool_receipts"][i]["micro_gbp"], 25);
        }
        assert_eq!(balance(&mut w), before - 50);
    }
    for disabled in [true, false] {
        let before = balance(&mut w);
        let mut body = chat.clone();
        let mut script = vec![quote(), first.clone()];
        if disabled {
            body["tool_choice"] = json!("none");
        } else {
            script.extend([quote(),json!({"status":429,"body":{"error":{"type":"rate_limit_error","message":"Fixture rate limit"}}})]);
        }
        w.script(script);
        let r=w.send(json!({"path":"/v1/chat/completions","method":"POST","headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"},"body":body}));
        assert_eq!(r["status"], if disabled { 502 } else { 429 }, "{r}");
        assert_eq!(r["headers"]["x-should-retry"], "false");
        let v: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
        if disabled {
            w.captured(&[FX, ANT]);
            assert_eq!(v["channel"]["micro_gbp"], 25);
        } else {
            w.captured(&[FX, ANT, FX, ANT]);
            assert_eq!(v["billing_status"], "released");
            assert_eq!(v["failed_stage"], "datetime_followup");
            assert!(
                v["message"]
                    .as_str()
                    .unwrap()
                    .contains("no additional charge")
            );
            assert_eq!(v["tool_receipts"].as_array().unwrap().len(), 1);
            assert_eq!(v["tool_receipts"][0]["micro_gbp"], 25);
            assert_ne!(v["request"], v["tool_receipts"][0]["request"]);
        }
        assert_eq!(balance(&mut w), before - 25);
    }
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn responses_replay_receipts_and_legacy_currency() {
    let (mut w, _, client) = setup();
    let key = &client;
    let user = &question()[0];
    let base = json!({"model":OPEN,"instructions":"Count.","input":"Seven seats.","max_output_tokens":32,"store":false});
    let request = |extra: Value| {
        let mut b = base.clone();
        b.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        b
    };
    let before = balance(&mut w);
    w.script(vec![]);
    for status in ["incomplete", "in_progress"] {
        let v=w.call(key,"POST","responses",request(json!({"input":[user,{"type":"function_call","status":status,"call_id":"partial","name":"price","arguments":"{}"},{"type":"function_call_output","call_id":"partial","output":"7"}]})),400);
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .contains("Only completed function calls")
        );
    }
    let plan=w.call(key,"POST","responses/preview",request(json!({"model":"channel/auto","temperature":0,"text":{"format":{"type":"json_object"}}})),200);
    assert_eq!(plan["routes"].as_array().unwrap().len(), 1, "{plan}");
    assert_eq!(plan["routes"][0]["provider"], "google");
    assert_eq!(plan["maximum_hold_micro_gbp"], 10000);
    w.call(
        key,
        "POST",
        "responses/preview",
        request(json!({"store":true})),
        400,
    );
    for extra in [
        json!({"stream":"true"}),
        json!({"store":true}),
        json!({"previous_response_id":"previous"}),
        json!({"input":[{"role":"user","content":[{"type":"input_image","image_url":"unused"}]}]}),
        json!({"text":{"format":{"type":"json_schema","name":"bad","schema":schema()}}}),
        json!({"text":{"format":{"type":"xml"}}}),
        json!({"text":{"verbosity":"high"}}),
    ] {
        w.call(key, "POST", "responses", request(extra), 400);
    }
    w.captured(&[]);
    assert_eq!(balance(&mut w), before);
    let answer = |id: &str, content: &str, n| completion(id, json!({"content":content}), n, 1);
    w.script(vec![quote(), answer("first", "7", 9)]);
    let v = w.inference(key, "responses", base.clone(), false, 200);
    let sent = &w.captured(&[FX, OA])[1]["body"];
    let system = json!({"role":"system","content":"Count."});
    assert_eq!(sent["messages"], json!([system, user]));
    assert_eq!(sent["max_completion_tokens"], 32);
    assert_eq!(v["object"], "response");
    assert_eq!(v["status"], "completed");
    assert_eq!(v["max_output_tokens"], 32);
    assert_eq!(v["usage"]["output_tokens"], 1);
    assert_eq!(v["usage"]["total_tokens"], 10);
    assert_eq!(v["output"][0]["content"][0]["text"], "7");
    assert_eq!(v["id"], v["channel"]["request"]);
    let id = v["id"].as_str().unwrap();
    let receipt = &w.get(key, &format!("generation?id={id}"), 200)["data"];
    let statement = w.get(key, "statement", 200);
    let row = &statement["requests"][0];
    assert_eq!(row["request"], id);
    assert_eq!(row["status"], "settled");
    assert_eq!(row["serving_provider"], "openai");
    assert_eq!(receipt["serving_provider"], "openai");
    assert_eq!(row["held_micro_gbp"], 0);
    assert_eq!(row["micro_gbp"], receipt["micro_gbp"]);
    assert_eq!(receipt["micro_gbp"], v["channel"]["micro_gbp"]);
    for currency in ["usd_nano", "micro_eur"] {
        assert_eq!(statement[format!("total_{currency}")], row[currency]);
        assert!(row[currency].is_number());
    }
    w.script(vec![quote(), answer("second", "14", 15)]);
    let next=w.inference(key,"responses",request(json!({"input":[user,v["output"][0],{"role":"user","content":[{"type":"input_text","text":"Double that."}]}]})),false,200);
    assert_eq!(next["output"][0]["content"][0]["text"], "14");
    assert_ne!(next["id"], id);
    assert_eq!(
        w.captured(&[FX, OA])[1]["body"]["messages"],
        json!([system,user,{"role":"assistant","content":"7"},{"role":"user","content":"Double that."}])
    );
    w.script(vec![quote(), answer("schema", r#"{"seats":7}"#, 30)]);
    let structured=w.inference(key,"responses",request(json!({"text":{"format":{"type":"json_schema","name":"seats","strict":true,"schema":schema()}}})),false,200);
    assert_eq!(
        w.captured(&[FX, OA])[1]["body"]["response_format"],
        format()
    );
    assert_eq!(
        serde_json::from_str::<Value>(
            structured["output"][0]["content"][0]["text"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        json!({"seats":7})
    );
    let all = w.get(key, "statement", 200);
    for currency in ["usd_nano", "micro_eur"] {
        let sum: i64 = all["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r[currency].as_i64().unwrap())
            .sum();
        assert_eq!(all[format!("total_{currency}")], sum);
    }
    w.sql("DELETE FROM request_eur_fx WHERE request=?", json!([id]));
    let historical = w.get(key, "statement", 200);
    assert_eq!(historical["total_micro_eur"], Value::Null);
    assert_eq!(historical["total_usd_nano"], all["total_usd_nano"]);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn malformed_tool_billing_and_completed_result_replay() {
    let (mut w, _, client) = setup();
    let key = &client;
    let before = balance(&mut w);
    let mut bad = assistant();
    bad["tool_calls"][0]["function"]["arguments"] = json!("{");
    w.script(vec![quote(), completion("bad", bad, 12, 3)]);
    let r=w.send(json!({"path":"/v1/messages","method":"POST","headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"},"body":{"model":OPEN,"messages":question(),"max_tokens":32,"tools":[{"name":"stock","input_schema":{"type":"object"}}]}}));
    assert_eq!(r["status"], 502, "{r}");
    assert_eq!(r["headers"]["x-should-retry"], "false");
    let failed: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
    assert_eq!(r["headers"]["request-id"], failed["channel"]["request"]);
    assert_eq!(failed["code"], "invalid_provider_tool_call");
    assert_eq!(failed["billing_status"], "settled");
    w.captured(&[FX, OA]);
    let statement = w.get(key, "statement", 200);
    let bills = statement["requests"].as_array().unwrap();
    assert_eq!(bills.len(), 1);
    assert_eq!(bills[0]["request"], failed["request"]);
    assert_eq!(bills[0]["micro_gbp"], failed["channel"]["micro_gbp"]);
    assert_eq!(bills[0]["micro_gbp"], before - balance(&mut w));
    let user = &question()[0];
    let mut tool = tools()[0]["function"].clone();
    tool["type"] = json!("function");
    w.script(vec![quote(), completion("start", assistant(), 12, 3)]);
    let start=w.inference(key,"responses",json!({"model":OPEN,"input":user["content"],"tools":[tool],"tool_choice":{"type":"function","name":"stock"}}),false,200);
    let sent = &w.captured(&[FX, OA])[1]["body"];
    assert_eq!(sent["tools"], tools());
    assert_eq!(
        sent["tool_choice"],
        json!({"type":"function","function":{"name":"stock"}})
    );
    assert_eq!(start["status"], "completed");
    assert_eq!(start["output"].as_array().unwrap().len(), 1);
    let call = &start["output"][0];
    assert_eq!(call["type"], "function_call");
    assert_eq!(call["call_id"], "stock-1");
    let follow = json!({"model":OPEN,"input":[user,call,{"type":"function_call_output","call_id":"stock-1","status":"completed","output":[{"type":"input_text","text":"Quantity"},{"type":"input_text","text":"7"}]}]});
    let before = balance(&mut w);
    w.script(vec![]);
    let mut image = follow.clone();
    image["input"][2]["output"] = json!([{"type":"input_image","image_url":"example"}]);
    w.call(key, "POST", "responses", image, 400);
    let mut partial = follow.clone();
    partial["input"][2]["status"] = json!("incomplete");
    let mut stateful = follow.clone();
    stateful["previous_response_id"] = start["id"].clone();
    for (body, error) in [
        (partial, "completed function results"),
        (stateful, "stateless"),
    ] {
        let v = w.call(key, "POST", "responses", body, 400);
        assert!(v["error"].as_str().unwrap().contains(error), "{v}");
    }
    w.captured(&[]);
    assert_eq!(balance(&mut w), before);
    w.script(vec![
        quote(),
        completion("finish", json!({"content":"7"}), 12, 3),
    ]);
    let end = w.inference(key, "responses", follow, false, 200);
    assert_eq!(
        w.captured(&[FX, OA])[1]["body"]["messages"],
        json!([user, assistant(), result("stock-1", "Quantity\n7")])
    );
    assert_eq!(end["output"][0]["content"][0]["text"], "7");
    assert_ne!(start["channel"]["request"], end["channel"]["request"]);
}
