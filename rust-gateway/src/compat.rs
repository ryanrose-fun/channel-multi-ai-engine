#[path = "messages.rs"]
mod anthropic;
#[path = "responses.rs"]
mod responses;
use serde_json::{Value, json};

fn text(value: &Value, types: &[&str], separator: &str) -> Result<String, &'static str> {
    if let Some(s) = value.as_str() {
        return Ok(s.to_owned());
    }
    let parts = value
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("Supply text or non-empty text blocks")?;
    parts
        .iter()
        .map(|p| {
            if !p["type"].as_str().is_some_and(|t| types.contains(&t))
                || p.as_object().unwrap().keys().any(|k| {
                    !matches!(k.as_str(), "type" | "text")
                        && !(k == "annotations" && p["type"] == "output_text")
                })
            {
                return Err("Unsupported content block");
            }
            p["text"].as_str().ok_or("Missing text")
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|a| a.join(separator))
}

pub fn request(path: &str, b: &Value) -> Result<Value, &'static str> {
    let messages = path == "/v1/messages";
    if !messages && b.get("previous_response_id").is_some() {
        return Err(
            "Responses are stateless. Include the previous output in input instead of previous_response_id.",
        );
    }
    let fields = if messages {
        [
            "model",
            "system",
            "messages",
            "max_tokens",
            "stream",
            "system",
        ]
    } else {
        [
            "model",
            "instructions",
            "input",
            "max_output_tokens",
            "stream",
            "store",
        ]
    };
    if b.as_object().is_none_or(|m| {
        m.keys().any(|k| {
            !fields.contains(&k.as_str())
                && !matches!(k.as_str(), "provider" | "models" | "plugins")
                && !matches!(
                    k.as_str(),
                    "temperature" | "top_p" | "tools" | "tool_choice"
                )
                && if messages {
                    k != "stop_sequences"
                } else {
                    !matches!(k.as_str(), "preset" | "text" | "parallel_tool_calls")
                }
        })
    }) || b.get("store").is_some_and(|s| s != false)
        || b.get("stream")
            .is_some_and(|s| !s.is_boolean() || (messages && s != false))
    {
        return Err("Unsupported field or mode for this endpoint");
    }
    if messages && b["model"].as_str().is_none_or(|s| s.trim().is_empty()) {
        return Err("Supply a model ID");
    }
    let mut turns = Vec::new();
    if let Some(sys) = b.get(fields[1]) {
        let content = if messages {
            text(sys, &["text"], "\n\n")?
        } else {
            sys.as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or("Supply text instructions")?
                .to_string()
        };
        turns.push(json!({"role":"system","content":content}));
    }
    let input = &b[fields[2]];
    if !messages && input.is_string() {
        if input.as_str().unwrap().trim().is_empty() {
            return Err("Empty input");
        }
        turns.push(json!({"role":"user","content":input}))
    } else {
        for item in input
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or("Supply a non-empty conversation")?
        {
            if !messages && responses::function(item, &mut turns)? {
                continue;
            }
            let role = item["role"].as_str().ok_or("Missing role")?;
            if item.as_object().unwrap().keys().any(|k| {
                !matches!(k.as_str(), "role" | "content")
                    && (messages || !matches!(k.as_str(), "type" | "id" | "status"))
            }) || item.get("type").is_some_and(|t| t != "message")
            {
                return Err("Unsupported message field");
            }
            let instruction = matches!(role, "system" | "developer");
            if !matches!(role, "assistant" | "user") && (messages || !instruction) {
                return Err("Invalid message role");
            }
            if messages {
                anthropic::turn(item, &mut turns)?;
                continue;
            }
            let content = responses::content(item)?;
            if instruction && !turns.is_empty() {
                if turns.len() != 1 || turns[0]["role"] != role {
                    return Err("Place one kind of instruction before the conversation");
                }
                let joined = format!(
                    "{}\n\n{}",
                    turns[0]["content"].as_str().unwrap(),
                    content.as_str().unwrap()
                );
                turns[0]["content"] = json!(joined);
            } else {
                turns.push(json!({"role":role,"content":content}))
            }
        }
    }
    let mut out = json!({"messages":turns});
    for k in ["model", "models", "provider", "plugins", "preset", "stream"] {
        if let Some(v) = b.get(k) {
            out[k] = v.clone()
        }
    }
    if messages || b.get(fields[3]).is_some() {
        out["max_tokens"] = json!(
            b[fields[3]]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or("Supply a positive token limit")?
        )
    }
    if messages {
        anthropic::options(b, &mut out)?;
    } else {
        responses::options(b, &mut out)?;
    }
    for k in ["temperature", "top_p"] {
        if let Some(v) = b.get(k) {
            out[k] = v.clone()
        }
    }
    Ok(out)
}

