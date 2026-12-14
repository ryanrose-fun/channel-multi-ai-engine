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
fn now() -> chrono::DateTime<chrono::Utc> {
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
            r.rate(when).is_some()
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
    req: &Request,
    env: &Env,
    db: &D1Database,
    agency: &str,
    client: &str,
    digest: &str,
    body: &Value,
) -> Result<Response> {
    let model = body["model"].as_str().unwrap_or_default();
    let Some(r) = configured(env)
        .into_iter()
        .find(|r| model == r.model || model == format!("{}/{}", r.provider, r.model))
    else {
        return response(503, json!({"error":"Provider unavailable"}));
    };
    if !permitted(req, db, digest, r).await? {
        return response(
            403,
            json!({"error":"Model unavailable under current policy"}),
        );
    }
    let embedding = r.model == crate::embeddings::MODEL;
    let payload = match if embedding {
        crate::embeddings::payload(body)
    } else {
        r.payload(body)
    } {
        Ok(p) => p,
        Err(e) => return response(400, json!({"error":e})),
    };
    let Ok((gbp, eur, date)) = fx().await else {
        return response(503, json!({"error":"FX unavailable"}));
    };
    let Some(rate) = r.rate(now()) else {
        return response(503, json!({"error":"Rate unavailable"}));
    };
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
    let upstream = Request::new_with_init(r.url, &init)?;
    let mut bytes = [0; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|_| Error::RustError("Unavailable request ID".into()))?;
    let id = hex(&bytes);
    if let Err(e) = reserve_request(db, &id, agency, client, r.hold, Some(digest)).await {
        if let Some(err) = reservation_error(&e.to_string()) {
            return response(err.status, err.body);
        }
        return Err(e);
    }
    let mut status = 0;
    let mut retry = None;
    let result = if let Ok(mut res) = fetch(upstream).await {
        status = res.status_code();
        if status == 429 {
            retry = res
                .headers()
                .get("Retry-After")
                .ok()
                .flatten()
                .and_then(|s| provider::retry_after(&s, Date::now().as_millis() as i64));
        }
        if (200..300).contains(&status) {
            let request_id = res.headers().get("x-request-id").ok().flatten();
            res.json::<Value>().await.ok().and_then(|data| {
                if embedding {
                    crate::embeddings::decode(
                        &payload,
                        body["encoding_format"] == "base64",
                        request_id.as_deref()?,
                        data,
                    )
                } else {
                    r.decode(rate, data).ok()
                }
            })
        } else {
            None
        }
    } else {
        None
    };
    let release = matches!(status, 400 | 401 | 402 | 403 | 404 | 429);
    let actual = result
        .as_ref()
        .map(|v| (v.nano as f64 * gbp / 1000.).round() as i64);
    let result = result.filter(|_| actual.is_some_and(|n| n <= r.hold));
    let outcome = if result.is_some() {
        "served"
    } else if release {
        "rejected"
    } else {
        "uncertain"
    };
    let attempts =
        json!([{"model":r.model,"provider":r.provider,"status":status,"outcome":outcome}]);
    let audit = db
        .prepare("INSERT INTO routing_decisions(request,attempts) VALUES(?,?)")
        .bind_refs([&D1Type::Text(&id), &D1Type::Text(&attempts.to_string())])?;
    let mut writes = vec![audit];
    let settle = |amount: f64| {
        db.prepare(super::SETTLE_REQUEST_SQL)
            .bind_refs([&D1Type::Text(&id), &D1Type::Real(amount)])
    };
    let pending = || -> Result<Response> {
        let mut out = response(
            502,
            json!({"error":"Provider settlement pending","request":id,"billing_status":"pending"}),
        )?;
        out.headers_mut().set("x-should-retry", "false")?;
        Ok(out)
    };
    let Some(mut v) = result else {
        if release {
            writes.push(settle(0.)?)
        }
        if db.batch(writes).await.is_err() || !release {
            return pending();
        }
        let mut out = response(
            if status == 429 { 429 } else { 502 },
            json!({"error":"Provider rejected request","request":id,"billing_status":"released"}),
        )?;
        if let Some(s) = retry {
            out.headers_mut().set("Retry-After", &s.to_string())?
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
    v.data["channel"] = json!({"request":id,"provider":r.provider,"attempts":attempts,"micro_gbp":amount,"usd_nano":v.nano,"micro_eur":euro});
    let mut out = response(200, v.data)?;
    out.headers_mut().set("X-Channel-Request-Id", &id)?;
    Ok(out)
}
