use crate::provider::Route;
use serde_json::{Value as V, json};
type Result<T> = std::result::Result<T, &'static str>;
pub fn validate(b: &V) -> Result<()> {
    for (k, max) in [("top_p", 1.), ("temperature", 2.)] {
        if b.get(k)
            .is_some_and(|v| !v.as_f64().is_some_and(|n| (0.0..=max).contains(&n)))
        {
            return Err("Invalid sampling parameter");
        }
    }
    if !b["stop"].is_null() {
        let stops = b["stop"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(&b["stop"]));
        if !(1..=4).contains(&stops.len())
            || stops.iter().any(|v| v.as_str().is_none_or(str::is_empty))
        {
            return Err("stop requires one to four non-empty strings");
        }
    }
    if let Some(f) = b.get("response_format") {
        let size = f.as_object().map_or(0, |o| o.len());
        match f["type"].as_str() {
            Some("json_schema") => {
                let spec = &f["json_schema"];
                if size != 2
                    || spec["strict"] != true
                    || !crate::conversation::name(&spec["name"])
                    || spec["schema"]["type"] != "object"
                    || spec["schema"]["additionalProperties"] != false
                    || spec.as_object().unwrap().keys().any(|k| {
                        !matches!(k.as_str(), "name" | "description" | "strict" | "schema")
                    })
                    || spec.to_string().len() > 2048
                {
                    return Err(
                        "response_format.json_schema requires a named strict object schema within 2048 UTF-8 bytes",
                    );
                }
            }
            Some("text" | "json_object") if size == 1 => {}
            _ => return Err("Invalid response_format"),
        }
    }
    Ok(())
}
impl Route {
    pub fn parameters(self) -> Vec<&'static str> {
        let mut v = vec!["max_tokens", "max_completion_tokens"];
        if self.supports_stream() {
            v.extend(["stream", "stream_options", "structured_outputs"])
        }
        if matches!(self.provider, "anthropic" | "openai") {
            v.extend(["tools", "tool_choice", "parallel_tool_calls"])
        }
        if matches!(self.provider, "anthropic" | "google") {
            v.extend(["stop", "temperature", "top_p"])
        }
        if matches!(self.provider, "openai" | "google") {
            v.push("response_format")
        }
        v
    }
    pub fn accepts(self, b: &V, tools: bool, images: bool) -> bool {
        let allowed = self.parameters();
        (!tools || allowed.contains(&"tools"))
            && (!images || self.supports_stream())
            && (b["stream"] != true || self.supports_stream())
            && (b["stop"].is_null() || allowed.contains(&"stop"))
            && (b.get("temperature").is_none() || allowed.contains(&"temperature"))
            && (b.get("top_p").is_none() || allowed.contains(&"top_p"))
            && (self.provider != "anthropic"
                || (!(b.get("temperature").is_some() && b.get("top_p").is_some())
                    && b["temperature"].as_f64().unwrap_or_default() <= 1.))
            && match b["response_format"]["type"].as_str() {
                Some("json_object") => allowed.contains(&"response_format"),
                Some("json_schema") => allowed.contains(&"structured_outputs"),
                _ => true,
            }
    }
}
fn parts(v: &V, google: bool) -> Result<V> {
    if let Some(s) = v.as_str() {
        return Ok(if google {
            json!([{"text":s}])
        } else {
            json!(s)
        });
    }
    let mut out = vec![];
    for p in v.as_array().ok_or("Invalid parts")? {
        if p["type"] == "text" {
            out.push(if google {
                json!({"text":p["text"]})
            } else {
                p.clone()
            });
            continue;
        }
        let (mime, data) = p["image_url"]["url"]
            .as_str()
            .and_then(|s| s.strip_prefix("data:"))
            .and_then(|s| s.split_once(";base64,"))
            .ok_or("Invalid image")?;
        out.push(if google {
            json!({"inlineData":{"mimeType":mime,"data":data}})
        } else {
            json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
        })
    }
    Ok(V::Array(out))
}
fn claude(turns: &[V]) -> Result<Vec<V>> {
    let mut out: Vec<V> = vec![];
    for m in turns {
        if m["role"] == "tool" {
            let mut block = json!({"type":"tool_result","tool_use_id":m["tool_call_id"],"content":m["content"]});
            if m["is_error"] == true {
                block["is_error"] = json!(true)
            }
            if let Some(last) = out.last_mut()
                && last["role"] == "user"
                && let Some(blocks) = last["content"].as_array_mut()
            {
                blocks.push(block)
            } else {
                out.push(json!({"role":"user","content":[block]}))
            }
        } else if let Some(calls) = m["tool_calls"].as_array() {
            let mut blocks = vec![];
            if m["content"].as_str().is_some_and(|s| !s.is_empty()) {
                blocks.push(json!({"type":"text","text":m["content"]}))
            }
            for c in calls {
                let input: V =
                    serde_json::from_str(c["function"]["arguments"].as_str().unwrap_or_default())
                        .map_err(|_| "Invalid arguments")?;
                blocks.push(json!({"type":"tool_use","id":c["id"],"name":c["function"]["name"],"input":input}))
            }
            out.push(json!({"role":"assistant","content":blocks}))
        } else {
            out.push(json!({"role":m["role"],"content":parts(&m["content"],false)?}))
        }
    }
    Ok(out)
}
fn copy(src: &V, dst: &mut V, key: &str, target: &str) {
    if let Some(v) = src.get(key) {
        dst[target] = v.clone()
    }
}
pub fn encode(r: Route, b: &V, limit: u64) -> Result<V> {
    let turns = b["messages"].as_array().ok_or("Missing messages")?;
    let offset = usize::from(
        turns
            .first()
            .is_some_and(|m| matches!(m["role"].as_str(), Some("system" | "developer"))),
    );
    let format = &b["response_format"];
    let schema = &format["json_schema"]["schema"];
    let stop = if b["stop"].is_string() {
        json!([b["stop"]])
    } else {
        b["stop"].clone()
    };
    if r.provider == "anthropic" {
        let mut o =
            json!({"model":r.model,"messages":claude(&turns[offset..])?,"max_tokens":limit});
        if offset == 1 {
            o["system"] = turns[0]["content"].clone()
        }
        if !stop.is_null() {
            o["stop_sequences"] = stop
        }
        for k in ["temperature", "top_p"] {
            copy(b, &mut o, k, k)
        }
        if format["type"] == "json_schema" {
            o["output_config"] = json!({"format":{"type":"json_schema","schema":schema}})
        }
        if let Some(tools) = b["tools"].as_array() {
            o["tools"]=V::Array(tools.iter().map(|t|{
 let f=&t["function"];let mut v=json!({"name":f["name"],"input_schema":f.get("parameters").cloned().unwrap_or_else(||json!({"type":"object","properties":{}}))});
 for k in ["description","strict"]{copy(f,&mut v,k,k)}
 if b["stream"]==true{v["eager_input_streaming"]=json!(true)}
 v
 }).collect());
            let choice = &b["tool_choice"];
            let mut selection = if choice.is_object() {
                json!({"type":"tool","name":choice["function"]["name"]})
            } else {
                json!({"type":match choice.as_str(){Some("required")=>"any",Some(v)=>v,None=>"auto"}})
            };
            if choice != "none"
                && let Some(parallel) = b["parallel_tool_calls"].as_bool()
            {
                selection["disable_parallel_tool_use"] = json!(!parallel)
            }
            o["tool_choice"] = selection;
        }
        return Ok(o);
    }
    if r.provider == "google" {
        let mut contents = vec![];
        for m in &turns[offset..] {
            contents.push(json!({"role":if m["role"]=="assistant"{"model"}else{"user"},"parts":parts(&m["content"],true)?}))
        }
        let mut config =
            json!({"maxOutputTokens":limit,"thinkingConfig":{"thinkingLevel":"minimal"}});
        copy(b, &mut config, "top_p", "topP");
        copy(b, &mut config, "temperature", "temperature");
        if !stop.is_null() {
            config["stopSequences"] = stop
        }
        if matches!(format["type"].as_str(), Some("json_object" | "json_schema")) {
            config["responseMimeType"] = json!("application/json")
        }
        if format["type"] == "json_schema" {
            config["responseJsonSchema"] = schema.clone()
        }
        let mut o = json!({"contents":contents,"generationConfig":config});
        if offset == 1 {
            o["systemInstruction"] = json!({"parts":[{"text":turns[0]["content"]}]})
        }
        return Ok(o);
    }
    let mut out = json!({"model":r.model,"messages":turns});
    if r.provider == "openai" {
        out["store"] = json!(false);
        out["service_tier"] = json!("default");
        out["max_completion_tokens"] = json!(limit);
        for k in [
            "tools",
            "tool_choice",
            "parallel_tool_calls",
            "response_format",
        ] {
            copy(b, &mut out, k, k)
        }
        for m in out["messages"].as_array_mut().unwrap() {
            if m["role"] == "tool" && m["is_error"] == true {
                *m = json!({"role":"tool","tool_call_id":m["tool_call_id"],"content":json!({"is_error":true,"content":m["content"]}).to_string()})
            }
        }
    } else {
        out["max_tokens"] = json!(limit)
    }
    Ok(out)
}
