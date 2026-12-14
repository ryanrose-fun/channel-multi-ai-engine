use super::text;
use serde_json::{Value as V, json};

fn nested(v: &V, field: &str) -> V {
    let mut inner = v.clone();
    let kind = inner.as_object_mut().unwrap().remove("type").unwrap();
    json!({"type":kind, (field):inner})
}

pub(super) fn options(b: &V, out: &mut V) -> Result<(), &'static str> {
    if let Some(v) = b.get("tools") {
        let tools = v
            .as_array()
            .ok_or("Expected function tools")?
            .iter()
            .map(|t| match t["type"].as_str() {
                Some("function") => Ok(nested(t, "function")),
                Some("openrouter:datetime") => Ok(t.clone()),
                _ => Err("Only client functions are supported"),
            })
            .collect::<Result<Vec<_>, _>>()?;
        out["tools"] = json!(tools);
    }
    if let Some(c) = b.get("tool_choice") {
        out["tool_choice"] = if c.is_string() {
            c.clone()
        } else {
            if c["type"] != "function"
                || !c["name"].is_string()
                || c.as_object().is_none_or(|o| o.len() != 2)
            {
                return Err("Invalid named tool choice");
            }
            nested(c, "function")
        };
    }
    if let Some(p) = b.get("parallel_tool_calls") {
        out["parallel_tool_calls"] = p.clone()
    }
    if let Some(t) = b.get("text") {
        if t.as_object()
            .is_none_or(|o| o.keys().any(|k| k != "format"))
        {
            return Err("Expected text.format");
        }
        if let Some(f) = t.get("format") {
            out["response_format"] = match f["type"].as_str() {
                Some("text" | "json_object") => f.clone(),
                Some("json_schema") => nested(f, "json_schema"),
                _ => return Err("Unsupported text.format type"),
            }
        }
    }
    Ok(())
}

pub(super) fn function(item: &V, turns: &mut Vec<V>) -> Result<bool, &'static str> {
    if !matches!(
        item["type"].as_str(),
        Some("function_call" | "function_call_output")
    ) {
        return Ok(false);
    }
    if item.get("status").is_some_and(|s| s != "completed") {
        return Err(if item["type"] == "function_call_output" {
            "Only completed function results can be replayed"
        } else {
            "Only completed function calls can be replayed"
        });
    }
    if item["type"] == "function_call_output" {
        let content = text(&item["output"], &["input_text"], "\n")?;
        turns.push(json!({"role":"tool","tool_call_id":item["call_id"],"content":content}));
    } else {
        if turns.last().is_none_or(|x| x["role"] != "assistant") {
            turns.push(json!({"role":"assistant","content":null}))
        }
        let m = turns.last_mut().unwrap();
        if m.get("tool_calls").is_none() {
            m["tool_calls"] = json!([])
        }
        m["tool_calls"].as_array_mut().unwrap().push(json!({"type":"function","id":item["call_id"],"function":{"name":item["name"],"arguments":item["arguments"]}}));
    }
    Ok(true)
}

pub(super) fn content(item: &V) -> Result<V, &'static str> {
    let mut content = item["content"].clone();
    let assistant = item["role"] == "assistant";
    if let Some(parts) = content.as_array_mut() {
        if parts.iter().any(|p| p["type"] == "input_image") {
            if item["role"] != "user" {
                return Err("Images require a user message");
            }
            for p in parts {
                match p["type"].as_str() {
                    Some("input_text") if p["text"].is_string() => {
                        *p = json!({"type":"text","text":p["text"]})
                    }
                    Some("input_image")
                        if p["image_url"].is_string()
                            && p.as_object()
                                .unwrap()
                                .keys()
                                .all(|k| matches!(k.as_str(), "type" | "image_url" | "detail")) =>
                    {
                        let mut image = json!({"url":p["image_url"]});
                        if let Some(d) = p.get("detail") {
                            image["detail"] = d.clone()
                        }
                        *p = json!({"type":"image_url","image_url":image})
                    }
                    _ => return Err("Invalid input image or text block"),
                }
            }
            return Ok(content);
        }
        if assistant {
            for p in parts {
                if p["type"] == "refusal" && p["refusal"].is_string() {
                    *p = json!({"type":"output_text","text":p["refusal"]})
                }
            }
        }
    }
    let types: &[&str] = if assistant {
        &["output_text", "input_text", "text"]
    } else {
        &["input_text", "text"]
    };
    let s = text(&content, types, "")?;
    if s.trim().is_empty() {
        return Err("Empty message");
    }
    Ok(json!(s))
}

