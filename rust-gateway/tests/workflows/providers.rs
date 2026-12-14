use super::{Digest, Sha256, Value, Worker, json};

const OPEN: &str = "gpt-5.4-mini";
const GOOGLE: &str = "gemini-3.1-flash-lite";
const CLAUDE: &str = "claude-haiku-4-5-20251001";
const FX: &str = "api.frankfurter.dev";
const OA: &str = "api.openai.com";
const GEM: &str = "generativelanguage.googleapis.com";
const ANT: &str = "api.anthropic.com";
fn quote() -> Value {
    json!({"body":{"base":"USD","date":"2026-12-04","rates":{"GBP":0.78,"EUR":0.92}}})
}
fn schema() -> Value {
    json!({"type":"object","properties":{"seats":{"type":"integer"}},"required":["seats"],"additionalProperties":false})
}
fn format() -> Value {
    json!({"type":"json_schema","json_schema":{"name":"seats","strict":true,"schema":schema()}})
}
fn question() -> Value {
    json!([{"role":"user","content":"Seven seats."}])
}
pub(super) fn setup() -> (Worker, String, String) {
    let mut w = Worker::start();
    let owner = format!("ch_{}", "2".repeat(64));
    w.sql(
        "INSERT INTO wallets(agency,available) VALUES('a',1000000)",
        json!([]),
    );
    w.sql(
        "INSERT INTO channel_keys(digest,agency) VALUES(?,'a')",
        json!([format!("{:x}", Sha256::digest(&owner))]),
    );
    let client = w.call(&owner, "POST", "clients", json!({"name":"demo"}), 201);
    (w, owner, client["key"].as_str().unwrap().to_owned())
}
impl Worker {
    fn script(&mut self, rows: Vec<Value>) {
        let old = self.send(json!({"script":rows}));
        assert_eq!(old["remaining"], 0);
        assert_eq!(old["requests"], json!([]));
    }
    fn captured(&mut self, hosts: &[&str]) -> Value {
        let result = self.send(json!({"script":null}));
        let rows = &result["requests"];
        assert_eq!(
            rows.as_array()
                .unwrap()
                .iter()
                .map(|v| v["host"].as_str().unwrap())
                .collect::<Vec<_>>(),
            hosts,
            "{result}"
        );
        assert_eq!(result["remaining"], 0);
        rows.clone()
    }
    fn inference(
        &mut self,
        key: &str,
        path: &str,
        body: Value,
        metadata: bool,
        status: u16,
    ) -> Value {
        let mut headers = json!({"authorization":format!("Bearer {key}"),"content-type":"application/json","x-title":"Synthetic reader"});
        if metadata {
            headers["x-channel-metadata"] = json!("enabled");
        }
        let r = self.send(
            json!({"path":format!("/v1/{path}"),"method":"POST","headers":headers,"body":body}),
        );
        assert_eq!(r["status"], status, "{r}");
        let v: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
        if let Some(id) = v["channel"]["request"].as_str() {
            assert_eq!(r["headers"]["x-channel-request-id"], id);
            if path == "messages" {
                assert_eq!(r["headers"]["request-id"], id);
            }
        }
        v
    }
}
#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn fallback_receipts_and_exports() {
    let (mut w, owner, client) = Worker::with_client();
    let key = &client;
    let body = json!({"models":[OPEN,GOOGLE],"messages":question(),"response_format":format()});
    let gemini = |id: &str, cached: u64| json!({"body":{"responseId":id,"usageMetadata":{"promptTokenCount":20,"cachedContentTokenCount":cached,"candidatesTokenCount":3,"thoughtsTokenCount":2,"totalTokenCount":25},"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":r#"{"seats":7}"#}]}}]}});
    w.script(vec![
        quote(),
        json!({"status":429,"body":{"error":{}}}),
        gemini("retry", 0),
    ]);
    let reply = w.inference(key, "chat/completions", body.clone(), false, 200);
    let requests = w.captured(&[FX, OA, GEM]);
    assert_eq!(
        requests[1]["body"]["response_format"]["json_schema"]["schema"],
        schema()
    );
    assert_eq!(
        requests[2]["body"]["generationConfig"]["responseJsonSchema"],
        schema()
    );
    let choice = &reply["choices"][0];
    assert_eq!(choice["native_finish_reason"], "STOP");
    assert_eq!(
        serde_json::from_str::<Value>(choice["message"]["content"].as_str().unwrap()).unwrap(),
        json!({"seats":7})
    );
    assert_eq!(reply["provider"], "google");
    assert!(reply["channel"].get("retained_message_indices").is_none());
    assert_eq!(reply["usage"]["prompt_tokens_details"]["cached_tokens"], 0);
    let attempts = &reply["channel"]["attempts"];
    assert_eq!(attempts[0]["outcome"], "unavailable");
    assert_eq!(attempts[1]["outcome"], "served");
    let id = reply["channel"]["request"].as_str().unwrap();
    let statement = w.get(key, "statement", 200);
    let billed = &statement["requests"];
    assert_eq!(billed.as_array().unwrap().len(), 1);
    assert_eq!(billed[0]["request"], id);
    for (group, column, expected) in [
        ("model", "model", reply["model"].as_str().unwrap()),
        ("app", "app_title", "Synthetic reader"),
        ("provider", "serving_provider", "google"),
    ] {
        let path = format!("activity?group_by={group}");
        let activity = w.get(&owner, &path, 200);
        let usage = &activity["usage"];
        assert_eq!(usage.as_array().unwrap().len(), 1);
        assert_eq!(usage[0]["requests"], 1);
        assert_eq!(usage[0]["spend"], reply["channel"]["micro_gbp"]);
        assert_eq!(usage[0][column], expected);
        for (name, found) in [("demo", true), ("unused-client", false)] {
            let filtered = w.get(&owner, &format!("{path}&client={name}"), 200);
            assert_eq!(
                filtered["usage"],
                if found { usage.clone() } else { json!([]) }
            );
            assert_eq!(filtered["started"], found);
        }
    }
    let logs = w.get(&owner, "logs?client=demo&days=1&limit=50", 200);
    let entry = logs["logs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["request"] == id)
        .unwrap();
    assert_eq!(entry["client"], "demo");
    assert_eq!(entry["status"], "Settled");
    w.get(key, "logs?client=demo", 403);
    let receipt = &w.get(key, "generation?id=retry", 200)["data"];
    assert_eq!(receipt["id"], id);
    assert_eq!(receipt["attempts"], *attempts);
    assert!(
        attempts
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["duration_ms"].as_u64().is_some())
    );
    assert_eq!(receipt["model"], reply["model"]);
    assert_eq!(receipt["settled_at"], billed[0]["recorded_at"]);
    let month = &receipt["settled_at"].as_str().unwrap()[..7];
    let csv = w.get(key, &format!("statement?format=csv&month={month}"), 200);
    let mut lines = csv.as_str().unwrap().trim_end().split("\r\n");
    assert!(
        lines
            .next()
            .unwrap()
            .ends_with(",provider_id,fx_date,gbp_per_usd,eur_per_usd,serving_provider")
    );
    let line = lines.find(|l| l.contains(id)).unwrap();
    assert!(
        line.ends_with(r#""retry","2026-12-04","0.78","0.92","google""#),
        "{line}"
    );
    assert_eq!(receipt["fx_date"], "2026-12-04");
    for (currency, rate) in [("gbp", 0.78), ("eur", 0.92)] {
        assert_eq!(receipt[format!("{currency}_per_usd")], rate);
        assert_eq!(
            receipt[format!("micro_{currency}")],
            (receipt["usd_nano"].as_f64().unwrap() * rate / 1000.).round() as u64
        );
    }
    assert_eq!(billed[0]["app_title"], "Synthetic reader");
    assert_eq!(
        w.get(key, &format!("generation?id={id}"), 200)["data"]["app_title"],
        "Synthetic reader"
    );
    assert_eq!(billed[0]["usd_nano"], 12500);
    assert_eq!(billed[0]["micro_gbp"], 10);
    assert_eq!(receipt["micro_gbp"], 10);
    assert_eq!(w.wallet(), json!([{"available":999990,"held":0}]));
    assert_eq!(
        w.get(&owner, "credits", 200),
        json!({"currency":"GBP","trial_granted_micro_gbp":0,"available_micro_gbp":999990,"held_micro_gbp":0,"settled_usage_micro_gbp":10})
    );
    for (code, retry) in [("context_length_exceeded", true), ("invalid_value", false)] {
        let mut script = vec![
            quote(),
            json!({"status":400,"body":{"error":{"code":code}}}),
        ];
        if retry {
            script.push(gemini("context", 10));
        }
        w.script(script);
        let v = w.inference(
            key,
            "chat/completions",
            body.clone(),
            false,
            if retry { 200 } else { 502 },
        );
        let requests = w.captured(if retry { &[FX, OA, GEM] } else { &[FX, OA] });
        assert_eq!(
            requests[1]["body"]["response_format"]["json_schema"]["schema"],
            schema()
        );
        if retry {
            assert_eq!(
                requests[2]["body"]["generationConfig"]["responseJsonSchema"],
                schema()
            );
            let hold = &w.get(key, "generation?id=context", 200)["data"];
            assert_eq!(hold["attempts"][0]["reason"], code);
            assert_eq!(hold["output_tokens"], 5);
            assert_eq!(hold["cached_tokens"], 10);
            assert_eq!(hold["usd_nano"], 10250);
            assert_eq!(hold["micro_gbp"], 8);
            assert_eq!(v["channel"]["micro_gbp"], 8);
            assert_eq!(v["usage"]["prompt_tokens"], 20);
            assert_eq!(v["usage"]["prompt_tokens_details"]["cached_tokens"], 10);
            assert_eq!(v["usage"]["completion_tokens"], 5);
            assert_eq!(
                v["usage"]["completion_tokens_details"]["reasoning_tokens"],
                2
            );
            assert_eq!(v["usage"]["cost"], 0.00001025);
        }
        assert_eq!(w.wallet(), json!([{"available":999982,"held":0}]));
    }
}

fn claude_result(id: &str, reason: &str, text: &str, input: u64, output: u64) -> Value {
    json!({"body":{"model":CLAUDE,"id":id,"usage":{"input_tokens":input,"output_tokens":output},"stop_reason":reason,"content":[{"type":"text","text":text}]}})
}
#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn sampling_images_and_native_reasons() {
    let (mut w, _, client) = setup();
    let key = &client;
    for (filter, expected) in [
        ("top_p", vec!["anthropic", "google"]),
        ("temperature,top_p", vec!["google"]),
    ] {
        let response = w.get(key, &format!("models?supported_parameters={filter}"), 200);
        let mut providers = response["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["owned_by"].as_str().unwrap())
            .collect::<Vec<_>>();
        providers.sort();
        assert_eq!(providers, expected);
    }
    for (t, status) in [(0., 200), (1., 200), (1.1, 400)] {
        w.call(key,"POST","routing/preview",json!({"model":"channel/auto","provider":{"only":["anthropic"]},"temperature":t,"messages":question()}),status);
    }
    for (kind, count) in [
        ("text", 3),
        ("json_object", 2),
        ("json_schema", 3),
        ("json_object,json_schema", 2),
    ] {
        assert_eq!(
            w.get(key, &format!("models?response_format={kind}"), 200)["data"]
                .as_array()
                .unwrap()
                .len(),
            count
        );
    }
    w.get(key, "models?response_format=unknown", 400);
    let mut messages: Vec<_> = (0..32)
        .map(|i| json!({"role":if i%2==0{"user"}else{"assistant"},"content":"Repeated text"}))
        .collect();
    messages.push(json!({"role":"user","content":[{"type":"text","text":"Colour?"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AQID"}}]}));
    let request =
        json!({"model":CLAUDE,"plugins":[{"id":"context-compression"}],"messages":messages});
    let plan = w.call(key, "POST", "routing/preview", request.clone(), 200);
    w.script(vec![
        quote(),
        claude_result("image", "end_turn", "Blue", 150, 2),
    ]);
    let receipt = w.inference(key, "chat/completions", request, true, 200);
    let forwarded = w.captured(&[FX, ANT]);
    let history = forwarded[1]["body"]["messages"].as_array().unwrap();
    assert_eq!(history.len(), 31);
    assert_eq!(
        history[30]["content"],
        json!([{"type":"text","text":"Colour?"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AQID"}}])
    );
    assert_eq!(receipt["usage"]["prompt_tokens"], 150);
    assert_eq!(
        receipt["channel"]["retained_message_indices"],
        plan["retained_message_indices"]
    );
    assert_eq!(receipt["choices"][0]["message"]["content"], "Blue");
    w.call(key,"POST","routing/preview",json!({"model":CLAUDE,"messages":question(),"response_format":{"type":"text"},"provider":{"require_parameters":true}}),200);
    assert!(
        w.get(key, &format!("models/{CLAUDE}"), 200)["pricing"]
            .get("input_cache_read")
            .is_none()
    );
    w.script(vec![
        quote(),
        claude_result("structured", "end_turn", r#"{"seats":7}"#, 20, 5),
    ]);
    let reply=w.inference(key,"chat/completions",json!({"model":CLAUDE,"messages":question(),"stop":"END","provider":{"require_parameters":true},"response_format":format()}),false,200);
    let requests = w.captured(&[FX, ANT]);
    assert_eq!(requests[1]["body"]["stop_sequences"], json!(["END"]));
    assert_eq!(
        requests[1]["body"]["output_config"],
        json!({"format":{"type":"json_schema","schema":schema()}})
    );
    assert_eq!(reply["choices"][0]["native_finish_reason"], "end_turn");
    assert_eq!(reply["choices"][0]["message"]["content"], r#"{"seats":7}"#);
    let mut stop = claude_result("stopped", "stop_sequence", "seven", 12, 2);
    stop["body"]["stop_sequence"] = json!("END");
    w.script(vec![quote(), stop]);
    let result=w.inference(key,"messages",json!({"model":CLAUDE,"max_tokens":24,"messages":question(),"stop_sequences":["DONE","END"]}),false,200);
    assert_eq!(
        w.captured(&[FX, ANT])[1]["body"]["stop_sequences"],
        json!(["DONE", "END"])
    );
    assert_eq!(result["stop_reason"], "stop_sequence");
    assert_eq!(result["stop_sequence"], "END");
    assert_eq!(result["content"], json!([{"type":"text","text":"seven"}]));
    let statement = w.get(key, "statement", 200);
    let rows: Vec<_> = statement["requests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["request"] == result["channel"]["request"])
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["micro_gbp"], result["channel"]["micro_gbp"]);
    for (reason, finish) in [
        ("pause_turn", "stop"),
        ("model_context_window_exceeded", "length"),
    ] {
        for path in ["messages", "responses", "chat/completions"] {
            let mut b = json!({"model":CLAUDE,"max_tokens":24,"messages":question()});
            if path == "responses" {
                b = json!({"model":CLAUDE,"max_output_tokens":24,"input":"Seven seats."});
            }
            w.script(vec![
                quote(),
                claude_result(
                    &format!("{reason}-{}", path.replace('/', "-")),
                    reason,
                    "Partial result",
                    12,
                    2,
                ),
            ]);
            let r = w.inference(key, path, b, false, 200);
            w.captured(&[FX, ANT]);
            match path {
                "messages" => {
                    assert_eq!(r["stop_reason"], reason);
                    assert_eq!(r["stop_sequence"], Value::Null);
                    assert_eq!(r["content"][0]["text"], "Partial result");
                }
                "responses" => {
                    assert_eq!(r["status"], "incomplete");
                    assert_eq!(r["incomplete_details"], json!({"reason":reason}));
                    assert_eq!(r["output"][0]["status"], "incomplete");
                    assert_eq!(r["output"][0]["content"][0]["text"], "Partial result");
                }
                _ => {
                    assert_eq!(r["choices"][0]["finish_reason"], finish);
                    assert_eq!(r["choices"][0]["native_finish_reason"], reason);
                }
            }
        }
    }
}
fn frames(events: &[Value]) -> Value {
    let text = events
        .iter()
        .map(|e| format!("data: {e}\n\n"))
        .collect::<String>();
    json!({"raw":text,"headers":{"content-type":"text/event-stream"}})
}
fn stream_chat(w: &mut Worker, key: &str, body: Value) -> Vec<Value> {
    let r=w.send(json!({"path":"/v1/chat/completions","method":"POST","body":body,"headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"}}));
    assert_eq!(r["status"], 200, "{r}");
    let events: Vec<Value> = r["text"]
        .as_str()
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data: ").filter(|v| v.starts_with('{')))
        .map(|v| serde_json::from_str(v).unwrap())
        .collect();
    let last = events.last().unwrap();
    let request = last["channel"].get("request").unwrap_or(&last["request"]);
    assert!(request.is_string(), "{last}");
    assert_eq!(*request, r["headers"]["x-channel-request-id"]);
    events
}
#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn filtered_prompts_and_partial_tool_streams() {
    let (mut w, _, client) = setup();
    let key = &client;
    for usage in [true, false] {
        for stream in [false, true] {
            let mut blocked = json!({"responseId":format!("filtered-{usage}-{stream}"),"promptFeedback":{"blockReason":"SAFETY"}});
            if usage {
                blocked["usageMetadata"] = json!({"promptTokenCount":10,"totalTokenCount":10});
            }
            w.script(vec![
                quote(),
                if stream {
                    frames(&[blocked])
                } else {
                    json!({"body":blocked})
                },
            ]);
            let body = json!({"models":[GOOGLE,OPEN],"stream":stream,"messages":question()});
            let events = if stream {
                stream_chat(&mut w, key, body)
            } else {
                vec![w.inference(
                    key,
                    "chat/completions",
                    body,
                    false,
                    if usage { 200 } else { 502 },
                )]
            };
            w.captured(&[FX, GEM]);
            let last = events.last().unwrap();
            if usage {
                assert_eq!(events[0]["choices"][0]["finish_reason"], "content_filter");
                assert_eq!(events[0]["choices"][0]["native_finish_reason"], "SAFETY");
                assert!(last["channel"]["request"].is_string());
            } else {
                assert_eq!(last["billing_status"], "pending");
                let data = &w.get(
                    key,
                    &format!("generation?id={}", last["request"].as_str().unwrap()),
                    200,
                )["data"];
                assert_eq!(data["status"], "pending");
                assert_eq!(data["micro_gbp"], Value::Null);
                assert!(data["held_micro_gbp"].as_u64().unwrap() > 0);
            }
        }
    }
    let start = |id: &str| json!({"type":"message_start","message":{"id":id,"model":CLAUDE,"content":[],"usage":{"input_tokens":12}}});
    let stop = json!({"type":"message_stop"});
    let end = json!({"type":"content_block_stop","index":0});
    for (reason, finish, sequence) in [
        ("stop_sequence", "stop", Some("END")),
        ("model_context_window_exceeded", "length", None),
    ] {
        let events = [
            start(reason),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"Seven"}}),
            end.clone(),
            json!({"type":"message_delta","delta":{"stop_reason":reason,"stop_sequence":sequence},"usage":{"output_tokens":2}}),
            stop.clone(),
        ];
        w.script(vec![quote(), frames(&events)]);
        let output = stream_chat(
            &mut w,
            key,
            json!({"model":CLAUDE,"stream":true,"messages":question()}),
        );
        w.captured(&[FX, ANT]);
        let choice = output
            .iter()
            .map(|v| &v["choices"][0])
            .find(|c| c["finish_reason"].is_string())
            .unwrap();
        assert_eq!(choice["finish_reason"], finish);
        assert_eq!(choice["native_finish_reason"], reason);
        assert_eq!(
            choice.get("native_stop_sequence").and_then(Value::as_str),
            sequence
        );
    }
    for complete in [false, true] {
        let mut events = vec![
            start(if complete {
                "complete-tool"
            } else {
                "partial-tool"
            }),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"stock-1","name":"stock","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":r#"{"quantity":"#}}),
        ];
        if complete {
            events.push(json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"7}"}}));
            events.push(end.clone());
        }
        events.push(json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":8}}));
        events.push(stop.clone());
        w.script(vec![quote(), frames(&events)]);
        let output = stream_chat(
            &mut w,
            key,
            json!({"model":CLAUDE,"stream":true,"messages":question(),"tools":[{"type":"function","function":{"name":"stock","parameters":{"type":"object","properties":{}}}}]}),
        );
        assert_eq!(
            w.captured(&[FX, ANT])[1]["body"]["tools"][0]["eager_input_streaming"],
            true
        );
        let choices: Vec<_> = output
            .iter()
            .filter_map(|v| v["choices"].as_array())
            .flatten()
            .collect();
        assert_eq!(
            choices
                .iter()
                .filter(|c| c["finish_reason"] == "tool_calls")
                .count(),
            usize::from(complete)
        );
        if complete {
            let args = choices
                .iter()
                .filter_map(|c| c["delta"]["tool_calls"][0]["function"]["arguments"].as_str())
                .collect::<String>();
            assert_eq!(
                serde_json::from_str::<Value>(&args).unwrap(),
                json!({"quantity":7})
            );
        } else {
            assert_eq!(output.last().unwrap()["billing_status"], "pending");
        }
    }
}

#[path = "tools.rs"]
mod tools;
