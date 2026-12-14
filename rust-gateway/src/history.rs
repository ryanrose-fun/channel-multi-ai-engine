use crate::{KeyOwner, exports::reply};
use serde_json::{Value, json};
use worker::*;

pub fn matches(path: &str) -> bool {
    matches!(path, "/v1/logs" | "/v1/transactions" | "/v1/generation")
}

pub async fn handle(
    req: &Request,
    db: &D1Database,
    owner: &KeyOwner,
    path: &str,
) -> Result<Response> {
    if owner.client.is_some() && path != "/v1/generation" {
        return reply(403, json!({"error":"Workspace access required"}));
    }
    if req.method() != Method::Get {
        return reply(405, json!({"error":"Use GET"}));
    }
    let a = D1Type::Text(&owner.agency);
    let url = req.url()?;
    let param = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    if path == "/v1/transactions" {
        let transactions=db.prepare("SELECT recorded_at,credit_pence,fee_pence,paid_pence FROM topups WHERE agency=? ORDER BY recorded_at DESC LIMIT 100")
            .bind_refs([&a])?.all().await?.results::<Value>()?;
        return reply(200, json!({"transactions":transactions}));
    }
    if path == "/v1/generation" {
        let Some(id) = param("id").filter(|s| !s.is_empty()) else {
            return reply(
                400,
                json!({"error":"Supply a Channel request ID or completion ID"}),
            );
        };
        let client = owner
            .client
            .as_deref()
            .map(D1Type::Text)
            .unwrap_or(D1Type::Null);
        let Some(mut row)=db.prepare("SELECT r.request AS id,r.client,app.title AS app_title,r.recorded_at,s.recorded_at AS settled_at,u.provider_id,u.model,
            u.input_tokens,u.cached_tokens,u.output_tokens,u.usd_nano,u.fx_date,u.gbp_per_usd,e.eur_per_usd,e.micro_eur,s.actual AS micro_gbp,
            CASE WHEN s.request IS NULL THEN 'pending' WHEN u.request IS NULL THEN 'released' ELSE 'settled' END AS status,
            CASE WHEN s.request IS NULL THEN r.maximum ELSE 0 END AS held_micro_gbp,
            CASE WHEN json_extract(d.attempts,'$[#-1].outcome')='served' THEN json_extract(d.attempts,'$[#-1].provider') END AS serving_provider,d.attempts
            FROM reservations r LEFT JOIN settlements s USING(request) LEFT JOIN openai_usage u USING(request)
            LEFT JOIN request_apps app USING(request) LEFT JOIN request_eur_fx e USING(request) LEFT JOIN routing_decisions d USING(request)
            WHERE r.agency=?1 AND (?2 IS NULL OR r.client=?2) AND (r.request=?3 OR u.provider_id=?3)
            ORDER BY (r.request=?3) DESC,u.rowid DESC LIMIT 1")
            .bind_refs([&a,&client,&D1Type::Text(&id)])?.first::<Value>(None).await? else{return reply(404,json!({"error":"Unknown request"}))};
        row["attempts"] = serde_json::from_str(row["attempts"].as_str().unwrap_or("null"))?;
        return reply(200, json!({"data":row}));
    }
    let days = param("days").unwrap_or_else(|| "1".into());
    if !matches!(days.as_str(), "1" | "7" | "30" | "90") {
        return reply(400, json!({"error":"Unsupported date range"}));
    }
    let Some(limit) = param("limit")
        .unwrap_or_else(|| "500".into())
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=500).contains(n))
    else {
        return reply(400, json!({"error":"Use a page size from 1 to 500"}));
    };
    let client = param("client");
    let client = client.as_deref().map(D1Type::Text).unwrap_or(D1Type::Null);
    let cursor = param("cursor");
    let before = if let Some(id) = cursor.as_deref() {
        let Some(time)=db.prepare("SELECT recorded_at FROM reservations WHERE agency=?1 AND request=?2 AND (?3 IS NULL OR client=?3)")
            .bind_refs([&a,&D1Type::Text(id),&client])?.first::<String>(Some("recorded_at")).await? else{return reply(400,json!({"error":"Invalid log cursor"}))};
        Some(time)
    } else {
        None
    };
    let mut logs=db.prepare("SELECT r.request,r.recorded_at,r.client,u.model,a.title app,u.input_tokens,u.output_tokens,s.actual,
        CASE WHEN s.request IS NULL THEN 'Pending' WHEN u.request IS NULL THEN 'Released' ELSE 'Settled' END status
        FROM reservations r LEFT JOIN settlements s USING(request) LEFT JOIN openai_usage u USING(request)
        LEFT JOIN request_apps a USING(request) WHERE r.agency=?1 AND r.recorded_at>=datetime('now',?2)
        AND (?3 IS NULL OR r.client=?3) AND (?4 IS NULL OR (r.recorded_at,r.request)<(?4,?5))
        ORDER BY r.recorded_at DESC,r.request DESC LIMIT ?6")
        .bind_refs([&a,&D1Type::Text(&format!("-{days} days")),&client,&before.as_deref().map(D1Type::Text).unwrap_or(D1Type::Null),
            &cursor.as_deref().map(D1Type::Text).unwrap_or(D1Type::Null),&D1Type::Real((limit+1) as f64)])?.all().await?.results::<Value>()?;
    let next = if logs.len() > limit {
        logs.truncate(limit);
        logs[limit - 1]["request"].clone()
    } else {
        Value::Null
    };
    reply(200, json!({"logs":logs,"next_cursor":next}))
}
