use super::text;
use serde_json::{Value, json};
fn only(v: &Value, fields: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| fields.contains(&k.as_str())))
}

pub(super) fn turn(item: &Value, turns: &mut Vec<Value>) -> Result<(), &'static str> {
    let role = &item["role"];
    let Some(parts) = item["content"].as_array() else {
        turns.push(json!({"role":role,"content":text(&item["content"],&["text"],"")?}));
        return Ok(());
    };
    if parts.is_empty() {
        return Err("Empty content");
    }
    if parts.iter().any(|p| p["type"] == "tool_result") {
        for p in parts {
            if role != "user"
                || p["type"] != "tool_result"
                || !only(p, &["type", "content", "tool_use_id", "is_error"])
                || !p["tool_use_id"].is_string()
                || p.get("is_error").is_some_and(|v| !v.is_boolean())
            {
                return Err("Invalid tool result");
            }
            let content = match p.get("content") {
                None => String::new(),
                Some(Value::Array(a)) if a.is_empty() => String::new(),
                Some(v) => text(v, &["text"], "")?,
            };
            let mut t = json!({"role":"tool","tool_call_id":p["tool_use_id"],"content":content});
            if p["is_error"] == true {
                t["is_error"] = json!(true)
            }
            turns.push(t);
        }
        return Ok(());
    }
    let mut calls = Vec::new();
    let mut blocks = Vec::new();
    let mut plain = String::new();
    let mut images = false;
    for p in parts {
        match p["type"].as_str() {
            Some("text") if only(p, &["type", "text"]) => {
                plain.push_str(p["text"].as_str().ok_or("Invalid text")?);
                blocks.push(p.clone());
            }
            Some("tool_use")
                if role == "assistant"
                    && only(p, &["type", "id", "name", "input"])
                    && p["id"].is_string()
                    && p["name"].is_string()
                    && p["input"].is_object() =>
            {
                calls.push(json!({"type":"function","id":p["id"],"function":{"name":p["name"],"arguments":p["input"].to_string()}}));
            }
            Some("image") if role == "user" && only(p, &["type", "source"]) => {
                let s = &p["source"];
                if !only(s, &["type", "media_type", "data"]) || s["type"] != "base64" {
                    return Err("Invalid image source");
                }
                let mime = s["media_type"]
                    .as_str()
                    .filter(|m| matches!(*m, "image/png" | "image/jpeg" | "image/webp"))
                    .ok_or("Invalid image type")?;
                let data = s["data"].as_str().ok_or("Missing image data")?;
                blocks.push(json!({"type":"image_url","image_url":{"url":format!("data:{mime};base64,{data}")}}));
                images = true;
            }
            _ => return Err("Unsupported Messages block"),
        }
    }
    let content = if images {
        json!(blocks)
    } else if plain.is_empty() && !calls.is_empty() {
        Value::Null
    } else {
        json!(plain)
    };
    let mut t = json!({"role":role,"content":content});
    if !calls.is_empty() {
        t["tool_calls"] = json!(calls)
    }
    turns.push(t);
    Ok(())
}

pub(super) fn options(b: &Value, out: &mut Value) -> Result<(), &'static str> {
    if let Some(v) = b.get("stop_sequences") {
        let stops = v
            .as_array()
            .filter(|a| a.iter().all(|x| x.as_str().is_some_and(|s| !s.is_empty())))
            .ok_or("Invalid stop sequences")?;
        if !stops.is_empty() {
            out["stop"] = v.clone()
        }
    }
    if let Some(v) = b.get("tools") {
        let mut tools = vec![];
        for t in v.as_array().ok_or("Expected tools array")? {
            if t["type"] == "openrouter:datetime" {
                tools.push(t.clone());
                continue;
            }
            if !only(t, &["name", "description", "input_schema", "strict"])
                || t["input_schema"]["type"] != "object"
            {
                return Err("Invalid tool schema");
            }
            let mut f = json!({"name":t["name"],"parameters":t["input_schema"]});
            for k in ["description", "strict"] {
                if let Some(x) = t.get(k) {
                    f[k] = x.clone()
                }
            }
            tools.push(json!({"type":"function","function":f}));
        }
        out["tools"] = json!(tools);
    }
    if let Some(c) = b.get("tool_choice") {
        if !only(c, &["type", "name", "disable_parallel_tool_use"])
            || (c.get("name").is_some() && c["type"] != "tool")
        {
            return Err("Invalid tool choice");
        }
        out["tool_choice"] = match c["type"].as_str() {
            Some("tool") => json!({"type":"function","function":{"name":c["name"]}}),
            Some("any") => json!("required"),
            Some("auto" | "none") => c["type"].clone(),
            _ => return Err("Invalid tool choice"),
        };
        if let Some(v) = c.get("disable_parallel_tool_use") {
            out["parallel_tool_calls"] = json!(!v.as_bool().ok_or("Invalid parallel setting")?)
        }
    }
    Ok(())
}

pub(super) fn result(v: &Value, id: &str, usage: Value) -> Value {
    let c = &v["choices"][0];
    let mut stop = match c["native_finish_reason"].as_str() {
        Some(s @ ("stop_sequence" | "pause_turn" | "model_context_window_exceeded")) => s,
        _ => match c["finish_reason"].as_str() {
            Some("length") => "max_tokens",
            Some("content_filter") => "refusal",
            _ => "end_turn",
        },
    };
    let calls = c["message"]["tool_calls"]
        .as_array()
        .filter(|_| stop == "end_turn")
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut blocks = vec![];
    let body = c["message"]["content"].as_str().unwrap_or_default();
    if !body.is_empty() || calls.is_empty() {
        blocks.push(json!({"type":"text","text":body}))
    }
    let mut ids = std::collections::HashSet::new();
    for call in calls {
        let f = &call["function"];
        let input = serde_json::from_str::<Value>(f["arguments"].as_str().unwrap_or_default())
            .unwrap_or_default();
        if !input.is_object()
            || call["id"]
                .as_str()
                .is_none_or(|s| s.is_empty() || !ids.insert(s))
            || f["name"].as_str().is_none_or(str::is_empty)
        {
            return json!({"type":"error","error":{"type":"api_error","message":"Provider returned an invalid tool call. No functions were dispatched by Channel."},"code":"invalid_provider_tool_call","request":id,"billing_status":"settled","channel":v["channel"],"usage":usage});
        }
        blocks.push(json!({"type":"tool_use","id":call["id"],"name":f["name"],"input":input}));
        stop = "tool_use";
    }
    json!({"id":format!("msg_{id}"),"type":"message","role":"assistant","model":v["model"],"content":blocks,"stop_reason":stop,"stop_sequence":if stop=="stop_sequence"{&c["native_stop_sequence"]}else{&Value::Null},"usage":usage,"channel":v["channel"]})
}
