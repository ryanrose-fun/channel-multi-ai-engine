use super::*;
fn response(body: J, opts: V) -> Result {
    new(global("Response"), &[body, js(&opts)])
}
fn data(body: V) -> Result {
    call(&global("Response"), "json", &[js(&body)])
}
fn status(body: V, code: u16, headers: V) -> Result {
    call(
        &global("Response"),
        "json",
        &[js(&body), js(&json!({"status":code,"headers":headers}))],
    )
}
fn auth(req: &J, expected: &str) -> Result<()> {
    let actual = call(&get(req, "headers"), "get", &["authorization".into()])?;
    assert_eq!(actual, expected);
    Ok(())
}
async fn oauth(req: &J, host: &str, path: &str) -> Result {
    if matches!(host, "oauth2.googleapis.com" | "github.com") {
        let form = new(global("URLSearchParams"), &[run(req, "text", &[]).await?])?;
        let field = |key: &str| call(&form, "get", &[key.into()]);
        let provider = if host == "github.com" {
            "github"
        } else {
            "google"
        };
        assert_eq!(get(req, "method"), "POST");
        assert_eq!(field("client_id")?, format!("{provider}-id").as_str());
        assert_eq!(
            field("client_secret")?,
            format!("{provider}-secret").as_str()
        );
        assert_eq!(
            field("redirect_uri")?,
            format!("https://local.test/auth/oauth/{provider}/callback").as_str()
        );
        assert_eq!(field("code")?, "a+b");
        assert_eq!(
            hash(field("code_verifier")?, "base64url")?,
            state(|s| s.challenge.clone())
        );
        return data(json!({"access_token":"fixture-access"}));
    }
    auth(req, "Bearer fixture-access")?;
    let profile = state(|s| s.oauth.clone());
    if host == "openidconnect.googleapis.com" {
        return data(
            json!({"sub":"google-subject","email":profile["email"],"email_verified":profile["verified"]}),
        );
    }
    if path == "/user" {
        return data(json!({"id":123}));
    }
    data(
        json!([{"primary":false,"verified":true,"email":"ignore@example.invalid"},{"primary":true,"verified":profile["verified"],"email":profile["email"]}]),
    )
}

async fn payment(req: &J, host: &str, path: &str) -> Result {
    assert_eq!(
        host,
        if state(|s| s.sandbox) {
            "sandbox-merchant.revolut.com"
        } else {
            "merchant.revolut.com"
        }
    );
    auth(req, "Bearer test")?;
    match path {
        "/api/customers" => data(json!({"id":"customer"})),
        "/api/customers/customer/payment-methods" => {
            data(json!([{"id":"card","type":"card","saved_for":"merchant","last_four":"1234"}]))
        }
        "/api/orders" => {
            let mut order = val(&run(req, "json", &[]).await?);
            state(|s| {
                let id = format!("mock-{}", s.orders.as_object().unwrap().len());
                order["id"] = json!(id);
                order["token"] = json!("fixture");
                order["checkout_url"] = json!("https://checkout.revolut.com/test");
                order["state"] = json!("pending");
                if order["amount"].as_i64().unwrap_or_default() == 0 {
                    order["state"] = json!("completed");
                    order["payments"] = json!([{"payment_method":{"id":"card"}}]);
                }
                s.orders[id] = order.clone();
            });
            data(order)
        }
        _ => {
            let id = path.split('/').nth(3).unwrap();
            if path.ends_with("/payments") {
                assert_eq!(
                    val(&run(req, "json", &[]).await?)["saved_payment_method"]["id"],
                    "card"
                );
                state(|s| {
                    s.payments += 1;
                    s.orders[id]["state"] = json!("completed");
                });
                return response(J::NULL, json!({"status":204}));
            }
            data(state(|s| s.orders[id].clone()))
        }
    }
}

