use serde_json::{Value, json};
type Check<T> = Result<T, &'static str>;

fn validate(s: &Value, depth: usize) -> Check<()> {
    let Some(fields) = s.as_object().filter(|_| depth <= 8) else {
        return Err("Supply a JSON Schema object");
    };
    if fields.keys().any(|k| {
        !matches!(
            k.as_str(),
            "type"
                | "properties"
                | "required"
                | "additionalProperties"
                | "items"
                | "enum"
                | "description"
                | "title"
        )
    }) {
        return Err("Unsupported JSON Schema keyword");
    }
    match s["type"].as_str() {
        Some("object") => {
            let Some(props) = s["properties"]
                .as_object()
                .filter(|_| s["additionalProperties"] == false)
            else {
                return Err("Object schemas require properties and additionalProperties:false");
            };
            if let Some(r) = s.get("required") {
                let mut names = std::collections::HashSet::new();
                if r.as_array().is_none_or(|list| {
                    list.iter().any(|v| {
                        v.as_str()
                            .is_none_or(|k| !props.contains_key(k) || !names.insert(k))
                    })
                }) {
                    return Err("Object schema required fields must name defined properties");
                }
            }
            for child in props.values() {
                validate(child, depth + 1)?
            }
        }
        Some("array") => validate(
            s.get("items").ok_or("Array schemas require items")?,
            depth + 1,
        )?,
        Some("integer" | "number" | "string" | "boolean") => {}
        _ => return Err("Use a supported JSON Schema type"),
    }
    if s.get("enum")
        .is_some_and(|v| v.as_array().is_none_or(Vec::is_empty))
    {
        return Err("enum must be a non-empty array");
    }
    Ok(())
}

fn conforms(v: &Value, s: &Value) -> bool {
    if let Some(allowed) = s["enum"].as_array()
        && !allowed
            .iter()
            .any(|item| item == v || (item.is_number() && item.as_f64() == v.as_f64()))
    {
        return false;
    }
    match s["type"].as_str() {
        Some("object") => v.as_object().is_some_and(|obj| {
            s["required"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|k| obj.contains_key(k.as_str().unwrap()))
                && obj
                    .iter()
                    .all(|(k, x)| s["properties"].get(k).is_some_and(|prop| conforms(x, prop)))
        }),
        Some("array") => v
            .as_array()
            .is_some_and(|a| a.iter().all(|x| conforms(x, &s["items"]))),
        Some("integer") => v
            .as_f64()
            .is_some_and(|n| n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0),
        Some("number") => v.is_number(),
        Some("string") => v.is_string(),
        Some("boolean") => v.is_boolean(),
        _ => false,
    }
}

fn request(body: &Value) -> Check<Value> {
    if body.as_object().is_none_or(|o| {
        o.keys()
            .any(|k| !matches!(k.as_str(), "model" | "input" | "schema" | "provider"))
    }) || body["model"].as_str().is_none_or(str::is_empty)
        || body["input"].as_str().is_none_or(|s| s.trim().is_empty())
        || !body["schema"].is_object()
    {
        return Err("Supply model, non-empty input and a JSON Schema object");
    }
    validate(&body["schema"], 0)?;
    let mut payload = json!({"model":body["model"],"messages":[{"role":"user","content":body["input"]}],
        "response_format":{"type":"json_schema","json_schema":{"name":"channel_extraction","strict":true,"schema":body["schema"]}}});
    if let Some(p) = body.get("provider") {
        if !p.is_object() {
            return Err("provider must be an object");
        }
        payload["provider"] = p.clone();
    }
    Ok(payload)
}

fn parse(result: &Value, schema: &Value) -> Check<Value> {
    let output: Value = serde_json::from_str(
        result["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default(),
    )
    .map_err(|_| "The model returned invalid JSON")?;
    if !conforms(&output, schema) {
        return Err("The model output did not match the requested schema");
    }
    Ok(json!({"output":output,"usage":result["usage"],"channel":result["channel"]}))
}

#[cfg(target_arch = "wasm32")]
pub async fn handle(
    ctx: &worker::Context,
    req: &worker::Request,
    env: &worker::Env,
    body: &Value,
) -> worker::Result<worker::Response> {
    use crate::exports::reply;
    let payload = match request(body) {
        Ok(p) => p,
        Err(msg) => return reply(400, json!({"error":msg})),
    };
    let Some(mut response) =
        crate::inference(ctx, req, env, "/v1/chat/completions", payload).await?
    else {
        return reply(502, json!({"error":"Missing completion"}));
    };
    if response.status_code() >= 400 {
        return Ok(response);
    }
    let data: Value = response.json().await?;
    let mut out = match parse(&data, &body["schema"]) {
        Ok(result) => reply(200, result)?,
        Err(msg) => {
            let mut error = reply(502, json!({"error":msg,"channel":data["channel"]}))?;
            error.headers_mut().set("x-should-retry", "false")?;
            error
        }
    };
    if let Some(id) = response.headers().get("x-channel-request-id")? {
        out.headers_mut().set("x-channel-request-id", &id)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_nested_records() {
        let s = json!({"type":"object","additionalProperties":false,"required":["items"],"properties":{"items":{"type":"array","items":{"type":"integer","enum":[1,2]}},"enabled":{"type":"boolean"}}});
        let b = json!({"schema":s,"model":"x","input":"go","provider":{"order":["openai"]}});
        let p = request(&b).unwrap();
        assert_eq!(p["response_format"]["json_schema"]["schema"], s);
        assert_eq!(p["provider"], b["provider"]);
        assert!(conforms(&json!({"items":[1,2.0],"enabled":false}), &s));
        for bad in [
            json!({}),
            json!({"items":[3]}),
            json!({"items":null}),
            json!({"items":[],"other":true}),
            json!({"items":[],"enabled":1}),
        ] {
            assert!(!conforms(&bad, &s))
        }
        assert!(!conforms(
            &json!(9007199254740992_u64),
            &json!({"type":"integer"})
        ));
    }
    #[test]
    fn schema_boundaries() {
        for bad in [
            json!({"type":"object"}),
            json!({"type":"array"}),
            json!({"type":"string","enum":[]}),
            json!({"type":"string","pattern":"x"}),
            json!({"type":"object","properties":{"x":{"type":"string"}},"required":["x","x"],"additionalProperties":false}),
        ] {
            assert!(validate(&bad, 0).is_err());
        }
        let mut schema = json!({"type":"number"});
        for _ in 0..8 {
            schema = json!({"type":"array","items":schema})
        }
        assert!(validate(&schema, 0).is_ok());
        assert!(validate(&json!({"type":"array","items":schema}), 0).is_err());
    }
    #[test]
    fn parse_and_keep_receipt() {
        let result = json!({"channel":{"request":"r"},"usage":{"total_tokens":20},"choices":[{"message":{"content":"42"}}]});
        let v = parse(&result, &json!({"type":"integer"})).unwrap();
        assert_eq!(v["output"], 42);
        assert_eq!(v["usage"], result["usage"]);
        assert_eq!(v["channel"], result["channel"]);
        assert!(parse(&result, &json!({"type":"string"})).is_err());
        assert!(parse(&Value::Null, &json!({"type":"string"})).is_err());
    }
}