pub fn reply(path: &str, status: u16, mut v: Value, limit: Option<u64>, now: u64) -> Value {
    let messages = path == "/v1/messages";
    if status >= 400 {
        if messages && v["error"].is_string() {
            let kind = match status {
                401 => "authentication_error",
                402 => "billing_error",
                403 => "permission_error",
                404 => "not_found_error",
                413 => "request_too_large",
                429 => "rate_limit_error",
                529 => "overloaded_error",
                500.. => "api_error",
                _ => "invalid_request_error",
            };
            v["type"] = json!("error");
            v["error"] = json!({"type":kind,"message":v["error"]});
        }
        return v;
    }
    let c = &v["choices"][0];
    let u = &v["usage"];
    let id = v["channel"]["request"].as_str().unwrap_or_default();
    let content = c["message"]["content"].as_str().unwrap_or("");
    let reason = c["finish_reason"].as_str().unwrap_or("unknown");
    let mut usage =
        json!({"input_tokens":u["prompt_tokens"],"output_tokens":u["completion_tokens"]});
    if messages {
        return anthropic::result(&v, id, usage);
    }
    let reason = match c["native_finish_reason"].as_str() {
        Some(s @ ("pause_turn" | "model_context_window_exceeded")) => s,
        _ => reason,
    };
    let state = if matches!(reason, "stop" | "tool_calls") {
        "completed"
    } else {
        "incomplete"
    };
    let detail = if state == "completed" {
        Value::Null
    } else {
        json!({"reason":if reason=="length"{"max_output_tokens"}else{reason}})
    };
    usage["input_tokens_details"] =
        json!({"cached_tokens":u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0)});
    usage["total_tokens"] = json!(u["total_tokens"].as_u64().unwrap_or_else(|| {
        u["prompt_tokens"]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(u["completion_tokens"].as_u64().unwrap_or(0))
    }));
    if let Some(n) = u["completion_tokens_details"]["reasoning_tokens"].as_u64() {
        usage["output_tokens_details"] = json!({"reasoning_tokens":n})
    }
    let block = if let Some(s) = c["message"]["refusal"].as_str() {
        json!({"type":"refusal","refusal":s})
    } else {
        json!({"type":"output_text","text":content,"annotations":[]})
    };
    let mut result = json!({"id":id,"object":"response","created_at":v["created"].as_u64().unwrap_or(now),"model":v["model"],"status":state,"error":null,"store":false,"incomplete_details":detail,"output":responses::output(id,state,&c["message"],block),"usage":usage,"channel":v["channel"]});
    if let Some(n) = limit {
        result["max_output_tokens"] = json!(n)
    }
    result
}

