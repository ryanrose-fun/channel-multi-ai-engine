use super::{
    hex,
    provider::{self, ROUTES, Route},
    reservation_error, reserve_request,
};
use serde_json::{Value, json};
use worker::*;
fn response(code: u16, body: Value) -> Result<Response> {
    let mut r = Response::from_json(&body)?.with_status(code);
    r.headers_mut().set("Cache-Control", "no-store")?;
    Ok(r)
}
pub(super) fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp_millis(Date::now().as_millis() as i64).unwrap()
}
pub fn configured(env: &Env) -> Vec<Route> {
    if env
        .var("CHANNEL_LIVE_PROVIDERS")
        .ok()
        .is_none_or(|v| v.to_string() != "enabled")
    {
        return vec![];
    }
    let when = now();
    ROUTES
        .iter()
        .copied()
        .filter(|r| {
            (r.model != provider::FLASH_LITE_35
                || env
                    .var("GEMINI_FLASH_LITE_35_ENABLED")
                    .is_ok_and(|v| v.to_string() == "true"))
                && r.rate(when).is_some()
                && env
                    .secret(r.secret)
                    .is_ok_and(|k| !k.to_string().trim().is_empty())
        })
        .collect()
}
pub async fn permitted(req: &Request, db: &D1Database, digest: &str, r: Route) -> Result<bool> {
    let ip = req
        .headers()
        .get("CF-Connecting-IP")?
        .and_then(|v| v.parse::<std::net::IpAddr>().ok())
        .map(|ip| ip.to_string());
    let ip = ip.as_deref().map(D1Type::Text).unwrap_or(D1Type::Null);
    Ok(db
        .prepare(include_str!("permit.sql"))
        .bind_refs([
            &D1Type::Text(digest),
            &ip,
            &D1Type::Text(r.provider),
            &D1Type::Text(r.model),
        ])?
        .first::<i32>(Some("allowed"))
        .await?
        == Some(1))
}
pub(super) async fn fetch(req: Request) -> Result<Response> {
    let signal = AbortSignal::from(web_sys::AbortSignal::timeout_with_u32(60000));
    Fetch::Request(req).send_with_signal(&signal).await
}
async fn fx() -> Result<(f64, f64, String)> {
    let mut r = fetch(Request::new(
        "https://api.frankfurter.dev/v1/latest?base=USD&symbols=GBP,EUR",
        Method::Get,
    )?)
    .await?;
    let v: Value = r.json().await?;
    let rate = |k: &str| {
        v["rates"][k]
            .as_f64()
            .filter(|n| *n > 0.0 && *n < 2.0)
            .ok_or(Error::RustError("Invalid FX rate".into()))
    };
    let date = v["date"].as_str().unwrap_or_default();
    if r.status_code() != 200
        || v["base"] != "USD"
        || chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err()
    {
        return Err(Error::RustError("Invalid FX quote".into()));
    }
    Ok((rate("GBP")?, rate("EUR")?, date.into()))
}
pub async fn chat(
    ctx: &Context,
    path: &str,
    req: &Request,
    env: &Env,
    db: &D1Database,
    agency: &str,
    client: &str,
    digest: &str,

    body: &Value,
    preview: bool,
) -> Result<Response> {
    let title = req
        .headers()
        .get("X-OpenRouter-Title")?
        .or(req.headers().get("X-Title")?);
    if title.as_ref().is_some_and(|t| {
        t.trim().is_empty()
            || t.encode_utf16().count() > 128
            || t.chars().any(|c| c.is_ascii_control())
    }) {
        return response(
            400,
            json!({"error":"App title must contain 1 to 128 printable characters"}),
        );
    }
    let when = now();
    let embedding = matches!(
        body["model"].as_str(),
        Some(crate::embeddings::MODEL | "openai/text-embedding-3-small")
    );
    let mut info = json!({});
    let mut plan = if embedding {
        crate::routing::Plan {
            routes: ROUTES
                .iter()
                .copied()
                .filter(|r| r.model == crate::embeddings::MODEL)
                .collect(),
            decision: json!({}),
            payload: body.clone(),
        }
    } else {
        let defaults = settings(db, agency).await?;
        let prepared = match crate::conversation::prepare(body) {
            Ok(v) => v,
            Err(e) => return response(400, e),
        };
        info = prepared.info;
        if let Err(msg) = crate::chat::validate(&prepared.body) {
            return response(400, json!({"error":msg}));
        }
        match crate::routing::select(&prepared.body, &defaults, when) {
            Ok(mut p) => {
                p.routes
                    .retain(|r| r.accepts(&p.payload, prepared.tools, prepared.images));
                if p.routes.is_empty() {
                    return response(
                        400,
                        json!({"error":"No eligible provider","message":"No route supports the requested parameters"}),
                    );
                }
                p
            }
            Err(e) => return response(400, json!({"error":e})),
        }
    };
    let streaming = body["stream"] == true;
    // The playground drill must never send its first request to OpenAI.
    // Require both the client key already checked by dispatch and its owner's session.
    let drill = if let Some(mode) = req.headers().get("X-Channel-Fallback-Test")? {
        let cookie = req.headers().get("Cookie")?;
        let owner = if let Some(token) = crate::session_token_from_cookie(cookie.as_deref()) {
            db.prepare("SELECT agency FROM sessions WHERE digest=? AND expires>unixepoch()")
                .bind_refs([&D1Type::Text(&crate::key_digest(token))])?
                .first::<String>(Some("agency"))
                .await?
        } else {
            None
        };
        if owner.as_deref() != Some(agency) {
            return response(
                403,
                json!({"error":"Use a client key in its signed-in owner workspace"}),
            );
        }
        if path != "/v1/chat/completions"
            || streaming
            || mode != "openai-429"
            || !plan
                .routes
                .iter()
                .map(|r| r.provider)
                .eq(["openai", "google"])
        {
            return response(
                400,
                json!({"error":"Fallback test requires configured OpenAI then Google chat routes"}),
            );
        }
        true
    } else {
        false
    };
    if let Some(options) = body.get("stream_options") {
        if !streaming
            || options.as_object().is_none_or(|o| {
                o.iter()
                    .any(|(k, v)| k != "include_usage" || !v.is_boolean())
            })
        {
            return response(
                400,
                json!({"error":"Use stream_options with stream:true and an optional boolean include_usage"}),
            );
        }
        plan.payload
            .as_object_mut()
            .unwrap()
            .remove("stream_options");
    }
    if streaming {
        plan.routes.retain(|r| r.supports_stream());
        if plan.routes.is_empty() {
            return response(400, json!({"error":"No route supports streaming"}));
        }
    }
    let configured = configured(env);
    let mut prepared = Vec::new();
    let mut allowed = false;
    let mut candidates = vec![];
    let mut maximum = 0;
    for r in plan.routes.iter().copied() {
        if !permitted(req, db, digest, r).await? {
            continue;
        }
        allowed = true;
        if !configured.iter().any(|c| c.model == r.model) {
            continue;
        }
        let Some(rate) = r.rate(when) else { continue };
        let mut payload = match if embedding {
            crate::embeddings::payload(body)
        } else {
            r.encode(&plan.payload)
        } {
            Ok(v) => v,
            Err(e) => return response(400, json!({"error":e})),
        };
        if streaming && r.provider != "google" {
            payload["stream"] = json!(true);
            if r.provider == "openai" {
                payload["stream_options"] = json!({"include_usage":true})
            }
        }
        let headers = Headers::new();

        let key = env.secret(r.secret)?.to_string();
        match r.provider {
            "anthropic" => {
                headers.set("x-api-key", &key)?;
                headers.set("anthropic-version", "2023-06-01")?;
            }
            "google" => headers.set("x-goog-api-key", &key)?,
            _ => headers.set("Authorization", &format!("Bearer {key}"))?,
        }
        headers.set("Content-Type", "application/json")?;
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_redirect(RequestRedirect::Manual)
            .with_body(Some(payload.to_string().into()));
        let url = if streaming && r.provider == "google" {
            r.url
                .replace(":generateContent", ":streamGenerateContent?alt=sse")
        } else {
            r.url.to_owned()
        };
        let upstream = Request::new_with_init(&url, &init)?;

        maximum = maximum.max(r.hold);
        candidates.push(json!({"model":r.model,"provider":r.provider}));
        prepared.push((r, rate, payload, upstream));
        if plan.decision["fallbacks_allowed"] == false && body["provider"].get("order").is_none() {
            break;
        }
    }
    if !allowed {
        return response(
            403,
            json!({"error":"Workspace policy excludes all eligible routes"}),
        );
    }
    if drill && prepared.len() != 2 {
        return response(
            400,
            json!({"error":"Fallback test requires configured OpenAI then Google chat routes"}),
        );
    }
    if prepared.is_empty() {
        return response(503, json!({"error":"Provider unavailable"}));
    }
    plan.decision["candidates"] = json!(candidates);
    plan.decision["max_provider_attempts"] = json!(prepared.len());
    plan.decision["can_try_another_provider"] = json!(
        prepared
            .iter()
            .any(|(r, _, _, _)| r.provider != prepared[0].0.provider)
    );
    if embedding && preview {
        let payload = &prepared[0].2;
        return response(
            200,
            json!({"model":crate::embeddings::MODEL,"provider":"openai","input_count":payload["input"].as_array().unwrap().len(),"dimensions":payload["dimensions"],"encoding_format":body["encoding_format"].as_str().unwrap_or("float"),"pricing":{"prompt":"0.000000020","completion":"0","request":"0"},"maximum_hold_micro_gbp":maximum}),
        );
    }
    if plan.decision["ordering"]
        .as_array()
        .is_some_and(|v| v.iter().any(|x| x == "price"))
    {
        let low = plan.decision["cost_tier"] == "low";
        let mut prices = vec![];
        for (r, rate, _, _) in &prepared {
            let Some(rates) = provider::Rates::lookup(rate) else {
                continue;
            };
            let mut price = json!({"model":r.model,"provider":r.provider,"input_usd_nano_per_token":rates.prompt,"output_usd_nano_per_token":rates.completion});
            if low {
                price["estimated_cost_usd_nano"] = json!(
                    rates.prompt
                        * plan.decision["estimated_input_tokens"]
                            .as_u64()
                            .unwrap_or(1)
                        + rates.completion
                            * plan.decision["output_token_budget"].as_u64().unwrap_or(256)
                )
            }
            prices.push(price)
        }
        plan.decision["price_basis"] = json!(if low {
            "estimated_input_plus_requested_output_budget"
        } else {
            "one_uncached_input_token_plus_one_output_token"
        });
        plan.decision["price_comparison"] = json!(prices);
    }
    plan.decision["required_parameters"] = json!(
        [
            "max_tokens",
            "max_completion_tokens",
            "stream",
            "stream_options",
            "tools",
            "parallel_tool_calls",
            "tool_choice",
            "top_p",
            "temperature",
            "response_format",
            "stop"
        ]
        .into_iter()
        .filter(|k| body.get(k).is_some())
        .collect::<Vec<_>>()
    );
    if preview {
        let max = body["max_completion_tokens"]
            .as_u64()
            .or_else(|| body["max_tokens"].as_u64())
            .unwrap_or(256);
        info["routing_decision"] = plan.decision;
        info["routes"] = json!(candidates);
        info["max_completion_tokens"] = json!(max);
        info["maximum_hold_micro_gbp"] = json!(maximum);
        return response(200, info);
    }
    let Ok((gbp, eur, date)) = fx().await else {
        return response(503, json!({"error":"FX unavailable"}));
    };
    let mut bytes = [0; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|_| Error::RustError("Unavailable request ID".into()))?;
    let id = hex(&bytes);
    if let Err(e) = reserve_request(db, &id, agency, client, maximum, Some(digest)).await {
        if let Some(err) = reservation_error(&e.to_string()) {
            return response(err.status, err.body);
        }
        return Err(e);
    }

    let explain = ["X-Channel-Metadata", "X-OpenRouter-Metadata"]
        .iter()
        .any(|name| req.headers().get(name).ok().flatten().as_deref() == Some("enabled"));
    if explain {
        info["routing_decision"] = plan.decision
    } else {
        info.as_object_mut()
            .unwrap()
            .remove("retained_message_indices");
    }
    let base64 = body["encoding_format"] == "base64";
    let fx = (gbp, eur, date);
    if streaming {
        let (sink, out) = crate::sse::Output::new(path, body, &id)?;
        let db = env.d1("DB")?;
        ctx.wait_until(async move {
            let result = dispatch(
                &db,
                id,
                prepared,
                fx,
                info,
                title,
                false,
                false,
                false,
                Some(&sink),
            )
            .await;
            sink.finish(result).await;
        });
        return Ok(out);
    }
    dispatch(
        db, id, prepared, fx, info, title, embedding, base64, drill, None,
    )
    .await
}
async fn dispatch(
    db: &D1Database,
    id: String,
    prepared: Vec<(Route, &'static str, Value, Request)>,
    (gbp, eur, date): (f64, f64, String),
    info: Value,
    title: Option<String>,
    embedding: bool,
    base64: bool,
    drill: bool,
    sink: Option<&crate::sse::Output>,
) -> Result<Response> {
    let mut attempts = vec![];
    let mut iter = prepared.into_iter().peekable();
    let (r, result, actual, release) = loop {
        let (r, rate, payload, upstream) = iter.next().unwrap();
        let mut reason = None;
        let start = Date::now().as_millis();
        let mut status = 0;
        let mut retry = None;
        let result = if drill && attempts.is_empty() {
            status = 429;
            reason = Some("simulated_openai_429".to_owned());
            None
        } else if let Ok(mut res) = fetch(upstream).await {
            status = res.status_code();
            if status == 429 || status == 503 {
                retry = res
                    .headers()
                    .get("Retry-After")
                    .ok()
                    .flatten()
                    .and_then(|s| provider::retry_after(&s, Date::now().as_millis() as i64));
            }
            if matches!(status, 400 | 401 | 402 | 429 | 503) {
                let detail = if matches!(status, 400 | 503)
                    || (status == 429 && !matches!(r.provider, "openai" | "anthropic" | "google"))
                {
                    res.json::<Value>().await.unwrap_or_default()
                } else {
                    Value::Null
                };
                reason = provider::rejection_reason(r.provider, status, &detail);
                None
            } else if (200..300).contains(&status) {
                if let Some(sink) = sink {
                    sink.consume(&mut res, r, rate).await
                } else {
                    let request_id = res.headers().get("x-request-id").ok().flatten();
                    res.json::<Value>().await.ok().and_then(|data| {
                        if embedding {
                            crate::embeddings::decode(
                                &payload,
                                base64,
                                request_id.as_deref()?,
                                data,
                            )
                        } else {
                            r.decode(rate, data).ok()
                        }
                    })
                }
            } else {
                None
            }
        } else {
            None
        };

        let actual = result
            .as_ref()
            .map(|v| (v.nano as f64 * gbp / 1000.).round() as i64);
        let result = result.filter(|_| actual.is_some_and(|n| n <= r.hold));
        let stream_started = sink.is_some_and(|s| s.started()) && result.is_none();
        let retryable = !stream_started
            && (matches!(status, 401 | 402 | 404 | 429)
                || matches!(
                    reason.as_deref(),
                    Some(
                        "model_high_demand"
                            | "provider_credit_exhausted"
                            | "context_length_exceeded"
                    )
                ));
        let release = !stream_started && (retryable || matches!(status, 400 | 403));
        let outcome = if result.is_some() {
            "served"
        } else if retryable {
            "unavailable"
        } else if release {
            "rejected"
        } else {
            "uncertain"
        };
        let mut entry = json!({"provider":r.provider,"model":r.model,"status":status,"outcome":outcome,"duration_ms":Date::now().as_millis().saturating_sub(start)});
        if stream_started {
            entry["reason"] = json!("stream_started");
        } else if let Some(code) = reason {
            entry["reason"] = json!(code)
        }
        if let Some(delay) = retry {
            entry["retry_after_seconds"] = json!(delay)
        }
        attempts.push(entry);
        if !retryable || iter.peek().is_none() {
            break (r, result, actual, release);
        }
    };
    let limited = release && !attempts.is_empty() && attempts.iter().all(|a| a["status"] == 429);
    let demand = release
        && attempts
            .last()
            .is_some_and(|a| a["reason"] == "model_high_demand");
    let retry = attempts
        .iter()
        .filter_map(|a| a["retry_after_seconds"].as_u64())
        .max();
    let attempts = json!(attempts);
    let audit = db
        .prepare("INSERT INTO routing_decisions(request,attempts) VALUES(?,?)")
        .bind_refs([&D1Type::Text(&id), &D1Type::Text(&attempts.to_string())])?;
    let mut writes = vec![audit];
    if let Some(t) = title {
        writes.push(
            db.prepare("INSERT INTO request_apps(request,title) VALUES(?,?)")
                .bind_refs([&D1Type::Text(&id), &D1Type::Text(t.trim())])?,
        );
    }
    let settle = |amount: f64| {
        db.prepare(super::SETTLE_REQUEST_SQL)
            .bind_refs([&D1Type::Text(&id), &D1Type::Real(amount)])
    };
    let pending = || -> Result<Response> {
        let mut out = response(
            502,
            json!({"error":"Provider settlement pending","request":id,"billing_status":"pending"}),
        )?;
        out.headers_mut().set("X-Channel-Request-Id", &id)?;
        out.headers_mut().set("x-should-retry", "false")?;
        Ok(out)
    };
    let Some(mut v) = result else {
        if release {
            writes.push(settle(0.)?)
        }
        if db.batch(writes).await.is_err() {
            return pending();
        }
        let mut body = json!({"request":id,"attempts":attempts,"billing_status":if release{"released"}else{"pending"},"message":if release{"No charge."}else{"Connection interrupted. Credit is temporarily held. Channel will release it automatically without charging for this request."}});
        let status = if demand {
            body["code"] = json!("model_high_demand");
            body["error"] = json!("Google reports high demand for this model. Try again later.");
            503
        } else if limited {
            body["code"] = json!("provider_rate_limited");
            body["error"] = json!("Provider rate limit reached");
            429
        } else {
            body["error"] = json!("Provider request failed");
            502
        };
        let mut out = response(status, body)?;
        out.headers_mut().set("X-Channel-Request-Id", &id)?;
        if !release {
            out.headers_mut().set("x-should-retry", "false")?;
        }
        if let Some(delay) = retry.filter(|_| limited || demand) {
            out.headers_mut().set("Retry-After", &delay.to_string())?;
        }
        return Ok(out);
    };
    let amount = actual.unwrap();
    let euro = (v.nano as f64 * eur / 1000.).round();
    writes.push(db.prepare("INSERT INTO openai_usage(request,provider_id,model,input_tokens,cached_tokens,output_tokens,usd_nano,gbp_per_usd,fx_date) VALUES(?,?,?,?,?,?,?,?,?)").bind_refs([&D1Type::Text(&id),&D1Type::Text(v.data["id"].as_str().unwrap()),&D1Type::Text(r.model),&D1Type::Real(v.input as f64),&D1Type::Real(v.cached as f64),&D1Type::Real(v.output as f64),&D1Type::Real(v.nano as f64),&D1Type::Real(gbp),&D1Type::Text(&date)])?);
    writes.push(
        db.prepare("INSERT INTO request_eur_fx VALUES(?,?,?)")
            .bind_refs([&D1Type::Text(&id), &D1Type::Real(eur), &D1Type::Real(euro)])?,
    );
    writes.push(settle(amount as f64)?);
    if db.batch(writes).await.is_err() {
        return pending();
    }
    v.data["usage"]["cost"] = json!(v.nano as f64 / 1e9);
    if !v.data["usage"]["prompt_tokens_details"].is_object() {
        v.data["usage"]["prompt_tokens_details"] = json!({});
    }
    v.data["usage"]["prompt_tokens_details"]["cached_tokens"] = json!(v.cached);
    if !v.data["choices"].is_null() {
        v.data["provider"] = json!(r.provider);
        v.data["usage"]["total_tokens"] = json!(v.input + v.output);
    }
    v.data["channel"] = json!({"request":id,"provider":r.provider,"attempts":attempts,"micro_gbp":amount,"usd_nano":v.nano,"micro_eur":euro});
    if let Value::Object(fields) = info {
        v.data["channel"].as_object_mut().unwrap().extend(fields)
    }
    let mut out = response(200, v.data)?;
    out.headers_mut().set("X-Channel-Request-Id", &id)?;
    Ok(out)
}

async fn settings(db: &D1Database, agency: &str) -> Result<Value> {
    let raw = db
        .prepare("SELECT config FROM workspace_routing WHERE agency=?")
        .bind_refs([&D1Type::Text(agency)])?
        .first::<String>(Some("config"))
        .await?;
    serde_json::from_str(raw.as_deref().unwrap_or("{}"))
        .map_err(|_| Error::RustError("Invalid workspace routing settings".into()))
}

pub async fn manage(
    req: &mut Request,
    env: &Env,
    db: &D1Database,
    agency: &str,
) -> Result<Response> {
    let models: Vec<_> = configured(env)
        .into_iter()
        .filter(|r| r.model != crate::embeddings::MODEL)
        .map(|r| r.model)
        .collect();
    if req.method() == Method::Get {
        return response(
            200,
            json!({"models":models,"settings":settings(db,agency).await?}),
        );
    }
    if req.method() != Method::Post {
        return response(405, json!({"error":"Use GET or POST"}));
    }
    let data = req.json::<Value>().await.unwrap_or_default();
    if !data["model"]
        .as_str()
        .is_some_and(|m| m == "" || m == "channel/auto" || models.contains(&m))
        || !matches!(data["sort"].as_str(), Some("" | "price"))
        || !data["locked"].is_boolean()
        || !matches!(data["cost_tier"].as_str(), Some("" | "low"))
        || !data["allowed_models"].is_array()
        || !data["excluded_models"].is_array()
    {
        return response(400, json!({"error":"Check the routing settings."}));
    }
    let mut rule = json!({"id":"auto-router"});
    for k in ["allowed_models", "excluded_models"] {
        if !data[k].as_array().unwrap().is_empty() {
            rule[k] = data[k].clone()
        }
    }
    if data["cost_tier"] == "low" {
        rule["cost_tier"] = json!("low")
    }
    let config =
        json!({"model":data["model"],"sort":data["sort"],"locked":data["locked"],"rule":rule});
    if !crate::routing::select(&json!({"model":"channel/auto"}), &config, now())
        .is_ok_and(|p| p.routes.iter().any(|r| models.contains(&r.model)))
    {
        return response(
            400,
            json!({"error":"No connected models match these lists."}),
        );
    }
    db.prepare("INSERT INTO workspace_routing(agency,config) VALUES(?,?) ON CONFLICT(agency) DO UPDATE SET config=excluded.config").bind_refs([&D1Type::Text(agency),&D1Type::Text(&config.to_string())])?.run().await?;
    response(200, json!({"settings":config}))
}
