use chrono::{DateTime, Utc};
use serde_json::{Value, json};

const MAX: u64 = 9_007_199_254_740_991;

/// Expose only recognised categories and bounded parameter identifiers in receipts.
pub fn rejection_reason(provider: &str, status: u16, detail: &Value) -> Option<String> {
    let error = &detail["error"];
    let message = error["message"].as_str().unwrap_or("").to_ascii_lowercase();
    let code = match (provider, status) {
        ("google", 503)
            if error["code"] == 503
                && error["status"] == "UNAVAILABLE"
                && message.contains("currently experiencing high demand")
                && detail.get("candidates").is_none()
                && detail.get("usageMetadata").is_none() =>
        {
            "model_high_demand"
        }
        ("anthropic", 400) if message.contains("credit balance is too low") => {
            "provider_credit_exhausted"
        }
        ("anthropic", 401) => "provider_authentication_failed",
        ("openai", 400) if error["code"] == "context_length_exceeded" => "context_length_exceeded",
        ("openai", 400) => {
            let param = error["param"].as_str()?;
            return ((1..=100).contains(&param.len())
                && param
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.[]-".contains(&c)))
            .then(|| format!("invalid_parameter:{param}"));
        }
        ("anthropic" | "deepseek" | "mistral" | "kimi" | "qwen" | "amazon", 402) => {
            "provider_payment_required"
        }
        ("deepseek" | "mistral" | "kimi" | "qwen" | "amazon", 429) => {
            let info = ["type", "code", "message"]
                .iter()
                .filter_map(|k| error[*k].as_str())
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_lowercase();
            if info.contains("exceeded_current_quota")
                || info.contains("recharge")
                || info.split_once("insufficient").is_some_and(|(_, s)| {
                    ["balance", "credit", "quota"]
                        .iter()
                        .any(|term| s.contains(term))
                })
            {
                "provider_quota_exhausted"
            } else {
                "provider_rate_limited"
            }
        }
        _ => return None,
    };
    Some(code.to_owned())
}

#[test]
fn receipt_rejection_categories() {
    for (provider, status, detail, expected) in [
        (
            "anthropic",
            401,
            json!({}),
            "provider_authentication_failed",
        ),
        ("anthropic", 402, json!({}), "provider_payment_required"),
        ("mistral", 402, json!({}), "provider_payment_required"),
        (
            "kimi",
            429,
            json!({"type":"Insufficient","message":"account balance"}),
            "provider_quota_exhausted",
        ),
        (
            "qwen",
            429,
            json!({"code":"exceeded_current_quota"}),
            "provider_quota_exhausted",
        ),
        (
            "amazon",
            429,
            json!({"message":"throttled"}),
            "provider_rate_limited",
        ),
        (
            "openai",
            400,
            json!({"param":"messages[1].content"}),
            "invalid_parameter:messages[1].content",
        ),
    ] {
        assert_eq!(
            rejection_reason(provider, status, &json!({"error":detail})).as_deref(),
            Some(expected)
        );
    }
    for param in ["".to_owned(), "private text".into(), "x".repeat(101)] {
        assert_eq!(
            rejection_reason("openai", 400, &json!({"error":{"param":param}})),
            None
        );
    }
}
pub fn retry_after(header: &str, now_ms: i64) -> Option<u64> {
    if header.bytes().all(|b| b.is_ascii_digit()) {
        return header.parse::<u64>().ok().filter(|n| *n <= MAX);
    }
    let date = DateTime::parse_from_rfc2822(header)
        .ok()?
        .with_timezone(&Utc);
    if date.format("%a, %d %b %Y %H:%M:%S GMT").to_string() != header {
        return None;
    }
    Some((date.timestamp_millis().saturating_sub(now_ms).max(0) as u64).div_ceil(1000))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rates {
    pub prompt: u64,
    pub cached: u64,
    pub completion: u64,
}
impl Rates {
    pub fn lookup(provider: &str) -> Option<Self> {
        let (prompt, cached, completion) = match provider {
            "deepseek" => (150, 3, 600),
            "deepseek-peak" => (300, 6, 1200),
            "mistral" => (150, 15, 600),
            "kimi" => (2000, 200, 10000),
            "qwen" | "google" => (250, 25, 1500),
            "amazon" => (1000, 30, 3000),
            "openai" => (750, 75, 4500),
            "anthropic" => (1000, 0, 5000),
            "gemini-3.5-flash-lite" => (300, 30, 2500),
            "text-embedding-3-small" => (20, 0, 0),
            _ => return None,
        };
        Some(Self {
            prompt,
            cached,
            completion,
        })
    }
    pub fn nano(self, input: u64, cached: u64, output: u64) -> Option<u64> {
        let value = input
            .checked_sub(cached)?
            .checked_mul(self.prompt)?
            .checked_add(cached.checked_mul(self.cached)?)?
            .checked_add(output.checked_mul(self.completion)?)?;
        (value <= MAX).then_some(value)
    }
}

#[derive(Debug)]
pub struct Completion {
    pub data: Value,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub nano: u64,
}
pub fn completion(provider: &str, mut data: Value) -> Result<Completion, &'static str> {
    let usage = &data["usage"];
    let input = usage["prompt_tokens"]
        .as_u64()
        .ok_or("Missing input tokens")?;
    let output = usage["completion_tokens"]
        .as_u64()
        .ok_or("Missing output tokens")?;
    let cached = [
        &usage["prompt_cache_hit_tokens"],
        &usage["prompt_tokens_details"]["cached_tokens"],
        &usage["cached_tokens"],
    ]
    .into_iter()
    .find(|v| !v.is_null())
    .unwrap_or(&json!(0))
    .as_u64()
    .ok_or("Invalid cache usage")?;
    let nano = Rates::lookup(provider)
        .ok_or("Unknown rate")?
        .nano(input, cached, output)
        .ok_or("Invalid charge")?;
    if data["id"].as_str().is_none_or(str::is_empty)
        || (!usage["total_tokens"].is_null()
            && usage["total_tokens"].as_u64() != input.checked_add(output))
    {
        return Err("Incomplete provider response");
    }
    for choice in data["choices"]
        .as_array_mut()
        .filter(|a| !a.is_empty())
        .ok_or("Missing choices")?
    {
        if !choice.is_object() {
            return Err("Invalid choice");
        }
        choice["native_finish_reason"] = choice["finish_reason"].clone();
    }
    Ok(Completion {
        data,
        input,
        output,
        cached,
        nano,
    })
}

/// Decode complete SSE records without assuming network chunks align with UTF-8 characters.
#[derive(Default)]
pub struct Events {
    pending: Vec<u8>,
    payload: Vec<String>,
}
impl Events {
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<String>, &'static str> {
        let mut events = Vec::new();
        for &byte in chunk {
            if byte != b'\n' {
                self.pending.push(byte);
                continue;
            }
            let line = std::str::from_utf8(&self.pending)
                .map_err(|_| "Invalid stream encoding")?
                .trim_end_matches('\r');
            if line.is_empty() {
                let record = self.payload.join("\n");
                self.payload.clear();
                if !record.is_empty() {
                    events.push(record)
                }
            } else if let Some(value) = line.strip_prefix("data:") {
                self.payload.push(value.trim_start().to_owned())
            }
            self.pending.clear();
        }
        Ok(events)
    }
    pub fn finish(self) -> Result<(), &'static str> {
        if !self.payload.is_empty() || !self.pending.iter().all(u8::is_ascii_whitespace) {
            Err("Incomplete stream event")
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_windows() {
        assert_eq!(retry_after("Thu, 01 Jan 1970 00:00:02 GMT", 1001), Some(1));
        assert_eq!(retry_after("9007199254740992", 0), None);
        assert_eq!(retry_after("60", 0), Some(60));
    }
    #[test]
    fn charges() {
        let rates = Rates::lookup("openai").unwrap();
        assert_eq!(rates.nano(12, 2, 1), Some(12150));
        assert_eq!(rates.nano(1, 2, 0), None);
        assert_eq!(rates.nano(u64::MAX, 0, 0), None);
        let data = json!({"id":"test","choices":[{"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":1,"prompt_cache_hit_tokens":2,"total_tokens":4}});
        let result = completion("deepseek", data).unwrap();
        assert_eq!(result.nano, 756);
        assert_eq!(result.data["choices"][0]["native_finish_reason"], "stop");
    }
    #[test]
    fn boundaries() {
        let wire = ": ping\r\ndata: £\r\ndata: two\r\n\r\ndata: [DONE]\n\n".as_bytes();
        for n in 0..=wire.len() {
            let mut s = Events::default();
            let mut result = s.feed(&wire[..n]).unwrap();
            result.extend(s.feed(&wire[n..]).unwrap());
            s.finish().unwrap();
            assert_eq!(result, ["£\ntwo", "[DONE]"]);
        }
        let mut s = Events::default();
        s.feed(b"data: unfinished\n").unwrap();
        assert!(s.finish().is_err());
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Guarantees {
    pub region: Option<&'static str>,
    pub precision: &'static str,
    pub no_collection: bool,
    pub zero_retention: bool,
    pub distillable: bool,
    pub request_usd: Option<f64>,
}
impl Guarantees {
    // Direct adapters have token charges only. Unknown privacy guarantees
    // must never satisfy a restrictive request.
    pub const DIRECT: Self = Self {
        region: None,
        precision: "unknown",
        no_collection: false,
        zero_retention: false,
        distillable: false,
        request_usd: Some(0.0),
    };
}
#[derive(Debug, Clone, Copy)]
pub struct Route {
    pub guarantees: Guarantees,
    pub provider: &'static str,
    pub model: &'static str,
    pub secret: &'static str,
    pub url: &'static str,
    pub hold: i64,
}
pub const FLASH_LITE_35: &str = "gemini-3.5-flash-lite";
pub const ROUTES: &[Route] = &[
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "openai",
        model: "gpt-5.4-mini",
        secret: "OPENAI_API_KEY",
        url: "https://api.openai.com/v1/chat/completions",
        hold: 10000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "deepseek",
        model: "deepseek-flash",
        secret: "DEEPSEEK_API_KEY",
        url: "https://api.deepseek.com/chat/completions",
        hold: 15000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "mistral",
        model: "mistral-small-2603",
        secret: "MISTRAL_API_KEY",
        url: "https://api.mistral.ai/v1/chat/completions",
        hold: 15000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "kimi",
        model: "kimi-k3.1-pro",
        secret: "MOONSHOT_API_KEY",
        url: "https://api.moonshot.ai/v1/chat/completions",
        hold: 30000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "qwen",
        model: "qwen3.6-flash",
        secret: "DASHSCOPE_API_KEY",
        url: "https://dashscope-us.aliyuncs.com/compatible-mode/v1/chat/completions",
        hold: 15000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "amazon",
        model: "global.amazon.ergo-1.0",
        secret: "AWS_BEARER_TOKEN_BEDROCK",
        url: "https://bedrock-runtime.us-east-1.amazonaws.com/openai/v1/chat/completions",
        hold: 15000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "anthropic",
        model: "claude-haiku-4-5-20251001",
        secret: "ANTHROPIC_API_KEY",
        url: "https://api.anthropic.com/v1/messages",
        hold: 15000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "google",
        model: "gemini-3.1-flash-lite",
        secret: "GEMINI_API_KEY",
        url: "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.1-flash-lite:generateContent",
        hold: 10000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "openai",
        model: crate::embeddings::MODEL,
        secret: "OPENAI_API_KEY",
        url: "https://api.openai.com/v1/embeddings",
        hold: 2000,
    },
    Route {
        guarantees: Guarantees::DIRECT,
        provider: "google",
        model: FLASH_LITE_35,
        secret: "GEMINI_API_KEY",
        url: "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent",
        hold: 10000,
    },
];
impl Route {
    pub fn supports_stream(self) -> bool {
        self.model != crate::embeddings::MODEL
            && matches!(self.provider, "openai" | "anthropic" | "google")
    }
    pub fn rate(self, now: DateTime<Utc>) -> Option<&'static str> {
        use chrono::{Datelike, Timelike};
        if self.model == FLASH_LITE_35 {
            return Some(self.model);
        }
        if self.provider != "deepseek"
            || now.weekday().number_from_monday() > 5
            || !matches!(now.hour(),1..=3|6..=9)
        {
            return Some(self.provider);
        }
        match (now.year(), now.month(), now.day()) {
            (2027, 1, 1..=3)
            | (2027, 2, 5..=13)
            | (2027, 4, 3..=5)
            | (2027, 5, 1..=5)
            | (2027, 6, 9)
            | (2027, 9, 15)
            | (2027, 10, 1..=7) => Some("deepseek"),
            (2026, 12, _) | (2027, _, _) => Some("deepseek-peak"),
            _ => None,
        }
    }
    pub fn payload(self, body: &Value) -> Result<Value, &'static str> {
        let p = crate::conversation::prepare(body).map_err(|_| "Invalid conversation")?;
        if !self.accepts(&p.body, p.tools, p.images) {
            return Err("Unsupported options for this provider");
        }
        self.encode(&p.body)
    }
    pub(crate) fn encode(self, body: &Value) -> Result<Value, &'static str> {
        crate::chat::validate(body)?;
        let object = body.as_object().ok_or("Expected an object")?;
        if object.keys().any(|k| {
            !matches!(
                k.as_str(),
                "model"
                    | "messages"
                    | "stream"
                    | "max_tokens"
                    | "max_completion_tokens"
                    | "tools"
                    | "tool_choice"
                    | "parallel_tool_calls"
                    | "response_format"
                    | "stop"
                    | "temperature"
                    | "top_p"
            )
        }) || body.get("stream").is_some_and(|s| !s.is_boolean())
        {
            return Err("Unsupported chat option");
        }
        let limit = body
            .get("max_completion_tokens")
            .or(body.get("max_tokens"))
            .map_or(Some(256), Value::as_u64)
            .filter(|v| (1..=256).contains(v))
            .ok_or("Invalid token limit")?;
        if body
            .get("max_tokens")
            .is_some_and(|v| v.as_u64() != Some(limit))
        {
            return Err("Conflicting token limits");
        }
        crate::chat::encode(self, body, limit)
    }
}
#[test]
fn outbound_contract() {
    let mut body = json!({"messages":[{"role":"user","content":"hello"}],"max_tokens":32});
    assert_eq!(
        ROUTES[0].payload(&body).unwrap()["max_completion_tokens"],
        32
    );
    assert_eq!(ROUTES[1].payload(&body).unwrap()["max_tokens"], 32);
    body["max_completion_tokens"] = json!(12);
    assert!(ROUTES[0].payload(&body).is_err());
    body["max_tokens"] = json!(12);
    body["provider"] = json!({"zdr":true});
    assert!(ROUTES[0].payload(&body).is_err());
    let date = |v: &str| v.parse::<DateTime<Utc>>().unwrap();
    assert_eq!(
        ROUTES[1].rate(date("2027-01-04T02:00:00Z")),
        Some("deepseek-peak")
    );
    assert_eq!(
        ROUTES[1].rate(date("2027-01-01T02:00:00Z")),
        Some("deepseek")
    );
    assert_eq!(ROUTES[1].rate(date("2028-01-04T02:00:00Z")), None);
}