pub async fn respond(req: J) -> Result {
    let url = get(&req, "url").as_string().unwrap();
    let u = new(global("URL"), &[url.as_str().into()])?;
    let host = get(&u, "hostname").as_string().unwrap();
    let path = get(&u, "pathname").as_string().unwrap();
    let method = get(&req, "method").as_string().unwrap();
    let provider = state(|s| {
        s.calls.push(host.clone());
        s.provider.clone()
    });
    if state(|s| s.script.is_some()) {
        let body = if get(&req, "body").is_truthy() {
            val(&run(&req, "json", &[]).await?)
        } else {
            V::Null
        };
        let next = state(|s| {
            s.requests
                .push(json!({"host":host,"path":path,"method":method,"body":body}));
            s.script.as_mut().unwrap().pop_front()
        })
        .ok_or_else(|| J::from_str(&format!("Unexpected outbound call to {host}")))?;
        let mut opts = json!({"status":next["status"].as_u64().unwrap_or(200)});
        if let Some(headers) = next.get("headers") {
            opts["headers"] = headers.clone();
        }
        return if let Some(raw) = next.get("raw") {
            response(js(raw), opts)
        } else {
            call(&global("Response"), "json", &[js(&next["body"]), js(&opts)])
        };
    }
    let host = host.as_str();
    if host == "api.openai.com" {
        if let Some(port) = provider["port"].as_u64() {
            let body = val(&run(&req, "text", &[]).await?);
            return run(
                &js_sys::global(),
                "fetch",
                &[
                    format!("http://127.0.0.1:{port}{path}").into(),
                    js(&json!({"method":method,"body":body,"redirect":"error"})),
                ],
            )
            .await;
        }
        let code = provider["status"].as_u64().unwrap_or(200) as u16;
        if code != 200 {
            return status(
                json!({"error":{"message":"synthetic"}}),
                code,
                json!({"Retry-After":"7"}),
            );
        }
    }
    match host {
        "oauth2.googleapis.com"
        | "github.com"
        | "openidconnect.googleapis.com"
        | "api.github.com" => return oauth(&req, host, &path).await,
        "merchant.revolut.com" | "sandbox-merchant.revolut.com" => {
            return payment(&req, host, &path).await;
        }
        "api.frankfurter.dev" => {
            return data(json!({"base":"USD","rates":{"GBP":0.8,"EUR":0.9},"date":"2026-01-01"}));
        }
        _ => {}
    }
    if method == "POST" {
        let p = val(&run(&req, "json", &[]).await?);
        if p["response_format"]["json_schema"]["name"] == "channel_extraction" {
            assert_eq!(p["response_format"]["json_schema"]["strict"], true);
            return data(
                json!({"id":"extract","model":p["model"],"usage":{"prompt_tokens":20,"completion_tokens":4},"choices":[{"finish_reason":"stop","message":{"content":p["messages"][0]["content"]}}]}),
            );
        }
        if p["tools"][0]["function"]["name"] == "channel_datetime" {
            return data(
                json!({"model":p["model"],"id":"clock","usage":{"prompt_tokens":20,"completion_tokens":4},"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"type":"function","id":"time","function":{"name":"channel_datetime","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}),
            );
        }
        if let Some(last) = p["messages"]
            .as_array()
            .and_then(|a| a.last())
            .filter(|m| m["tool_call_id"] == "time")
        {
            if provider["rejectClock"] == true {
                return status(json!({"error":{"message":"busy"}}), 429, json!({}));
            }
            let t: V = serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
            assert_eq!(t["timezone"], "Asia/Kathmandu");
            let dt = t["datetime"].as_str().unwrap();
            assert!(dt.ends_with("+05:45"));
            assert!((js_sys::Date::parse(dt) - js_sys::Date::now()).abs() < 60000.);
            assert!(p.get("tools").is_none());
            return data(
                json!({"model":p["model"],"id":"time-result","usage":{"prompt_tokens":20,"completion_tokens":4},"choices":[{"message":{"content":"clock received"},"finish_reason":"stop"}]}),
            );
        }
        if p["tools"][0]["name"] == "lookup" {
            assert_eq!(p["tool_choice"]["type"], "tool");
            assert_eq!(p["tool_choice"]["disable_parallel_tool_use"], true);
            return data(
                json!({"id":"claude-function","model":p["model"],"usage":{"input_tokens":2,"output_tokens":3},"content":[{"type":"tool_use","id":"x","name":"lookup","input":{"item":"demo"}}],"stop_reason":"tool_use"}),
            );
        }
        if p["messages"][1]["content"][0]["type"] == "tool_use" {
            assert_eq!(
                p["messages"][1]["content"][0]["input"],
                json!({"item":"demo"})
            );
            assert_eq!(p["messages"][2]["content"][0]["tool_use_id"], "x");
            return data(
                json!({"id":"claude-result","model":p["model"],"usage":{"input_tokens":3,"output_tokens":2},"content":[{"type":"text","text":"received"}],"stop_reason":"end_turn"}),
            );
        }
        if p["stream"] == true || query(&url, "alt")? == "sse" {
            return stream(host, &path, &p);
        }
    }
    match host {
        "api.openai.com" if path == "/v1/embeddings" => status(
            json!({"model":"text-embedding-3-small","data":[{"index":0,"embedding":[1]}],"usage":{"prompt_tokens":100,"total_tokens":100}}),
            200,
            json!({"x-request-id":"vector"}),
        ),
        "api.openai.com" => data(
            json!({"model":"gpt-5.4-mini","id":"synthetic","usage":{"prompt_tokens":20,"completion_tokens":4},"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}),
        ),
        "api.anthropic.com" => data(
            json!({"id":"claude","usage":{"input_tokens":2,"output_tokens":3},"content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn"}),
        ),
        "generativelanguage.googleapis.com" if provider["demand"] == true => status(
            json!({"error":{"code":503,"status":"UNAVAILABLE","message":"Currently experiencing high demand"}}),
            503,
            json!({"Retry-After":"15"}),
        ),
        "generativelanguage.googleapis.com" => data(
            json!({"responseId":"gemini","usageMetadata":{"promptTokenCount":2,"candidatesTokenCount":3,"totalTokenCount":5},"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":"ok"}]}}]}),
        ),
        _ => response(J::NULL, json!({"status":403})),
    }
}

