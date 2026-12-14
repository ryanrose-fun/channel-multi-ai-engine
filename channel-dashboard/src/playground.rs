use super::*;
fn provider(name: &str) -> &str {
    match name {
        "deepseek" => "DeepSeek",
        "mistral" => "Mistral",
        "kimi" => "Kimi",
        "google" => "Google",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "amazon" => "Amazon",
        "qwen" => "Qwen",
        _ => name,
    }
}
fn diagnosis(a: &V) -> (String, String) {
    let reason = s(&a["reason"]);
    let pair = if a["outcome"] == "unconfigured" {
        (
            "Provider key is missing.",
            "Configure the provider key before retrying.",
        )
    } else if reason == "provider_quota_exhausted" {
        (
            "API quota exhausted.",
            "Retry after the provider restores quota.",
        )
    } else if a["status"] == 402 {
        (
            "Payment required by the provider.",
            "Retry after provider billing is active.",
        )
    } else if reason == "model_high_demand" {
        ("The model is experiencing high demand.", "Try again later.")
    } else {
        match n(&a["status"]) {
            429 => {
                return (
                    if reason == "simulated_openai_429" {
                        "Simulated rate limit."
                    } else {
                        "Provider rate limit reached."
                    }
                    .into(),
                    match a["retry_after_seconds"].as_u64() {
                        Some(delay) if delay > 0 => format!("Retry after {delay} seconds."),
                        _ => "Wait before retrying.".into(),
                    },
                );
            }
            401 | 403 => (
                "The provider rejected access.",
                "Check the provider key and model permissions before retrying.",
            ),
            404 => (
                "The provider could not find the model or endpoint.",
                "Check the model and endpoint before retrying.",
            ),
            400 => (
                "The provider rejected the request parameters.",
                "Correct the request before retrying.",
            ),
            status => {
                return (
                    if status > 0 {
                        format!("Provider returned HTTP {status}.")
                    } else {
                        "Channel could not confirm the outcome.".into()
                    },
                    "Check the request receipt before retrying.".into(),
                );
            }
        }
    };
    (pair.0.into(), pair.1.into())
}
fn failure(e: &Failure, model: &str) -> String {
    let data = &e.detail;
    if data.is_null() {
        return format!(
            "{model} · Channel could not read a response. Check Requests before retrying."
        );
    }
    let mut lines = vec![];
    let mut retry = String::new();
    for a in rows(&data["attempts"]) {
        let (why, advice) = diagnosis(a);
        retry = advice;
        let status = if n(&a["status"]) > 0 {
            format!(" (HTTP {})", a["status"])
        } else {
            String::new()
        };
        lines.push(format!(
            "{} · {}{status} — {why}",
            provider(s(&a["provider"])),
            s(&a["model"])
        ))
    }
    if lines.is_empty() {
        lines.push(format!(
            "{model} · {}",
            data["error"]
                .as_str()
                .unwrap_or("Channel rejected the request.")
        ));
        retry = if e.http == 401 {
            "Check the Channel client key before retrying."
        } else {
            "Resolve the reported issue before retrying."
        }
        .into()
    }
    if data["billing_status"] == "pending" || e.blocked {
        retry = "Do not resend yet. Check Requests for the final status.".into()
    }
    if let Some(r) = data["request"].as_str() {
        lines.push(format!("Receipt ID: {r}"))
    }
    lines.push(retry);
    lines.join("\n")
}
pub async fn clients(preferred: &str) -> Result<()> {
    let d = read("/v1/clients").await?;
    for id in ["clients", "keyClients"] {
        set(id, "");
        for c in rows(&d["clients"]) {
            option(id, s(c), s(c))
        }
    }
    if rows(&d["clients"]).iter().any(|v| v == preferred) {
        put("clients", preferred)
    }
    Ok(())
}
fn render(d: &V) {
    set(
        "total",
        &format!(
            "{} · {} · {} model usage",
            s(&d["client"]),
            s(&d["month"]),
            gbp(n(&d["total_micro_gbp"]))
        ),
    );
    set("rows", "");
    for r in rows(&d["requests"]) {
        let cost = match s(&r["status"]) {
            "pending" => format!("Pending · {} held", gbp(n(&r["held_micro_gbp"]))),
            "released" => "Hold released · £0 charged".into(),
            _ => gbp(n(&r["micro_gbp"])),
        };
        row(
            "rows",
            &[
                label(&r["recorded_at"]),
                label(&r["model"]),
                format!(
                    "{} / {}",
                    label(&r["input_tokens"]),
                    label(&r["output_tokens"])
                ),
                cost,
            ],
        );
    }
}
pub async fn statement() -> Result<()> {
    let c = val("clients");
    if !c.is_empty() {
        let data = read(&format!("/v1/statement?client={}", enc(&c))).await?;
        if c == val("clients") {
            render(&data)
        }
    }
    Ok(())
}
pub async fn models() -> Result<()> {
    let d = read("/v1/models/user").await?;
    let current = val("chat-model");
    set("chat-model", "");
    for m in rows(&d["data"]) {
        if rows(&m["endpoints"])
            .iter()
            .any(|v| v == "/v1/chat/completions")
        {
            let id = s(&m["id"]);
            option("chat-model", id, id);
            if id == current {
                put("chat-model", id)
            }
        }
    }
    Ok(())
}
fn valid(key: &str) -> bool {
    key.strip_prefix("ch_").is_some_and(|tail| {
        tail.len() == 64
            && tail
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
async fn lookup(receipt: bool) -> Result<()> {
    let key = val("clientKey").trim().to_owned();
    let output = if receipt {
        "client-receipt-result"
    } else {
        "client-statement-result"
    };
    if !valid(&key) {
        set(output, "Enter a client key in the Playground.");
        return Ok(());
    }
    let path = if receipt {
        format!("/v1/generation?id={}", enc(val("lookup-receipt").trim()))
    } else {
        "/v1/statement".into()
    };
    let result = send(&path, "GET", &key, None, &[], true).await;
    if key != val("clientKey").trim() {
        return Ok(());
    }
    let value = match result {
        Err(e) if e.http != 0 => format!("{} · {}", e.http, e.message),
        Err(e) => e.message,
        Ok(v) if receipt => {
            let r = &v["data"];
            format!(
                "{} · {} · {}",
                s(&r["client"]),
                s(&r["id"]),
                gbp(n(&r["micro_gbp"]))
            )
        }
        Ok(v) => {
            let mut lines = vec![format!(
                "{} · {}",
                s(&v["client"]),
                gbp(n(&v["total_micro_gbp"]))
            )];
            for r in rows(&v["requests"]) {
                lines.push(format!(
                    "{} · {} · {}",
                    s(&r["request"]),
                    s(&r["status"]),
                    gbp(n(&r["micro_gbp"]))
                ))
            }
            lines.join("\n")
        }
    };
    set(output, &value);
    Ok(())
}
fn chat_payload(drill: bool, model: &str, question: &str) -> V {
    let mut payload = json!({"messages":[{"role":"user","content":question}]});
    if drill {
        payload["models"] = json!(["gpt-5.4-mini", "gemini-3.5-flash-lite"])
    } else {
        payload["model"] = json!(model)
    }
    payload
}
async fn chat() -> Result<()> {
    let key = val("clientKey");
    let drill = checked("fallbackTest");
    let model = val("chat-model");
    set("answer", "");
    let mut headers = vec![("Content-Type", "application/json")];
    if drill {
        headers.push(("X-Channel-Fallback-Test", "openai-429"))
    }
    let payload = chat_payload(drill, &model, &val("question"));
    let result = send(
        "/v1/chat/completions",
        "POST",
        &key,
        Some(payload.to_string().into()),
        &headers,
        false,
    )
    .await;
    let d = match result {
        Ok(d) => d,
        Err(e) => {
            set(
                "answer",
                &failure(&e, if drill { "OpenAI / Google" } else { &model }),
            );
            return Ok(());
        }
    };
    let c = &d["channel"];
    let mut lines = vec![
        label(&d["choices"][0]["message"]["content"]),
        gbp(n(&c["micro_gbp"])),
    ];
    if drill {
        get("fallbackTest")
            .unchecked_into::<HtmlInputElement>()
            .set_checked(false);
        lines.push(label(&c["request"]));
        for a in rows(&c["attempts"]) {
            lines.push(
                ["provider", "model", "outcome", "status", "reason"]
                    .iter()
                    .map(|k| &a[*k])
                    .filter(|v| !v.is_null() && *v != "" && *v != 0)
                    .map(label)
                    .collect::<Vec<_>>()
                    .join(" · "),
            )
        }
    }
    set("answer", &lines.join("\n"));
    let statement = api("/v1/statement", &key, None).await?;
    put("clients", s(&statement["client"]));
    render(&statement);
    activity::refresh().await
}
pub fn start() {
    listen("clientKey", "input", |_| {
        set("client-receipt-result", "");
        set("client-statement-result", "")
    });
    action("read-client-receipt", "click", || lookup(true));
    action("read-client-statement", "click", || lookup(false));
    action("chat", "submit", chat);
    action("clients", "change", statement);
    action("refresh", "click", statement)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_blocks_retry() {
        let mut e = Failure::new("test");
        e.detail = json!({"attempts":[{"model":"x","provider":"openai","status":429,"retry_after_seconds":8}],"request":"abc"});
        assert_eq!(
            failure(&e, "x"),
            "OpenAI · x (HTTP 429) — Provider rate limit reached.\nReceipt ID: abc\nRetry after 8 seconds."
        );
        e.blocked = true;
        assert!(
            failure(&e, "x").ends_with("Do not resend yet. Check Requests for the final status.")
        );
        e.blocked = false;
        e.detail["billing_status"] = json!("pending");
        assert!(!failure(&e, "x").contains("8 seconds"));
    }
    #[test]
    fn drill_and_credentials() {
        assert!(valid(&format!("ch_{}", "a".repeat(64))));
        assert!(!valid(&format!("ch_{}", "A".repeat(64))));
        assert!(
            chat_payload(true, "ignored", "hello")
                .get("model")
                .is_none()
        );
        assert_eq!(chat_payload(false, "x", "hello")["model"], "x");
    }
}