pub(super) fn output(id: &str, state: &str, message: &V, block: V) -> Vec<V> {
    let calls = message["tool_calls"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut output = vec![];
    if calls.is_empty() || block["type"] == "refusal" || block["text"] != "" {
        output.push(json!({"type":"message","id":format!("msg_{id}"),"role":"assistant","status":state,"content":[block]}))
    }
    for (index, c) in calls.iter().enumerate() {
        output.push(json!({"type":"function_call","id":format!("fc_{id}_{index}"),"status":state,"call_id":c["id"],"name":c["function"]["name"],"arguments":c["function"]["arguments"]}))
    }
    output
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compat::{reply, request},
        conversation::prepare,
    };
    const PATH: &str = "/v1/responses";
    fn render(message: V, reason: &str, measured: Option<u32>) -> V {
        reply(
            PATH,
            200,
            json!({"channel":{"request":"first"},"choices":[{"finish_reason":reason,"message":message}],"usage":{"prompt_tokens":2,"completion_tokens":6,"total_tokens":8,"completion_tokens_details":{"reasoning_tokens":measured}}}),
            Some(16),
            0,
        )
    }
    #[test]
    fn reasoning_tokens_are_already_included() {
        for n in [None, Some(0), Some(4)] {
            let v = render(json!({"content":"Done"}), "stop", n);
            let u = &v["usage"];
            assert_eq!(u["total_tokens"], 8);
            assert_eq!(u["output_tokens"], 6);
            assert_eq!(u.get("output_tokens_details").is_some(), n.is_some());
            assert_eq!(u["output_tokens_details"]["reasoning_tokens"], json!(n));
        }
    }
    #[test]
    fn opening_instructions() {
        let question = json!({"role":"user","content":"Stock?"});
        let rule = json!({"role":"system","content":"Use confirmed counts."});
        let req = |items: V| {
            request(
                PATH,
                &json!({"instructions":"Answer briefly.","input":items}),
            )
        };
        let plain = req(json!([rule, question])).unwrap();
        assert_eq!(
            plain["messages"][0]["content"],
            "Answer briefly.\n\nUse confirmed counts."
        );
        let tools=req(json!([rule,question,{"type":"function_call","call_id":"a","name":"stock","arguments":"{}"},{"type":"function_call_output","call_id":"a","output":"3"}])).unwrap();
        assert_eq!(
            prepare(&tools).unwrap().body["messages"][0],
            plain["messages"][0]
        );
        assert!(req(json!([{"role":"developer","content":"rule"},question])).is_err());
        assert!(req(json!([question, rule])).is_err());
    }
    #[test]
    fn reverse_results_and_missing_calls() {
        let calls:Vec<_>=["York","Bath"].iter().map(|city|json!({"type":"function","id":city,"function":{"name":"stock","arguments":json!({"city":city}).to_string()}})).collect();
        let previous = render(
            json!({"content":"Checking","tool_calls":calls}),
            "tool_calls",
            None,
        );
        let submit = |results: Vec<V>| {
            let mut input = vec![json!({"role":"user","content":"Stock?"})];
            input.extend(previous["output"].as_array().unwrap().clone());
            input.extend(results);
            prepare(&request(PATH, &json!({"input":input})).unwrap())
                .map(|p| p.body["messages"].clone())
        };
        let bath = json!({"type":"function_call_output","call_id":"Bath","output":"5"});
        let york = json!({"type":"function_call_output","call_id":"York","output":[{"type":"input_text","text":"3"}]});
        let m = submit(vec![bath.clone(), york]).unwrap();
        assert_eq!(
            m[1],
            json!({"role":"assistant","content":"Checking","tool_calls":calls})
        );
        assert_eq!(
            m[2],
            json!({"role":"tool","tool_call_id":"Bath","content":"5"})
        );
        assert_eq!(
            m[3],
            json!({"role":"tool","tool_call_id":"York","content":"3"})
        );
        let err = submit(vec![bath.clone()]).unwrap_err();
        assert_eq!(err["code"], "missing_tool_results");
        assert_eq!(err["missing_tool_call_ids"], json!(["York"]));
        assert!(submit(vec![bath.clone(), bath]).is_err());
        let cut = render(json!({"tool_calls":calls}), "length", None);
        assert_eq!(cut["output"][0]["type"], "function_call");
        assert!(request(PATH, &json!({"input":cut["output"]})).is_err());
    }
    #[test]
    fn refusal_history() {
        let previous = render(json!({"refusal":"Cannot answer"}), "stop", None);
        let mut item = previous["output"][0].clone();
        let question = json!({"role":"user","content":"Other options?"});
        assert_eq!(
            request(PATH, &json!({"input":[item,question]})).unwrap()["messages"],
            json!([{"role":"assistant","content":"Cannot answer"},question])
        );
        item["role"] = json!("user");
        assert!(request(PATH, &json!({"input":[item]})).is_err());
    }
    #[test]
    fn nested_options_and_images() {
        let b = json!({"input":[{"role":"user","content":[{"type":"input_image","image_url":"data:image/png;base64,AAAA","detail":"low"}]}],"tools":[{"type":"function","name":"example","parameters":{"type":"object"}}],"tool_choice":{"type":"function","name":"example"},"text":{"format":{"type":"json_schema","name":"entry","schema":{"type":"object"}}}});
        let v = request(PATH, &b).unwrap();
        assert_eq!(v["tools"][0]["function"]["name"], "example");
        assert_eq!(v["tool_choice"]["function"]["name"], "example");
        assert_eq!(v["response_format"]["json_schema"]["name"], "entry");
        assert_eq!(v["messages"][0]["content"][0]["image_url"]["detail"], "low");
    }
}