#[test]
fn interrupted_tool_calls_preserve_billing_and_incomplete_status() {
    for (finish, stop, reason) in [
        ("length", "max_tokens", "max_output_tokens"),
        ("content_filter", "refusal", "content_filter"),
    ] {
        let channel = json!({"request":"interrupted-test","micro_gbp":12});
        let calls: Vec<_> = ["{}", r#"{"sku":"#]
            .iter()
            .enumerate()
            .map(|(i, args)| {
                json!({
                    "id":format!("call{i}"),"function":{"name":"price","arguments":args}
                })
            })
            .collect();
        let mut v = json!({"model":"fixture","channel":channel,"usage":{"prompt_tokens":10,"completion_tokens":4,"total_tokens":14,"prompt_tokens_details":{"cached_tokens":0}},
            "choices":[{"finish_reason":finish,"message":{"tool_calls":calls}}]});
        let partial = reply("/v1/responses", 200, v.clone(), Some(4), 0);
        assert_eq!(partial["status"], "incomplete");
        assert_eq!(partial["incomplete_details"]["reason"], reason);
        let items = partial["output"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item["status"] == "incomplete"));
        v["choices"][0]["message"]["content"] = json!("Partial answer");
        let msg = reply("/v1/messages", 200, v, None, 0);
        assert_eq!(msg["stop_reason"], stop);
        assert_eq!(
            msg["content"],
            json!([{"type":"text","text":"Partial answer"}])
        );
        assert_eq!(msg["channel"], channel);
        assert_eq!(msg["usage"]["output_tokens"], 4);
    }
}

#[test]
fn replay() {
    let p = "/v1/responses";
    let v = json!({"choices":[{"finish_reason":"length","message":{"content":"ok"}}],"channel":{"request":"r"},"usage":{"prompt_tokens":3,"completion_tokens":4}});
    let r = reply(p, 200, v, Some(4), 10);
    assert_eq!(r["incomplete_details"]["reason"], "max_output_tokens");
    assert_eq!(r["usage"]["total_tokens"], 7);
    let b = json!({"model":"x","input":[{"role":"user","content":"a"},r["output"][0],{"role":"user","content":"b"}]});
    assert_eq!(request(p, &b).unwrap()["messages"][1]["content"], "ok");
    assert!(request(p, &json!({"model":"x","input":"ok","store":true})).is_err());
}
#[test]
fn messages() {
    let p = "/v1/messages";
    let mut b = json!({"model":"x","system":[{"type":"text","text":"a"},{"type":"text","text":"b"}],"messages":[{"role":"user","content":"hi"}]});
    assert!(request(p, &b).is_err());
    b["max_tokens"] = json!(1);
    assert_eq!(request(p, &b).unwrap()["messages"][0]["content"], "a\n\nb");
    assert_eq!(
        reply(p, 402, json!({"error":"cap"}), None, 0)["error"]["type"],
        "billing_error"
    );
}
#[test]
fn messages_tool_round_trip() {
    let path = "/v1/messages";
    let call = json!({"id":"abc","function":{"name":"lookup","arguments":"{}"}});
    let mut v = json!({"choices":[{"message":{"tool_calls":[call]},"finish_reason":"tool_calls"}],"channel":{"request":"r"}});
    let reply_data = reply(path, 200, v.clone(), None, 0);
    assert_eq!(reply_data["stop_reason"], "tool_use");
    let b = json!({"model":"x","max_tokens":100,"messages":[{"role":"user","content":"go"},{"role":"assistant","content":reply_data["content"]},{"role":"user","content":[{"type":"tool_result","tool_use_id":"abc","content":"ok","is_error":true}]}],"tools":[{"name":"lookup","input_schema":{"type":"object"}}],"tool_choice":{"type":"any","disable_parallel_tool_use":true}});
    let translated = request(path, &b).unwrap();
    assert_eq!(
        translated["messages"][1]["tool_calls"][0]["function"],
        call["function"]
    );
    assert_eq!(translated["messages"][2]["is_error"], true);
    assert_eq!(translated["tool_choice"], "required");
    assert_eq!(translated["parallel_tool_calls"], false);
    v["choices"][0]["message"]["tool_calls"] = json!([call, call]);
    assert_eq!(
        reply(path, 200, v.clone(), None, 0)["code"],
        "invalid_provider_tool_call"
    );
    v["choices"][0]["finish_reason"] = json!("length");
    let truncated = reply(path, 200, v, None, 0);
    assert_eq!(truncated["stop_reason"], "max_tokens");
    assert_eq!(truncated["content"][0]["type"], "text");
}