impl Route {
    pub fn decode(self, rate: &str, v: Value) -> Result<Completion, &'static str> {
        let count = |val: &Value| {
            val.as_u64()
                .filter(|n| *n <= MAX)
                .ok_or("Invalid token count")
        };
        let optional = |val: &Value| if val.is_null() { Ok(0) } else { count(val) };
        let mut calls = Vec::new();
        let (id, model, content, reason, finish, input, cached, output, thinking) = match self
            .provider
        {
            "anthropic" => {
                let usage = &v["usage"];
                if optional(&usage["cache_creation_input_tokens"])? != 0
                    || optional(&usage["cache_read_input_tokens"])? != 0
                {
                    return Err("Unexpected cached tokens");
                }
                let mut text = String::new();
                for block in v["content"].as_array().ok_or("Missing Claude content")? {
                    if block["type"] == "tool_use" {
                        if !block["id"].is_string()
                            || !block["input"].is_object()
                            || !crate::conversation::name(&block["name"])
                        {
                            return Err("Invalid Claude tool call");
                        }
                        calls.push(json!({"id":block["id"],"type":"function","function":{"name":block["name"],"arguments":block["input"].to_string()}}));
                        continue;
                    }
                    if block["type"] != "text" {
                        return Err("Unsupported Claude content");
                    }
                    text.push_str(block["text"].as_str().ok_or("Invalid text block")?);
                }
                let reason = &v["stop_reason"];
                let finish = match reason.as_str() {
                    Some("max_tokens" | "model_context_window_exceeded") => "length",
                    Some("refusal") => "content_filter",
                    Some("tool_use") => "tool_calls",
                    _ => "stop",
                };
                (
                    &v["id"],
                    &v["model"],
                    text,
                    reason,
                    finish,
                    count(&usage["input_tokens"])?,
                    0,
                    count(&usage["output_tokens"])?,
                    None,
                )
            }
            "google" => {
                let usage = &v["usageMetadata"];
                let input = count(&usage["promptTokenCount"])?;
                let cached = optional(&usage["cachedContentTokenCount"])?;
                let thoughts = optional(&usage["thoughtsTokenCount"])?;
                let output = optional(&usage["candidatesTokenCount"])? + thoughts;
                if input + output != count(&usage["totalTokenCount"])? {
                    return Err("Inconsistent Gemini usage");
                }
                let choice = &v["candidates"][0];
                let reason = choice
                    .get("finishReason")
                    .unwrap_or(&v["promptFeedback"]["blockReason"]);
                let finish = match reason.as_str() {
                    Some("STOP") => "stop",
                    Some("MAX_TOKENS") => "length",
                    _ => "content_filter",
                };
                let text = choice["content"]["parts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|p| p["thought"] != true)
                    .filter_map(|p| p["text"].as_str())
                    .collect::<String>();
                (
                    &v["responseId"],
                    &v["modelVersion"],
                    text,
                    reason,
                    finish,
                    input,
                    cached,
                    output,
                    usage["thoughtsTokenCount"].as_u64(),
                )
            }
            _ => return completion(rate, v),
        };
        let mut data = json!({"id":id,"model":model.as_str().unwrap_or(self.model),"object":"chat.completion",
 "choices":[{"index":0,"message":{"role":"assistant","content":content},"finish_reason":finish}],
 "usage":{"prompt_tokens":input,"completion_tokens":output,"total_tokens":input+output,"prompt_tokens_details":{"cached_tokens":cached}}});
        if !calls.is_empty() {
            let msg = &mut data["choices"][0]["message"];
            if content.is_empty() {
                msg["content"] = Value::Null
            }
            msg["tool_calls"] = Value::Array(calls)
        }
        if let Some(t) = thinking {
            data["usage"]["completion_tokens_details"] = json!({"reasoning_tokens":t});
        }
        let mut result = completion(rate, data)?;
        result.data["choices"][0]["native_finish_reason"] = reason.clone();
        if let Some(stop) = v["stop_sequence"].as_str() {
            result.data["choices"][0]["native_stop_sequence"] = json!(stop)
        }
        Ok(result)
    }
}
#[test]
fn provider_formats() {
    let route = |name: &str| *ROUTES.iter().find(|r| r.provider == name).unwrap();
    let claude = route("anthropic");
    let google = route("google");
    let body = json!({"messages":[{"role":"system","content":"instruction"},{"role":"user","content":"question"}]});
    let payload = claude.payload(&body).unwrap();
    assert_eq!(payload["system"], "instruction");
    assert_eq!(payload["messages"].as_array().unwrap().len(), 1);
    assert_eq!(
        google.payload(&body).unwrap()["contents"][0]["parts"][0]["text"],
        "question"
    );
    let a=claude.decode("anthropic",json!({"id":"a","usage":{"input_tokens":2,"output_tokens":3},"content":[{"type":"text","text":"ok"}],"stop_reason":"max_tokens"})).unwrap();
    assert_eq!(a.nano, 17000);
    assert_eq!(a.data["choices"][0]["finish_reason"], "length");
    let mut data = json!({"responseId":"x","usageMetadata":{"promptTokenCount":2,"cachedContentTokenCount":1,"candidatesTokenCount":3,"thoughtsTokenCount":2,"totalTokenCount":7},"candidates":[{"finishReason":"STOP","content":{"parts":[{"thought":true,"text":"hidden"},{"text":"ok"}]}}]});
    let b = google.decode("google", data.clone()).unwrap();
    assert_eq!(b.nano, 7775);
    assert_eq!(b.data["choices"][0]["message"]["content"], "ok");
    data["usageMetadata"]["totalTokenCount"] = json!(3);
    assert!(google.decode("google", data).is_err());
}
