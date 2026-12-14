use super::{Value, Worker, json};
fn automatic() -> Value {
    json!({"model":"channel/auto","messages":[{"role":"user","content":"Hello"}]})
}
fn merge(mut body: Value, extra: Value) -> Value {
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    body
}
fn providers(plan: &Value) -> Vec<&str> {
    plan["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["provider"].as_str().unwrap())
        .collect()
}
fn no_spend(w: &mut Worker) {
    assert_eq!(w.wallet(), json!([{"available":1000000,"held":0}]));
    assert_eq!(
        w.sql("SELECT count(*) n FROM reservations", json!([]))[0]["n"],
        0
    );
    assert_eq!(w.send(json!({"provider":{}})), json!([]));
}
#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn preview_tool_and_sampling_bounds() {
    let (mut w, _, client) = Worker::with_client();
    let key = &client;
    let auto = automatic();
    let preview = |w: &mut Worker, extra: Value, status| {
        w.call(
            key,
            "POST",
            "routing/preview",
            merge(automatic(), extra),
            status,
        )
    };
    let definitions = json!([{"type":"function","function":{"name":"stock","description":"é"}}]);
    let transcript = json!([auto["messages"][0],{"role":"assistant","tool_calls":[{"id":"q","type":"function","function":{"name":"stock","arguments":"{}"}}]},{"role":"tool","tool_call_id":"q","content":"é"}]);
    for (field, mut value, pointer) in [
        ("tools", definitions, "/0/function/description"),
        ("messages", transcript, "/2/content"),
    ] {
        let text = format!("é{}", "x".repeat(4096 - value.to_string().len()));
        *value.pointer_mut(pointer).unwrap() = json!(text);
        assert_eq!(value.to_string().len(), 4096);
        preview(&mut w, json!({(field):value}), 200);
        *value.pointer_mut(pointer).unwrap() = json!(format!("{text}x"));
        preview(&mut w, json!({(field):value}), 400);
    }
    let strict = json!({"provider":{"require_parameters":true}});
    let ordinary = preview(&mut w, strict.clone(), 200);
    let null_stop = preview(&mut w, merge(strict, json!({"stop":null})), 200);
    assert_eq!(ordinary["routes"], null_stop["routes"]);
    assert!(providers(&null_stop).contains(&"openai"));
    for temperature in [0., 0.5, 2.] {
        assert_eq!(
            providers(&preview(&mut w, json!({"temperature":temperature}), 200)),
            ["google"]
        );
    }
    for t in [Value::Null, json!("0"), json!(-1), json!(2.1)] {
        preview(&mut w, json!({"temperature":t}), 400);
    }
    for stop in [
        json!([]),
        json!([""]),
        json!(123),
        json!(["a", "b", "c", "d", "e"]),
    ] {
        preview(&mut w, json!({"stop":stop}), 400);
    }
    let public = w.send(json!({"path":"/v1/endpoints/zdr","method":"GET"}));
    assert_eq!(
        serde_json::from_str::<Value>(public["text"].as_str().unwrap()).unwrap(),
        json!({"data":[]})
    );
    w.call(key, "POST", "endpoints/zdr", json!({}), 405);
    for path in ["routing/preview", "chat/completions"] {
        for policy in [json!({"region":"uk"}), json!({"zdr":true})] {
            let v = w.call(
                key,
                "POST",
                path,
                merge(automatic(), json!({"provider":policy})),
                400,
            );
            assert_eq!(v["error"], "No eligible provider");
        }
        for options in [
            json!({"tools":[{"type":"function"}]}),
            json!({"tool_choice":"required"}),
            json!({"function_call":"auto"}),
            json!({"parallel_tool_calls":true}),
            json!({"plugins":[{"id":"web"}]}),
            json!({"plugins":[{"id":"context-compression","enable":false}]}),
        ] {
            w.call(key, "POST", path, merge(automatic(), options), 400);
        }
        assert_eq!(
            w.call(
                key,
                "POST",
                path,
                merge(automatic(), json!({"provider":{"only":["anthropic"]}})),
                503
            )["error"],
            "Provider unavailable"
        );
    }
    assert_eq!(
        providers(&preview(&mut w, json!({}), 200)),
        ["google", "openai"]
    );
    assert_eq!(
        providers(&preview(
            &mut w,
            json!({"provider":{"order":["openai"],"allow_fallbacks":false}}),
            200
        )),
        ["openai"]
    );
    preview(&mut w, json!({"models":["gpt-5.4-mini"]}), 400);
    preview(
        &mut w,
        json!({"model":"gpt-5.4-mini","messages":[{"role":"developer","content":"Use British English."},auto["messages"][0]]}),
        200,
    );
    let parts = json!([{"type":"text","text":"Seven "},{"type":"text","text":"seats."}]);
    let multipart =
        |p: Value| json!({"model":"gpt-5.4-mini","messages":[{"role":"user","content":p}]});
    let good = multipart(parts.clone());
    assert_eq!(
        channel_gateway::conversation::prepare(&good).unwrap().body["messages"],
        json!([{"role":"user","content":"Seven seats."}])
    );
    preview(&mut w, good, 200);
    for invalid in [
        json!([parts[0],parts[1],{"type":"image_url","image_url":{"url":"https://example.org/x"}}]),
        json!([]),
        json!([{"type":"text","text":"ü".repeat(2049)}]),
    ] {
        preview(&mut w, multipart(invalid), 400);
    }
    no_spend(&mut w);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn preview_clock_and_messages() {
    let (mut w, _, client) = Worker::with_client();
    let key = &client;
    let cookbook = include_str!("../../../cloudflare-public/docs/cookbook.html");
    let sample = |id: &str| -> Value {
        serde_json::from_str(
            cookbook
                .split_once(id)
                .unwrap()
                .1
                .split_once("<pre><code>")
                .unwrap()
                .1
                .split_once("</code>")
                .unwrap()
                .0,
        )
        .unwrap()
    };
    let clock = sample("responses-hosted-clock");
    let plan = w.call(key, "POST", "responses/preview", clock.clone(), 200);
    assert!(!providers(&plan).is_empty());
    assert_eq!(
        plan["hosted_tool"],
        json!({"type":"openrouter:datetime","timezone":"Europe/London","max_billable_model_calls":2,"reservation_scope":"per_model_call"})
    );
    let versioned =
        |w: &mut Worker, path: &str, body: Value, version: Option<&str>, status: u16| {
            let mut headers = json!({"x-api-key":key,"content-type":"application/json"});
            if let Some(version) = version {
                headers["anthropic-version"] = json!(version);
            }
            let result = w.send(
                json!({"path":format!("/v1/{path}"),"method":"POST","headers":headers,"body":body}),
            );
            assert_eq!(result["status"], status, "{result}");
            serde_json::from_str::<Value>(result["text"].as_str().unwrap()).unwrap()
        };
    let msg = versioned(
        &mut w,
        "messages/preview",
        sample("messages-hosted-clock"),
        None,
        200,
    );
    assert!(!providers(&msg).is_empty());
    assert_eq!(msg["hosted_tool"], plan["hosted_tool"]);
    assert_eq!(
        w.call(
            key,
            "POST",
            "responses/preview",
            merge(clock, json!({"tool_choice":"none"})),
            200
        )["hosted_tool"]["max_billable_model_calls"],
        1
    );
    for path in [
        "responses/preview",
        "responses",
        "routing/preview",
        "chat/completions",
    ] {
        let body = if path.starts_with("responses") {
            json!({"model":"channel/auto","input":"What time is it?"})
        } else {
            automatic()
        };
        let error=w.call(key,"POST",path,merge(body,json!({"tools":[{"type":"openrouter:datetime","parameters":{"timezone":"Invalid/Zone"}}]})),400);
        assert!(error.to_string().contains("IANA timezone"), "{error}");
    }
    let mut body = merge(
        automatic(),
        json!({"max_tokens":16,"provider":{"only":["openai"],"max_price":{"completion":4.5}}}),
    );
    let catalogue = w.get(
        key,
        "models/user?endpoints=/v1/messages&supported_parameters=stop_sequences",
        200,
    );
    let version = &catalogue["data"][0]["anthropic_version"];
    assert_eq!(version, "2023-06-01");
    versioned(
        &mut w,
        "messages/preview",
        body.clone(),
        version.as_str(),
        200,
    );
    for path in ["messages", "messages/preview"] {
        assert_eq!(
            versioned(&mut w, path, body.clone(), Some("2026-10-21"), 400)["error"]["type"],
            "invalid_request_error"
        );
    }
    let fallback = merge(
        body.clone(),
        json!({"model":"openai/gpt-5.4-mini","models":["openai/gpt-5.4-mini","google/gemini-3.1-flash-lite"],"provider":{}}),
    );
    for (opts, expected) in [
        (json!({}), vec!["openai", "google"]),
        (json!({"only":["google"]}), vec!["google"]),
        (json!({"allow_fallbacks":false}), vec!["openai"]),
    ] {
        assert_eq!(
            providers(&w.call(
                key,
                "POST",
                "messages/preview",
                merge(fallback.clone(), json!({"provider":opts})),
                200
            )),
            expected
        );
    }
    w.call(
        key,
        "POST",
        "messages/preview",
        merge(fallback, json!({"models":[]})),
        400,
    );
    assert_eq!(
        providers(&w.call(key, "POST", "messages/preview", body.clone(), 200)),
        ["openai"]
    );
    body["provider"]["max_price"]["completion"] = json!(4.49);
    assert_eq!(
        w.call(key, "POST", "messages/preview", body, 400)["error"]["type"],
        "invalid_request_error"
    );
    no_spend(&mut w);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn catalogue_privacy_limits_and_details() {
    let (mut w, _, client) = Worker::with_client();
    let key = &client;
    let data = |w: &mut Worker, path: &str| w.get(key, path, 200)["data"].clone();
    w.get("invalid", "models/user", 401);
    assert_eq!(
        data(
            &mut w,
            "models?provider=google&supported_parameters=temperature"
        )
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["owned_by"])
        .collect::<Vec<_>>(),
        ["google"]
    );
    for filter in [
        "provider=missing",
        "zdr=true",
        "data_collection=deny",
        "region=uk",
        "region=eu",
        "region=us",
        "supported_parameters=stream_options&endpoints=/v1/responses",
    ] {
        assert_eq!(
            data(&mut w, &format!("models/count?{filter}"))["count"],
            0,
            "{filter}"
        );
    }
    for path in ["models", "models/user"] {
        for f in ["zdr=true", "data_collection=deny"] {
            assert_eq!(
                data(&mut w, &format!("{path}?output_modalities=all&{f}")),
                json!([])
            );
        }
        w.get(key, &format!("{path}?zdr=false"), 400);
        assert_eq!(
            w.get(key, &format!("{path}?data_collection=allow"), 200),
            w.get(key, path, 200)
        );
    }
    for query in [
        "data_collection=deny&data_collection=allow",
        "data_collection=false",
        "region=uk&region=us",
        "region=unknown",
        "zdr=true&zdr=false",
    ] {
        w.get(key, &format!("models?{query}"), 400);
    }
    let embeddings = w.get(key, "embeddings/models", 200);
    let embed = "openai/text-embedding-3-small";
    assert_eq!(embeddings["data"].as_array().unwrap().len(), 1);
    assert_eq!(embeddings["data"][0]["id"], embed);
    for filter in [
        "data_collection=deny",
        "zdr=true",
        "region=uk",
        "output_modalities=text",
        "offset=1",
    ] {
        assert_eq!(
            w.get(key, &format!("embeddings/models?{filter}"), 200),
            json!({"data":[]})
        );
    }
    assert_eq!(
        w.get(key, "embeddings/models?data_collection=allow", 200),
        embeddings
    );
    w.get(key, "embeddings/models?zdr=invalid", 400);
    for region in ["uk", "eu", "us"] {
        assert_eq!(
            data(
                &mut w,
                &format!("models/user?output_modalities=all&region={region}")
            ),
            json!([])
        );
    }
    for slug in ["openai/gpt-5.4-mini", embed] {
        let model = data(&mut w, &format!("model/{}", slug.replace('/', "%2F")));
        assert_eq!(model["id"], slug);
        let details = model["links"]["details"]
            .as_str()
            .unwrap()
            .strip_prefix("/v1/")
            .unwrap();
        assert_eq!(
            data(&mut w, details)["endpoints"][0]["pricing"]["prompt"],
            model["pricing"]["prompt"]
        );
    }
    w.get(key, "model/google/gpt-5.4-mini", 404);
    w.call(key, "POST", "model/openai/gpt-5.4-mini", json!({}), 405);
    for filter in [
        "output_modalities=embeddings",
        "endpoints=/v1/embeddings",
        "output_modalities=all&max_price=0.02",
    ] {
        let list = data(&mut w, &format!("models/user?{filter}"));
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!(list[0]["qualified_id"], embed);
    }
    let catalogue = data(&mut w, "models?supported_parameters=structured_outputs");
    assert_eq!(catalogue.as_array().unwrap().len(), 2);
    assert_eq!(
        data(
            &mut w,
            "models?supported_parameters=stream_options&endpoints=/v1/chat/completions"
        ),
        catalogue
    );
    assert_eq!(
        data(
            &mut w,
            "models?input_modalities=text&supported_parameters=structured_outputs"
        ),
        catalogue
    );
    for filter in [
        "input_modalities=image",
        "input_modalities=text,image",
        "input_modalities=text&input_modalities=image",
    ] {
        let list = data(&mut w, &format!("models?{filter}"));
        assert_eq!(
            list.as_array()
                .unwrap()
                .iter()
                .map(|m| m["owned_by"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["openai", "google"]
        );
    }
    for m in catalogue.as_array().unwrap() {
        for k in ["input_modalities", "output_modalities"] {
            assert_eq!(m["architecture"][k], m[k]);
        }
        let inputs = m["input_modalities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<Vec<_>>()
            .join("+");
        assert_eq!(m["architecture"]["modality"], format!("{inputs}->text"));
        let open = m["owned_by"] == "openai";
        assert_eq!(
            m["pricing"]["input_cache_read"],
            if open { "0.000000075" } else { "0.000000025" }
        );
        let short = m["id"].as_str().unwrap();
        let full = m["qualified_id"].as_str().unwrap();
        assert_eq!(
            m["limits"],
            json!({"max_completion_tokens":256,"max_content_bytes":4096,"max_turns":31,"compression_max_content_bytes":262144,"compression_max_turns":1023})
        );
        let mut endpoint = json!({"provider_name":m["owned_by"],"model_name":short,"quantization":"unknown","limits":m["limits"],"supported_parameters":m["supported_parameters"],"pricing":m["pricing"]});
        if open {
            assert_eq!(
                m["tool_limits"],
                json!({"max_definition_bytes":4096,"max_history_bytes":4096,"max_history_messages":31,"compression_max_history_messages":1023,"compression_max_history_bytes":262144})
            );
            endpoint["tool_limits"] = m["tool_limits"].clone();
        } else {
            assert!(m.get("tool_limits").is_none());
        }
        for id in [short, full, &full.replace('/', "%2F")] {
            assert_eq!(w.get(key, &format!("models/{id}"), 200), *m);
            let detail = data(&mut w, &format!("models/{id}/endpoints"));
            assert_eq!(detail["id"], short);
            assert_eq!(detail["endpoints"], json!([endpoint]));
        }
        let public = w.send(json!({"method":"GET","path":format!("/v1/models/{short}/endpoints")}));
        assert_eq!(public["status"], 200);
        let detail = serde_json::from_str::<Value>(public["text"].as_str().unwrap()).unwrap();
        assert_eq!(detail["data"]["endpoints"], json!([endpoint]));
        for (limit, status) in [(256, 200), (257, 400)] {
            w.call(
                key,
                "POST",
                "routing/preview",
                merge(automatic(), json!({"model":short,"max_tokens":limit})),
                status,
            );
        }
    }
    w.get(key, "models/unknown/endpoints", 404);
    no_spend(&mut w);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn workspace_presets_and_compression() {
    let (mut w, owner, client) = Worker::with_client();
    let key = &client;
    let post = |w: &mut Worker, path: &str, b: Value, status| w.call(key, "POST", path, b, status);
    let preview = |w: &mut Worker, b: Value, status| post(w, "routing/preview", b, status);
    let user = json!({"role":"user","content":"Test"});
    let preset = |name: &str| json!({"preset":name,"messages":[user]});
    let save = |w: &mut Worker, config: Value, status| {
        w.call(
            &owner,
            "POST",
            "presets",
            json!({"slug":"checked","config":config}),
            status,
        )
    };
    w.sql("INSERT INTO wallets(agency) VALUES('other')", json!([]));
    w.sql(
        "INSERT INTO workspace_presets VALUES('other','private','{}')",
        json!([]),
    );
    post(&mut w, "chat/completions", preset("private"), 404);
    w.get(key, "presets", 403);
    let config = json!({"model":"channel/auto","provider":{"only":["google"]},"max_tokens":16});
    save(&mut w, config.clone(), 200);
    save(
        &mut w,
        merge(config.clone(), json!({"max_tokens":257})),
        400,
    );
    let capped = json!({"model":"@preset/checked","messages":[user]});
    let response = json!({"model":"@preset/checked","input":"Count to three."});
    assert_eq!(
        post(&mut w, "responses/preview", response.clone(), 200)["max_completion_tokens"],
        16
    );
    assert_eq!(
        post(
            &mut w,
            "responses/preview",
            merge(response.clone(), json!({"max_output_tokens":8})),
            200
        )["max_completion_tokens"],
        8
    );
    let above = post(
        &mut w,
        "responses",
        merge(response, json!({"max_output_tokens":17})),
        400,
    );
    assert!(above["error"].as_str().unwrap().contains("exceeds preset"));
    assert_eq!(
        preview(&mut w, capped.clone(), 200)["max_completion_tokens"],
        16
    );
    assert_eq!(
        preview(
            &mut w,
            merge(capped.clone(), json!({"max_completion_tokens":8})),
            200
        )["max_completion_tokens"],
        8
    );
    assert_eq!(
        preview(&mut w, automatic(), 200)["max_completion_tokens"],
        256
    );
    post(
        &mut w,
        "chat/completions",
        merge(capped, json!({"max_tokens":17})),
        400,
    );
    assert_eq!(
        save(
            &mut w,
            json!({"model":"channel/auto","provider":{"region":"uk"}}),
            400
        )["error"],
        "No eligible provider"
    );
    let saved = json!({"slug":"checked","config":config});
    assert!(
        w.get(&owner, "presets", 200)["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["slug"] == "checked" && p["config"] == config)
    );
    assert_eq!(w.get(&owner, "presets?slug=checked", 200)["data"], saved);
    w.get(&owner, "presets?slug=private", 404);
    w.get(&owner, "presets?slug=checked&slug=private", 400);
    w.get(key, "presets?slug=checked", 403);
    post(
        &mut w,
        "chat/completions",
        merge(preset("private"), json!({"model":"gpt-5.4-mini"})),
        400,
    );
    w.sql(
        "INSERT INTO workspace_presets VALUES('a','local',?)",
        json!([json!({"models":["gpt-5.4-mini","gemini-3.1-flash-lite"]}).to_string()]),
    );
    w.call(
        &owner,
        "DELETE",
        "presets?slug=checked&slug=local",
        Value::Null,
        400,
    );
    for name in ["checked", "local"] {
        w.get(&owner, &format!("presets?slug={name}"), 200);
    }
    w.sql(
        "INSERT INTO workspace_provider_rules VALUES('a','[]')",
        json!([]),
    );
    for path in ["models/user", "models/user?output_modalities=embeddings"] {
        assert_eq!(w.get(key, path, 200)["data"], json!([]));
    }
    assert_eq!(
        w.get(key, "routers/user", 200)["data"][0]["models"],
        json!([])
    );
    assert!(
        !w.get(key, "routers", 200)["data"][0]["models"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    w.get("invalid", "routers/user", 401);
    assert!(
        !w.get(key, "models", 200)["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for b in [
        preset("local"),
        json!({"model":"gpt-5.4-mini","provider":{"only":["openai"]},"messages":[user]}),
    ] {
        post(&mut w, "chat/completions", b, 403);
    }
    post(
        &mut w,
        "guardrails/providers",
        json!({"providers":["openai"]}),
        403,
    );
    preview(&mut w, automatic(), 403);
    preview(&mut w, preset("local"), 403);
    no_spend(&mut w);
    w.sql(
        "UPDATE workspace_provider_rules SET providers=? WHERE agency='a'",
        json!([r#"["google"]"#]),
    );
    let temp = w.get(key, "models/user?supported_parameters=temperature", 200);
    assert_eq!(temp["data"].as_array().unwrap().len(), 1);
    assert_eq!(temp["data"][0]["owned_by"], "google");
    assert_eq!(
        w.get(key, "models/user?supported_parameters=tools", 200)["data"],
        json!([])
    );
    let alias = json!({"model":"@preset/local","messages":[user]});
    let plan = preview(&mut w, preset("local"), 200);
    assert_eq!(preview(&mut w, alias.clone(), 200), plan);
    post(
        &mut w,
        "chat/completions",
        json!({"model":"@preset/private","messages":[user]}),
        404,
    );
    preview(&mut w, merge(alias.clone(), json!({"preset":"local"})), 400);
    preview(
        &mut w,
        merge(alias, json!({"provider":{"only":["openai"]}})),
        400,
    );
    assert_eq!(
        plan["routes"],
        json!([{"model":"gemini-3.1-flash-lite","provider":"google"}])
    );
    assert_eq!(plan["maximum_hold_micro_gbp"], 10000);
    for id in ["web", "response-healing", "alignment", "armor"] {
        let err = post(
            &mut w,
            "chat/completions",
            merge(automatic(), json!({"plugins":[{"id":id}]})),
            400,
        );
        assert!(
            err["error"]
                .as_str()
                .unwrap()
                .contains("Unsupported plugin")
        );
    }
    let mut history: Vec<_> = (0..33)
        .map(|i| json!({"role":if i%2==0{"user"}else{"assistant"},"content":"Repeated text"}))
        .collect();
    let long = json!({"model":"channel/auto","instructions":"Keep units.","input":history});
    let plugins = json!([{"id":"context-compression"}]);
    let compact = merge(long.clone(), json!({"plugins":plugins}));
    let responses = |w: &mut Worker, b: Value, status| post(w, "responses/preview", b, status);
    responses(&mut w, long.clone(), 400);
    let compact_plan = responses(&mut w, compact.clone(), 200);
    let crowded = |n| {
        merge(
            compact.clone(),
            json!({"instructions":"a".repeat(n),"input":"b".repeat(64)}),
        )
    };
    let err = responses(&mut w, crowded(4084), 400);
    assert!(
        err["error"]
            .as_str()
            .unwrap()
            .contains("Shorten the opening instruction")
    );
    let truncated = responses(&mut w, crowded(4083), 200);
    assert_eq!(truncated["truncated_message_index"], 1);
    assert_eq!(truncated["original_message_bytes"], 64);
    assert_eq!(truncated["forwarded_message_bytes"], 13);
    let tight = merge(
        compact,
        json!({"input":[{"role":"user","content":"x".repeat(4096)},{"role":"assistant","content":"Seen."},{"role":"user","content":"Next?"}]}),
    );
    assert_eq!(
        responses(&mut w, tight, 200)["retained_message_indices"],
        json!([0, 3])
    );
    assert_eq!(compact_plan["messages_removed"], 2);
    let kept = &compact_plan["retained_message_indices"];
    assert_eq!(kept.as_array().unwrap().len(), 32);
    assert_eq!(
        (kept[0].as_u64(), kept[1].as_u64(), kept[31].as_u64()),
        (Some(0), Some(1), Some(33))
    );
    for enabled in [true, false] {
        let body = json!({"model":"channel/auto","max_tokens":24,"system":"Keep units.","messages":history,"plugins":[{"id":"context-compression","enabled":enabled}]});
        let msg = post(
            &mut w,
            "messages/preview",
            body,
            if enabled { 200 } else { 400 },
        );
        if enabled {
            assert_eq!(msg["retained_message_indices"], *kept);
        }
    }
    responses(
        &mut w,
        merge(
            long,
            json!({"plugins":[{"id":"context-compression","enabled":false}]}),
        ),
        400,
    );
    let compressed = preview(
        &mut w,
        json!({"preset":"local","plugins":plugins,"messages":history}),
        200,
    );
    assert_eq!(compressed["messages_removed"], 2);
    assert_eq!(
        compressed["retained_message_indices"],
        json!((0..33).filter(|i| *i != 16 && *i != 17).collect::<Vec<_>>())
    );
    let image = |text: &str| json!({"role":"user","content":[{"type":"text","text":text},{"type":"image_url","image_url":{"url":"data:image/png;base64,AQID"}}]});
    history[32] = image("What colour?");
    let image_plan = preview(
        &mut w,
        json!({"preset":"local","plugins":plugins,"messages":history}),
        200,
    );
    assert_eq!(image_plan["messages_removed"], 2);
    assert_eq!(
        image_plan["retained_message_indices"]
            .as_array()
            .unwrap()
            .last(),
        Some(&json!(32))
    );
    let error = preview(
        &mut w,
        json!({"preset":"local","plugins":plugins,"messages":[image(&"x".repeat(4097))]}),
        400,
    );
    assert_eq!(error["message_index"], 0);
    no_spend(&mut w);
}
