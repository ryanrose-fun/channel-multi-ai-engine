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

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn throttled_fallback_and_scoped_embeddings() {
    let (mut w, owner, client) = setup();
    let key = &client;
    let before = balance(&mut w);
    let busy =
        |delay: &str| json!({"status":429,"headers":{"Retry-After":delay},"body":{"error":{}}});
    w.script(vec![quote(), busy("5"), busy("12")]);
    let r=w.send(json!({"path":"/v1/chat/completions","method":"POST","headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"},"body":{"models":[OPEN,GOOGLE],"messages":question()}}));
    assert_eq!(r["status"], 429, "{r}");
    assert_eq!(r["headers"]["retry-after"], "12");
    let failure: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
    assert_eq!(r["headers"]["x-channel-request-id"], failure["request"]);
    assert_eq!(failure["code"], "provider_rate_limited");
    assert_eq!(failure["billing_status"], "released");
    assert_eq!(
        failure["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["status"].clone())
            .collect::<Vec<_>>(),
        vec![json!(429), json!(429)]
    );
    w.captured(&[FX, OA, GEM]);
    assert_eq!(balance(&mut w), before);
    w.script(vec![]);
    let model = "text-embedding-3-small";
    let policy =
        |name: &str| json!({"providers":["openai"],"models":[name],"zdr":false,"tools":false});
    w.call(key, "POST", "guardrails/workspace", policy(model), 403);
    w.call(&owner, "POST", "guardrails/workspace", policy(model), 200);
    let data = w.get(key, "models/user?output_modalities=all", 200)["data"].clone();
    assert_eq!(data.as_array().unwrap().len(), 1);
    assert_eq!(data[0]["id"], model);
    assert_eq!(
        data[0]["limits"],
        json!({"max_inputs":64,"max_input_bytes":32768,"max_dimensions":1536})
    );
    assert_eq!(
        w.get(key, "providers/user", 200)["data"],
        json!([{"slug":"openai","name":"OpenAI","models":[],"embedding_models":[model]}])
    );
    assert_eq!(
        w.send(json!({"path":"/v1/providers/user","method":"GET","headers":{}}))["status"],
        401
    );
    assert_eq!(
        w.get(key, "routers/user", 200)["data"],
        json!([{"id":"channel/auto","strategy":"price","supported_cost_tiers":["low"],"available":false,"models":[]}])
    );
    w.call(
        key,
        "POST",
        "chat/completions",
        json!({"model":OPEN,"messages":question()}),
        403,
    );
    for invalid in [
        json!({"model":model,"input":vec!["x";65]}),
        json!({"model":model,"input":"é".repeat(16384)+"x"}),
        json!({"model":model,"input":"x","dimensions":1537}),
    ] {
        w.call(key, "POST", "embeddings", invalid, 400);
    }
    let plan = w.call(
        key,
        "POST",
        "embeddings/preview",
        json!({"model":model,"input":["First private text","Second private text"],"dimensions":2}),
        200,
    );
    assert_eq!(plan["input_count"], 2);
    assert_eq!(plan["dimensions"], 2);
    assert_eq!(plan["maximum_hold_micro_gbp"], 2000);
    assert!(!plan.to_string().contains("private text"));
    w.call(
        key,
        "POST",
        "embeddings/preview",
        json!({"model":model,"input":"private","provider":{"zdr":true}}),
        400,
    );
    for restriction in json!([{"data_collection":"deny"},{"zdr":true},{"data_collection":"invalid"},{"zdr":"false"},{"only":["google"]},{"only":["openai"],"ignore":["openai"]},{"only":[]},{"ignore":["unknown"]},{"max_price":{"prompt":0.019}},{"max_price":{"prompt":"0.02"}},{"max_price":{}},{"max_price":{"request":-1}}]).as_array().unwrap(){
 w.call(key,"POST","embeddings",json!({"model":model,"input":"private","provider":restriction}),400);
 }
    w.captured(&[]);
    assert_eq!(balance(&mut w), before);
    for base64 in [false, true] {
        let input = json!(["First example", "Second example"]);
        let mut body = json!({"model":model,"input":input,"dimensions":2,"provider":{"only":["openai"],"ignore":["google"],"data_collection":"allow","zdr":false,"max_price":{"prompt":0.02,"completion":0,"request":0}}});
        if base64 {
            body["encoding_format"] = json!("base64");
        }
        w.script(vec![quote(),json!({"headers":{"x-request-id":format!("req_embedding_{base64}")},"body":{"model":model,"data":[{"index":1,"embedding":[0,1]},{"index":0,"embedding":[1,0]}],"usage":{"prompt_tokens":1000,"total_tokens":1000}}})]);
        let v = w.call(key, "POST", "embeddings", body, 200);
        let sent = &w.captured(&[FX, OA])[1];
        assert_eq!(sent["path"], "/v1/embeddings");
        assert_eq!(sent["body"]["input"], input);
        for i in 0..2 {
            assert_eq!(v["data"][i]["index"], i);
            assert_eq!(v["data"][i]["object"], "embedding");
            let vector = &v["data"][i]["embedding"];
            if base64 {
                assert_eq!(vector, ["AACAPwAAAAA=", "AAAAAAAAgD8="][i]);
            } else {
                for j in 0..2 {
                    assert_eq!(vector[j].as_f64(), Some(if i == j { 1.0 } else { 0.0 }));
                }
            }
        }
        assert_eq!(v["channel"]["usd_nano"], 20000);
        let statement = w.get(key, "statement", 200);
        let rows: Vec<_> = statement["requests"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["request"] == v["channel"]["request"])
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["micro_gbp"], 16);
    }
    w.script(vec![]);
    w.call(
        key,
        "POST",
        "embeddings",
        json!({"model":model,"input":"invalid","encoding_format":"hex"}),
        400,
    );
    w.call(&owner, "POST", "guardrails/workspace", policy(OPEN), 200);
    for path in ["embeddings", "embeddings/preview"] {
        w.call(
            key,
            "POST",
            path,
            json!({"model":model,"input":"denied"}),
            403,
        );
    }
    w.captured(&[]);
    assert_eq!(balance(&mut w), before - 32);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn agency_trial_checkout_and_review() {
    // The outbound fixture emulates the merchant. Sandbox bindings deliberately
    // prohibit mixing real provider credentials with sandbox credits.
    let mut w = Worker::configured(&["--two-providers"]);
    let start = w.send(json!({"path":"/auth/oauth/google/start","method":"GET"}));
    assert_eq!(start["status"], 303);
    let url = start["headers"]["location"].as_str().unwrap();
    assert!(url.starts_with("https://accounts.google.com/"));
    let state = url
        .split_once("state=")
        .unwrap()
        .1
        .split('&')
        .next()
        .unwrap();
    let ticket = start["headers"]["set-cookie"]
        .as_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let callback=w.send(json!({"path":format!("/auth/oauth/google/callback?state={state}&code=a%2Bb"),"method":"GET","headers":{"cookie":ticket}}));
    assert_eq!(
        callback["headers"]["location"], "https://local.test/workspace",
        "{callback}"
    );
    let token = callback["headers"]["set-cookie"]
        .as_str()
        .unwrap()
        .split_once("__Host-channel=")
        .unwrap()
        .1
        .split(';')
        .next()
        .unwrap();
    let session = |w: &mut Worker, path: &str, body: Value, status: u16| {
        let mut req = json!({"path":format!("/v1/{path}"),"method":"GET","headers":{"cookie":format!("__Host-channel={token}"),"content-type":"application/json","origin":"https://local.test"}});
        if !body.is_null() {
            req["method"] = json!("POST");
            req["body"] = body;
        }
        let r = w.send(req);
        assert_eq!(r["status"], status, "{r}");
        serde_json::from_str::<Value>(r["text"].as_str().unwrap()).unwrap()
    };
    let credit = |w: &mut Worker| {
        session(w, "credits", Value::Null, 200)["available_micro_gbp"]
            .as_i64()
            .unwrap()
    };
    let client = session(&mut w, "clients", json!({"name":"Stationery"}), 201);
    let key = client["key"].as_str().unwrap();
    assert!(
        key.starts_with("ch_")
            && key.len() == 67
            && key[3..].bytes().all(|c| c.is_ascii_hexdigit())
    );
    assert_eq!(
        w.get(key, "key", 200)["data"],
        json!({"client":"Stationery","scope":"client","is_management_key":false,"expires_at":null})
    );
    session(&mut w, "clients", json!({"name":"Stationery"}), 409);
    w.get(key, "credits", 403);
    let document = "Purchase order PO-204, revision B. Deliver 24 cartons of A4 paper at £18.50 per carton to the central print room by 14 March. The earlier draft listed 30 cartons. Freight is included. VAT is excluded. Return the order reference, net value and delivery deadline.";
    let body = json!({"models":[OPEN,GOOGLE],"messages":[{"role":"user","content":document}]});
    let answer = "PO-204 revision B: £444.00 net, delivery by 14 March.";
    let busy = json!({"status":429,"body":{"error":{"message":"rate limit"}}});
    assert_eq!(credit(&mut w), 250000);
    for i in 0..3 {
        if i == 1 {
            let remaining = credit(&mut w);
            let order = session(&mut w, "checkout", json!({"credit_pence":2000}), 200);
            assert_eq!(
                w.send(json!({"order":"mock-0","patch":{"state":"completed"}}))["amount"],
                2090
            );
            for _ in 0..2 {
                session(
                    &mut w,
                    &format!("checkout?order={}", order["id"].as_str().unwrap()),
                    Value::Null,
                    200,
                );
            }
            assert_eq!(credit(&mut w), remaining + 20000000);
        }
        let before = credit(&mut w);
        let fallback = i == 2;
        if fallback {
            w.script(vec![quote(),busy.clone(),json!({"body":{"responseId":"google","usageMetadata":{"promptTokenCount":80,"candidatesTokenCount":20,"totalTokenCount":100},"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":answer}]}}]}})]);
        } else {
            w.script(vec![
                quote(),
                completion(
                    &format!("oa{i}"),
                    json!({"role":"assistant","content":answer}),
                    80,
                    20,
                ),
            ]);
        }
        let v = w.inference(key, "chat/completions", body.clone(), false, 200);
        let sent = w.captured(if fallback { &[FX, OA, GEM] } else { &[FX, OA] });
        for req in sent.as_array().unwrap().iter().skip(1) {
            assert!(req["body"].to_string().contains("PO-204"));
        }
        assert_eq!(v["choices"][0]["message"]["content"], answer);
        assert_eq!(v["choices"][0]["finish_reason"], "stop");
        assert_eq!(v["provider"], if fallback { "google" } else { "openai" });
        let id = v["channel"]["request"].as_str().unwrap();
        let statement = w.get(key, "statement", 200);
        let rows: Vec<_> = statement["requests"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["request"] == id)
            .collect();
        assert_eq!(rows.len(), 1);
        let row = rows[0];
        let debit = before - credit(&mut w);
        assert!(debit > 0);
        assert_eq!(row["micro_gbp"], debit);
        assert_eq!(v["channel"]["micro_gbp"], debit);
        assert_eq!(row["status"], "settled");
        assert_eq!(row["held_micro_gbp"], 0);
        assert_eq!(row["serving_provider"], v["provider"]);
        let attempts: Vec<_> = row["routing_attempts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| json!([a["provider"], a["outcome"]]))
            .collect();
        assert_eq!(
            json!(attempts),
            if fallback {
                json!([["openai", "unavailable"], ["google", "served"]])
            } else {
                json!([["openai", "served"]])
            }
        );
        let receipt = &w.get(key, &format!("generation?id={id}"), 200)["data"];
        assert_eq!(receipt["attempts"], row["routing_attempts"]);
        assert_eq!(receipt["micro_gbp"], debit);
    }
    let statement = w.get(key, "statement", 200);
    let rows = statement["requests"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.iter()
            .map(|r| r["request"].as_str().unwrap())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        3
    );
    assert_eq!(statement["total_held_micro_gbp"], 0);
    let remaining = credit(&mut w);
    assert_eq!(
        remaining + statement["total_micro_gbp"].as_i64().unwrap(),
        20250000
    );
    w.script(vec![quote(),busy,json!({"status":503,"headers":{"Retry-After":"15"},"body":{"error":{"code":503,"status":"UNAVAILABLE","message":"This model is currently experiencing high demand."}}})]);
    let r=w.send(json!({"path":"/v1/chat/completions","method":"POST","headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"},"body":body}));
    assert_eq!(r["status"], 503, "{r}");
    assert_eq!(r["headers"]["retry-after"], "15");
    w.captured(&[FX, OA, GEM]);
    let v: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
    assert_eq!(v["code"], "model_high_demand");
    assert_eq!(v["billing_status"], "released");
    assert_eq!(credit(&mut w), remaining);
    let statement = w.get(key, "statement", 200);
    let row = statement["requests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["request"] == v["request"])
        .unwrap();
    assert_eq!(row["status"], "released");
    assert_eq!(row["micro_gbp"], 0);
    assert_eq!(row["held_micro_gbp"], 0);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn early_delivery_usage_and_cancellation() {
    let (mut w, _, key) = setup();
    w.call(&key,"POST","routing/preview",json!({"model":OPEN,"messages":question(),"stream":true,"stream_options":{"include_usage":1}}),400);
    for (cancel, usage) in [
        (false, Some(true)),
        (false, Some(false)),
        (false, None),
        (true, Some(true)),
    ] {
        let mut body = json!({"model":OPEN,"messages":question(),"stream":true,"provider":{"require_parameters":true}});
        if let Some(value) = usage {
            body["stream_options"] = json!({"include_usage":value});
        }
        let before = balance(&mut w);
        let r=w.send(json!({"stream":"open","method":"POST","path":"/v1/chat/completions","headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"},"body":body}));
        assert_eq!(r["status"], 200, "{r}");
        assert!(
            r["headers"]["content-type"]
                .as_str()
                .unwrap()
                .starts_with("text/event-stream")
        );
        assert!(r["text"].as_str().unwrap().contains("hello"));
        let id = r["headers"]["x-channel-request-id"].as_str().unwrap();
        let settled = |w: &mut Worker| {
            w.sql(
                "SELECT actual FROM settlements WHERE request=?",
                json!([id]),
            )
        };
        assert_eq!(settled(&mut w), json!([]));
        let tail = w.send(json!({"stream":if cancel{"cancel"}else{"finish"}}));
        if !cancel {
            let text = tail.as_str().unwrap();
            assert_eq!(text.contains("\"usage\""), usage.unwrap_or(true));
            if usage.unwrap_or(true) {
                assert!(text.contains("\"prompt_tokens\":20"));
            }
            assert!(
                text.contains(id) && text.ends_with("data: [DONE]\n\n"),
                "{text}"
            );
        }
        for _ in 0..100 {
            if settled(&mut w) != json!([]) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(settled(&mut w), json!([{"actual":26}]));
        assert_eq!(balance(&mut w), before - 26);
    }
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn rejection_details_do_not_enable_fallback() {
    let (mut w, _, key) = setup();
    let before = balance(&mut w);
    w.script(vec![]);
    for kind in ["input_audio", "video_url", "file"] {
        let v = w.call(
            &key,
            "POST",
            "chat/completions",
            json!({"model":OPEN,"messages":[{"role":"user","content":[{"type":kind}]}]}),
            400,
        );
        assert!(v["error"].as_str().unwrap().contains(kind), "{v}");
    }
    w.captured(&[]);
    for (param, reason) in [
        (
            "messages[0].content",
            json!("invalid_parameter:messages[0].content"),
        ),
        ("private text", Value::Null),
    ] {
        w.script(vec![
            quote(),
            json!({"status":400,"body":{"error":{"param":param,"message":"private text"}}}),
        ]);
        let v = w.call(
            &key,
            "POST",
            "chat/completions",
            json!({"models":[OPEN,GOOGLE],"messages":question()}),
            502,
        );
        w.captured(&[FX, OA]);
        assert_eq!(v["billing_status"], "released");
        assert_eq!(v["attempts"][0]["outcome"], "rejected");
        assert_eq!(v["attempts"][0]["reason"], reason);
        assert!(!v.to_string().contains("private text"));
    }
    for (status, reason) in [
        (401, "provider_authentication_failed"),
        (402, "provider_payment_required"),
    ] {
        w.script(vec![quote(), json!({"status":status,"body":{"error":{}}})]);
        let v = w.call(
            &key,
            "POST",
            "chat/completions",
            json!({"model":CLAUDE,"messages":question()}),
            502,
        );
        w.captured(&[FX, ANT]);
        assert_eq!(v["attempts"][0]["reason"], reason);
        assert_eq!(v["billing_status"], "released");
    }
    assert_eq!(balance(&mut w), before);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn dashboard_fallback_drill() {
    let (mut w, _, key) = Worker::configured(&["--flash35"]).seed_client();
    let google = "gemini-3.5-flash-lite";
    let token = "c".repeat(64);
    let digest = format!("{:x}", Sha256::digest(&token));
    let mut req = json!({"path":"/v1/chat/completions","method":"POST","headers":{"content-type":"application/json","authorization":format!("Bearer {key}"),"x-channel-fallback-test":"openai-429"},"body":{"models":[OPEN,google],"messages":question()}});
    let before = balance(&mut w);
    w.script(vec![]);
    assert_eq!(w.send(req.clone())["status"], 403);
    w.sql("INSERT INTO wallets(agency) VALUES('other')", json!([]));
    w.sql(
        "INSERT INTO sessions VALUES(?,'other',unixepoch()+120)",
        json!([digest]),
    );
    req["headers"]["cookie"] = json!(format!("__Host-channel={token}"));
    assert_eq!(w.send(req.clone())["status"], 403);
    w.sql(
        "UPDATE sessions SET agency='a',expires=unixepoch()-1 WHERE digest=?",
        json!([digest]),
    );
    assert_eq!(w.send(req.clone())["status"], 403);
    w.sql(
        "UPDATE sessions SET expires=unixepoch()+120 WHERE digest=?",
        json!([digest]),
    );
    for (pointer, value) in [
        ("/body/models", json!([google, OPEN])),
        ("/headers/x-channel-fallback-test", json!("invalid")),
        ("/path", json!("/v1/routing/preview")),
    ] {
        let mut invalid = req.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        assert_eq!(w.send(invalid)["status"], 400);
    }
    let mut stream = req.clone();
    stream["body"]["stream"] = json!(true);
    assert_eq!(w.send(stream)["status"], 400);
    w.captured(&[]);
    assert_eq!(balance(&mut w), before);
    w.script(vec![quote(),json!({"body":{"responseId":"drill","usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":5,"totalTokenCount":25},"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":"OK"}]}}]}})]);
    let r = w.send(req);
    assert_eq!(r["status"], 200, "{r}");
    let sent = w.captured(&[FX, GEM]);
    assert!(sent[1]["path"].as_str().unwrap().contains(google));
    let v: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
    let attempts = &v["channel"]["attempts"];
    assert_eq!(attempts[0]["status"], 429);
    assert_eq!(attempts[0]["reason"], "simulated_openai_429");
    assert_eq!(attempts[0]["outcome"], "unavailable");
    assert_eq!(attempts[1]["provider"], "google");
    assert_eq!(attempts[1]["outcome"], "served");
    assert_eq!(v["channel"]["micro_gbp"], 14);
    assert_eq!(balance(&mut w), before - 14);
    assert_eq!(
        w.get(&key, "statement", 200)["requests"][0]["routing_attempts"],
        *attempts
    );
}
