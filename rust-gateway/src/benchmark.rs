//! Synthetic reservations only. Excluded from the default Worker.
use serde_json::{Value, json};
use worker::{Date, Env, Method, Request, Response, Result};

pub async fn handle(req: &mut Request, env: &Env) -> Result<Response> {
    let start = Date::now().as_millis();
    let auth = req.headers().get("authorization")?.unwrap_or_default();
    if !env.secret("BENCH_KEY").ok().is_some_and(|key| {
        !key.to_string().is_empty()
            && super::constant_time_ascii_eq(&auth, &format!("Bearer {key}"))
    }) {
        return Response::empty().map(|r| r.with_status(403));
    }
    if req.method() != Method::Post {
        return Response::empty().map(|r| r.with_status(405));
    }
    let b = req.json::<Value>().await.unwrap_or_default();
    let agency = b["agency"].as_str().unwrap_or_default();
    let client = b["client"].as_str().unwrap_or_default();
    let id = b["id"].as_str().unwrap_or_default();
    let valid = agency
        .strip_prefix("synthetic-bench-")
        .and_then(|a| a.rsplit_once('-'))
        .is_some_and(|(tag, n)| {
            tag.len() == 36
                && tag
                    .bytes()
                    .all(|c| matches!(c,b'a'..=b'f'|b'0'..=b'9'|b'-'))
                && matches!(n, "0" | "1" | "2" | "3" | "4")
        });
    if !valid || !matches!(client, "a" | "b") || !(0..40).any(|i| id == format!("{agency}-{i}")) {
        return Response::empty().map(|r| r.with_status(400));
    }
    let accepted =
        match super::reserve_request(&env.d1("DB")?, id, agency, client, 5_000_000, None).await {
            Ok(()) => true,
            Err(e) if e.to_string().contains("insufficient credit") => false,
            Err(e) => return Err(e),
        };
    Response::from_json(&json!({"accepted":accepted,"ms":Date::now().as_millis()-start}))
}
