use crate::provider::{Completion, Route};
use serde_json::{Value as V, json};
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
pub struct Decoder {
    data: V,
    text: String,
    refusal: String,
    calls: BTreeMap<u64, V>,
    finish: V,
    done: bool,
    block: Option<u64>,
    size: usize,
}
fn extend(target: &mut V, v: &V) -> Result<()> {
    if v.is_null() {
        return Ok(());
    }
    let part = v.as_str().ok_or("Invalid delta")?;
    if let V::String(t) = target {
        t.push_str(part);
        Ok(())
    } else {
        Err("Invalid delta target")
    }
}
impl Decoder {
    pub fn event(&mut self, route: Route, payload: &str) -> Result<Option<V>> {
        self.size = self.size.saturating_add(payload.len());
        if self.size > 8 * 1024 * 1024 || self.done {
            return Err("Invalid or excessive stream");
        }
        if payload == "[DONE]" && route.provider == "openai" {
            self.done = true;
            return Ok(None);
        }
        let event: V = serde_json::from_str(payload).map_err(|_| "Invalid JSON event")?;
        if !event.is_object() || !event["error"].is_null() {
            return Err("Upstream stream error");
        }
        match route.provider {
            "google" => self.google(event, route.model),
            "anthropic" => self.claude(event),
            "openai" => self.openai(event),
            _ => Err("Unsupported streaming route"),
        }
    }
    fn openai(&mut self, v: V) -> Result<Option<V>> {
        let choices = v["choices"].as_array().ok_or("Missing choices")?;
        if self.data.is_null() {
            self.data = json!({"id":v["id"],"model":v["model"],"created":v["created"],"object":"chat.completion"})
        }
        if !v["usage"].is_null() {
            self.data["usage"] = v["usage"].clone()
        }
        let Some(c) = choices.first() else {
            return Ok(None);
        };
        if choices.len() != 1 || !self.finish.is_null() {
            return Err("Unexpected choice");
        }
        let d = &c["delta"];
        for call in d["tool_calls"].as_array().into_iter().flatten() {
            let index = call["index"]
                .as_u64()
                .filter(|i| *i <= 9_007_199_254_740_991)
                .ok_or("Missing tool call index")?;
            let entry = self.calls.entry(index).or_insert_with(
                || json!({"id":"","type":"function","function":{"name":"","arguments":""}}),
            );
            extend(&mut entry["id"], &call["id"])?;
            for field in ["name", "arguments"] {
                extend(&mut entry["function"][field], &call["function"][field])?
            }
        }
        self.text
            .push_str(d["content"].as_str().unwrap_or_default());
        self.refusal
            .push_str(d["refusal"].as_str().unwrap_or_default());
        self.finish = c["finish_reason"].clone();
        Ok(Some(v))
    }
    fn google(&mut self, v: V, model: &str) -> Result<Option<V>> {
        for k in ["responseId", "modelVersion", "usageMetadata"] {
            if !v[k].is_null() {
                self.data[k] = v[k].clone()
            }
        }
        let c = &v["candidates"][0];
        let reason = if c.is_null() {
            &v["promptFeedback"]["blockReason"]
        } else {
            &c["finishReason"]
        };
        if c.is_null() && reason.is_null() {
            return Ok(None);
        }
        let text = c["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["thought"] != true)
            .filter_map(|p| p["text"].as_str())
            .collect::<String>();
        self.text.push_str(&text);
        let mut choice = json!({"index":0,"delta":{},"finish_reason":null});
        if !text.is_empty() {
            choice["delta"]["content"] = json!(text)
        }
        if let Some(r) = reason.as_str() {
            self.finish = reason.clone();
            choice["native_finish_reason"] = reason.clone();
            choice["finish_reason"] = json!(match r {
                "STOP" => "stop",
                "MAX_TOKENS" => "length",
                _ => "content_filter",
            })
        }
        Ok(Some(
            json!({"id":self.data["responseId"],"model":self.data["modelVersion"].as_str().unwrap_or(model),"object":"chat.completion.chunk","choices":[choice]}),
        ))
    }
    fn claude(&mut self, v: V) -> Result<Option<V>> {
        let kind = v["type"].as_str().ok_or("Missing Claude event type")?;
        if kind == "ping" {
            return Ok(None);
        }
        if kind == "message_start" && self.data.is_null() {
            self.data = v["message"].clone();
            if !self.data["content"].as_array().is_some_and(Vec::is_empty)
                || !self.data["usage"].is_object()
            {
                return Err("Invalid Claude start");
            }
            return Ok(None);
        }
        if self.data.is_null() {
            return Err("Missing Claude start");
        }
        let i = v["index"].as_u64();
        let mut choice = json!({"index":0,"delta":{},"finish_reason":null});
        match kind {
            "content_block_start" => {
                let blocks = self.data["content"]
                    .as_array_mut()
                    .ok_or("Missing blocks")?;
                if self.block.is_some() || i != Some(blocks.len() as u64) || !self.finish.is_null()
                {
                    return Err("Invalid Claude block index");
                }
                let b = &v["content_block"];
                if b["type"] != "text" {
                    return Err("Unsupported Claude block");
                }
                self.block = i;
                blocks.push(b.clone());
                if b["text"] == "" {
                    return Ok(None);
                }
                choice["delta"]["content"] = b["text"].clone();
            }
            "content_block_delta" if i.is_some() && self.block == i => {
                if v["delta"]["type"] != "text_delta" {
                    return Err("Unsupported Claude delta");
                }
                let text = &v["delta"]["text"];
                extend(&mut self.data["content"][i.unwrap() as usize]["text"], text)?;
                choice["delta"]["content"] = text.clone();
            }
            "content_block_stop" if i.is_some() && self.block == i => {
                self.block = None;
                return Ok(None);
            }
            "message_delta" if self.block.is_none() && v["usage"]["output_tokens"].is_u64() => {
                self.finish = v["delta"]["stop_reason"].clone();
                self.data["stop_reason"] = self.finish.clone();
                self.data["stop_sequence"] = v["delta"]["stop_sequence"].clone();
                self.data["usage"]
                    .as_object_mut()
                    .unwrap()
                    .extend(v["usage"].as_object().unwrap().clone());
                choice["native_finish_reason"] = self.finish.clone();
                if self.data["stop_sequence"].is_string() {
                    choice["native_stop_sequence"] = self.data["stop_sequence"].clone()
                }
                choice["finish_reason"] = json!(match self.finish.as_str() {
                    Some("max_tokens" | "model_context_window_exceeded") => "length",
                    Some("refusal") => "content_filter",
                    _ => "stop",
                });
            }
            "message_stop" if self.block.is_none() => {
                self.done = true;
                return Ok(None);
            }
            _ => return Err("Unexpected Claude event"),
        }
        Ok(Some(
            json!({"id":self.data["id"],"model":self.data["model"],"object":"chat.completion.chunk","choices":[choice]}),
        ))
    }
    pub fn finish(mut self, route: Route, rate: &str) -> Result<Completion> {
        if self.finish.as_str().is_none_or(str::is_empty)
            || (!self.done && route.provider != "google")
        {
            return Err("Incomplete stream");
        }
        match route.provider {
            "openai" => {
                let mut msg = json!({"role":"assistant","content":self.text});
                if !self.refusal.is_empty() {
                    msg["refusal"] = json!(self.refusal)
                }
                if !self.calls.is_empty() {
                    if self.text.is_empty() {
                        msg["content"] = V::Null
                    }
                    msg["tool_calls"] = json!(self.calls.into_values().collect::<Vec<_>>());
                }
                self.data["choices"] =
                    json!([{"index":0,"finish_reason":self.finish,"message":msg}])
            }
            "google" => {
                self.data["candidates"] =
                    json!([{"finishReason":self.finish,"content":{"parts":[{"text":self.text}]}}])
            }
            _ => {}
        }
        route.decode(rate, self.data)
    }
}