fn stream(host: &str, path: &str, p: &V) -> Result {
    let id = state(|s| {
        s.seq += 1;
        format!("stream-{}", s.seq)
    });
    let events = match host {
        "api.openai.com" => {
            assert_eq!(p["stream_options"]["include_usage"], true);
            let mut events = vec![
                json!({"id":id,"model":p["model"],"choices":[{"delta":{"content":"hello"}}]}),
                json!({"id":id,"choices":[{"delta":{"content":" world"},"finish_reason":"stop"}]}),
                json!({"id":id,"choices":[],"usage":{"prompt_tokens":20,"completion_tokens":4}}),
            ];
            if p.get("tools").is_some() {
                events[0]["choices"][0]["delta"] = json!({"tool_calls":[{"index":0,"id":"abc","type":"function","function":{"name":"lookup","arguments":"{"}}]});
                events[1]["choices"][0] = json!({"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]},"finish_reason":"tool_calls"});
            }
            if !state(|s| s.provider["interrupt"] == true) {
                events.push(json!("[DONE]"));
            }
            events
        }
        "api.anthropic.com" => vec![
            json!({"type":"message_start","message":{"id":id,"model":p["model"],"usage":{"input_tokens":2},"content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hello world"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}),
            json!({"type":"message_stop"}),
        ],
        _ => {
            assert!(path.ends_with(":streamGenerateContent"));
            vec![
                json!({"responseId":id,"usageMetadata":{"promptTokenCount":2,"candidatesTokenCount":3,"totalTokenCount":5},"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":"hello world"}]}}]}),
            ]
        }
    };
    let mut frames = events.iter().map(|v| {
        if v == "[DONE]" {
            "data: [DONE]\n\n".into()
        } else {
            format!("data: {v}\n\n")
        }
    });
    let body = if state(|s| s.paused) {
        let first = frames.next().unwrap();
        let tail = frames.collect::<String>();
        let source = Object::new();
        let start = Closure::once_into_js(move |controller: J| {
            call(
                &controller,
                "enqueue",
                &[Uint8Array::from(first.as_bytes()).into()],
            )
            .unwrap();
            state(|s| s.pending = Some((controller, tail)));
        });
        set(&source, "start", start);
        new(global("ReadableStream"), &[source.into()])?
    } else {
        frames.collect::<String>().into()
    };
    response(
        body,
        json!({"headers":{"content-type":"text/event-stream"}}),
    )
}
