use super::{PRUNE, UPSERT, detail, snapshot};
use serde_json::{Value, json};
use worker::*;

fn status(code: u16) -> Result<Response> {
    Ok(Response::empty()?.with_status(code))
}
fn cached(value: Value, seconds: u32) -> Result<Response> {
    let r = Response::from_json(&value)?;
    r.headers()
        .set("Cache-Control", &format!("public, max-age={seconds}"))?;
    Ok(r)
}
async fn upstream(url: &str, stats: bool) -> Result<Value> {
    let mut init = RequestInit::new();
    if stats {
        init.cf.cache_everything = Some(true);
        init.cf.cache_ttl_by_status =
            Some([("200-299".into(), 1800), ("400-599".into(), 0)].into());
    }
    let signal = web_sys::AbortSignal::timeout_with_u32(if stats { 15000 } else { 60000 }).into();
    let mut r = Fetch::Request(Request::new_with_init(url, &init)?)
        .send_with_signal(&signal)
        .await?;
    if !(200..300).contains(&r.status_code()) {
        return Err(Error::RustError("Directory unavailable".into()));
    }
    Ok(r.json::<Value>().await?["data"].take())
}
#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let mut url = req.url()?;
    let path = url.path().to_owned();
    let allow = match path.as_str() {
        "/docs" | "/docs/" => {
            return Response::redirect_with_status(url.join("/docs/quickstart")?, 302);
        }
        "/llms.txt" | "/llms-full.txt" | "/app" | "/app/" | "/workspace" | "/workspace/" => {
            "GET, HEAD"
        }
        "/api/model" | "/api/models" | "/api/policy-models" => "GET",
        _ => return env.assets("ASSETS")?.fetch_request(req).await,
    };
    if req.method() != Method::Get && !(allow == "GET, HEAD" && req.method() == Method::Head) {
        let r = status(405)?;
        if path != "/api/model" {
            r.headers().set("Allow", allow)?;
        }
        return Ok(r);
    }
    match path.as_str() {
        "/llms.txt" | "/llms-full.txt" => {
            url.set_path(&format!("/docs{path}"));
            let mut init = RequestInit::new();
            init.with_method(req.method())
                .with_headers(req.headers().clone());
            env.assets("ASSETS")?
                .fetch_request(Request::new_with_init(url.as_str(), &init)?)
                .await
        }
        "/app" | "/app/" | "/workspace" | "/workspace/" => Response::redirect_with_status(
            Url::parse(if path.starts_with("/workspace") {
                "https://app.example.com/workspace"
            } else {
                "https://app.example.com/"
            })?,
            302,
        ),
        "/api/policy-models" => match futures_util::try_join!(
            upstream("https://app.example.com/v1/models", false),
            upstream("https://app.example.com/v1/endpoints/zdr", false)
        ) {
            Ok((m, z)) if m.is_array() && z.is_array() => cached(json!({"models":m,"zdr":z}), 60),
            _ => Ok(
                Response::from_json(&json!({"error":"Policy directory unavailable"}))?
                    .with_status(503),
            ),
        },
        "/api/models" => {
            let mut rows = env
                .d1("DB")?
                .prepare(include_str!("list.sql"))
                .all()
                .await?
                .results::<Value>()?;
            for row in &mut rows {
                for k in ["inputs", "outputs"] {
                    row[k] = row[k]
                        .as_str()
                        .and_then(|v| serde_json::from_str::<Vec<Value>>(v).ok())
                        .map(Value::Array)
                        .unwrap_or(json!([]));
                }
            }
            cached(Value::Array(rows), 300)
        }
        _ => {
            let query = |key: &str| {
                url.query_pairs()
                    .find(|p| p.0 == key)
                    .map(|p| p.1.into_owned())
                    .unwrap_or_default()
            };
            let id = query("id");
            let section = query("section");
            let range = query("range");
            if id.is_empty()
                || id.encode_utf16().count() > 300
                || !section.is_empty()
                    && detail::stats(&section, &id, &Value::Null, &range).is_none()
            {
                return status(400);
            }
            let Some(row)=env.d1("DB")?.prepare("SELECT metadata, weekly_usage, usage_unit, observed_at FROM openrouter_models LEFT JOIN openrouter_model_metrics USING(id) WHERE id=?").bind(&[id.as_str().into()])?.first::<Value>(None).await? else{return status(404)};
            let model: Value = serde_json::from_str(row["metadata"].as_str().unwrap_or(""))?;
            let Some(u) = detail::stats(&section, &id, &model, &range) else {
                return cached(
                    json!({"model":model,"weeklyUsage":row["weekly_usage"],"unit":row["usage_unit"],"observedAt":row["observed_at"]}),
                    300,
                );
            };
            match upstream(u.as_str(), true)
                .await
                .ok()
                .and_then(|d| detail::project(&section, &d))
            {
                Some(v) => cached(v, 300),
                None => status(502),
            }
        }
    }
}

async fn refresh(env: Env, at: String) -> Result<()> {
    let db = env.d1("DB")?;
    let data = upstream(
        "https://openrouter.ai/api/frontend/v1/public/catalog/models/find",
        false,
    )
    .await?;
    let ids = db
        .prepare("SELECT id FROM openrouter_models")
        .all()
        .await?
        .results::<Value>()?
        .iter()
        .filter_map(|r| r["id"].as_str().map(String::from))
        .collect();
    let rows = snapshot(&ids, &data, &at, true).map_err(|e| Error::RustError(e.into()))?;
    let mut batch = vec![];
    for chunk in rows.chunks(100) {
        batch.push(
            db.prepare(UPSERT)
                .bind(&[serde_json::to_string(chunk)?.into()])?,
        )
    }
    batch.push(db.prepare(PRUNE).bind(&[at.into()])?);
    db.batch(batch).await?;
    Ok(())
}
#[event(scheduled)]
async fn scheduled(event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    let at = js_sys::Date::new(&event.schedule().into())
        .to_iso_string()
        .into();
    if let Err(e) = refresh(env, at).await {
        console_error!("Metrics refresh failed: {e}");
    }
}
