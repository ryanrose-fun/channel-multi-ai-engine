use crate::{base64url, provider::Completion};
use serde_json::{Value, json};
pub const MODEL: &str = "text-embedding-3-small";

pub fn payload(b: &Value) -> Result<Value, &'static str> {
    let obj = b.as_object().ok_or("Expected an object")?;
    if obj.keys().any(|k| {
        !matches!(
            k.as_str(),
            "model" | "provider" | "input" | "dimensions" | "encoding_format"
        )
    }) {
        return Err("Unsupported embedding field");
    }
    if let Some(policy) = b.get("provider") {
        for (k, v) in policy.as_object().ok_or("Invalid provider policy")? {
            let ok = match k.as_str() {
                "data_collection" => v == "allow",
                "zdr" => v == false,
                "only" | "ignore" => v.as_array().is_some_and(|a| {
                    !a.is_empty()
                        && a.iter().enumerate().all(|(i, s)| {
                            matches!(s.as_str(), Some("openai" | "anthropic" | "google"))
                                && !a[..i].contains(s)
                        })
                        && a.iter().any(|s| s == "openai") == (k == "only")
                }),
                "max_price" => v.as_object().is_some_and(|p| {
                    !p.is_empty()
                        && p.iter().all(|(key, n)| {
                            n.as_f64().is_some_and(|x| match key.as_str() {
                                "prompt" => x >= 0.02,
                                "completion" | "request" => x >= 0.,
                                _ => false,
                            })
                        })
                }),
                _ => false,
            };
            if !ok {
                return Err("No eligible embedding provider");
            }
        }
    }
    let inputs = b["input"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(&b["input"]));
    if !(1..=64).contains(&inputs.len())
        || inputs
            .iter()
            .any(|s| s.as_str().is_none_or(|x| x.trim().is_empty()))
        || inputs
            .iter()
            .map(|s| s.as_str().unwrap().len())
            .sum::<usize>()
            > 32768
    {
        return Err("Invalid embedding inputs");
    }
    let d = b
        .get("dimensions")
        .map_or(Some(1536), Value::as_u64)
        .filter(|n| (1..=1536).contains(n))
        .ok_or("Invalid dimensions")?;
    if b.get("encoding_format")
        .is_some_and(|v| v != "float" && v != "base64")
    {
        return Err("Invalid encoding");
    }
    Ok(json!({"model":MODEL,"input":inputs,"dimensions":d,"encoding_format":"float"}))
}

pub fn decode(p: &Value, encoded: bool, id: &str, v: Value) -> Option<Completion> {
    let input = v["usage"]["prompt_tokens"].as_u64()?;
    let nano = input.checked_mul(20)?;
    let mut data = v["data"].as_array()?.clone();
    if id.is_empty()
        || v["model"] != MODEL
        || input == 0
        || nano > 9007199254740991
        || v["usage"]["total_tokens"] != input
        || data.len() != p["input"].as_array()?.len()
    {
        return None;
    }
    data.sort_by_key(|a| a["index"].as_u64());
    for (i, item) in data.iter_mut().enumerate() {
        let values = item["embedding"].as_array()?;
        if item["index"] != i || p["dimensions"] != values.len() {
            return None;
        }
        let mut bytes = Vec::new();
        for n in values {
            let x = n.as_f64()? as f32;
            if !x.is_finite() {
                return None;
            }
            if encoded {
                bytes.extend(x.to_le_bytes())
            }
        }
        let vector = if encoded {
            let mut s = base64url(&bytes).replace('-', "+").replace('_', "/");
            while s.len() % 4 != 0 {
                s.push('=')
            }
            json!(s)
        } else {
            json!(values)
        };
        *item = json!({"index":i,"object":"embedding","embedding":vector});
    }
    Some(Completion {
        data: json!({"id":id,"object":"list","model":MODEL,"data":data,"usage":{"prompt_tokens":input,"total_tokens":input}}),
        input,
        cached: 0,
        output: 0,
        nano,
    })
}
#[test]
fn vectors() {
    let p = payload(&json!({"input":"ok","dimensions":1})).unwrap();
    for b in [
        json!({"input":" "}),
        json!({"input":"ok","provider":{"zdr":true}}),
        json!({"input":"ok","dimensions":0}),
    ] {
        assert!(payload(&b).is_err())
    }
    let mut v = json!({"model":MODEL,"usage":{"prompt_tokens":3,"total_tokens":3},"data":[{"index":0,"embedding":[1.0]}]});
    let c = decode(&p, true, "x", v.clone()).unwrap();
    assert_eq!(c.nano, 60);
    assert_eq!(c.data["data"][0]["embedding"], "AACAPw==");
    v["data"][0]["index"] = json!(1);
    assert!(decode(&p, false, "x", v).is_none());
}
