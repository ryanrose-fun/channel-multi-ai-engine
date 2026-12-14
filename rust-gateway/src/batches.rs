use crate::KeyOwner;
use crate::exports::reply;
use serde_json::{Value, json};
use worker::*;

pub async fn handle(
    req: &mut Request,
    db: &D1Database,
    owner: &KeyOwner,
    path: &str,
) -> Result<Response> {
    let a = D1Type::Text(&owner.agency);
    let c = owner
        .client
        .as_deref()
        .map(D1Type::Text)
        .unwrap_or(D1Type::Null);
    if path == "/v1/batches" {
        if req.method() == Method::Get {
            let data=db.prepare("SELECT id,status,request_count,created_at,updated_at FROM batch_jobs WHERE agency=? AND (? IS NULL OR client=?) ORDER BY created_at DESC,id LIMIT 100").bind_refs([&a,&c,&c])?.all().await?.results::<Value>()?;
            return reply(200, json!({"data":data}));
        }
        if req.method() != Method::Post {
            return reply(405, json!({"error":"Use GET or POST"}));
        }
        let Some(key) = req
            .headers()
            .get("Idempotency-Key")?
            .filter(|k| (1..=128).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic()))
        else {
            return reply(400, json!({"error":"Supply an Idempotency-Key header"}));
        };
        let body = req.json::<Value>().await.unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let Some(rows) = body["requests"].as_array().filter(|r| {
            body.as_object().unwrap().len() == 1
                && (1..=1000).contains(&r.len())
                && r.iter().all(|v| {
                    v["body"].is_object()
                        && v["custom_id"]
                            .as_str()
                            .is_some_and(|id| !id.trim().is_empty() && seen.insert(id))
                })
        }) else {
            return reply(
                400,
                json!({"error":"Supply 1 to 1000 requests with unique custom_id values and object bodies"}),
            );
        };
        let encoded = body.to_string();
        if encoded.len() > 1_000_000 {
            return reply(
                413,
                json!({"error":"Batch input is limited to 1,000,000 UTF-8 bytes"}),
            );
        }
        let hash = crate::key_digest(&encoded);
        let id = crate::exports::new_id("batch")?;
        let k = D1Type::Text(&key);
        // A nullable client makes a UNIQUE constraint insufficient for workspace jobs.
        db.prepare("INSERT INTO batch_jobs(id,agency,client,idempotency_key,request_hash,request_json,request_count,status) SELECT ?,?,?,?,?,?,?,'queued' WHERE NOT EXISTS(SELECT 1 FROM batch_jobs WHERE agency=? AND client IS ? AND idempotency_key=?)").bind_refs([&D1Type::Text(&id),&a,&c,&k,&D1Type::Text(&hash),&D1Type::Text(&encoded),&D1Type::Real(rows.len() as f64),&a,&c,&k])?.run().await?;
        let mut saved=db.prepare("SELECT id,status,request_count,created_at,updated_at,request_json FROM batch_jobs WHERE agency=? AND client IS ? AND idempotency_key=?").bind_refs([&a,&c,&k])?.first::<Value>(None).await?.ok_or_else(||Error::RustError("Batch lookup failed".into()))?;
        let same = saved["request_json"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .is_some_and(|v| v == body);
        if !same {
            return reply(
                409,
                json!({"error":"Idempotency-Key was already used with a different request"}),
            );
        }
        saved.as_object_mut().unwrap().remove("request_json");
        return reply(201, saved);
    }
    let rest = path.trim_start_matches("/v1/batches/");
    let (id, action) = rest.split_once('/').unwrap_or((rest, ""));
    let missing = || reply(404, json!({"error":"Unknown batch"}));
    if !id.starts_with("batch_") || id.len() != 42 || !matches!(action, "" | "cancel" | "results") {
        return missing();
    }
    let i = D1Type::Text(id);
    if action == "cancel" && req.method() == Method::Post {
        db.prepare("UPDATE batch_jobs SET status='cancelled',updated_at=unixepoch() WHERE agency=? AND id=? AND (? IS NULL OR client=?) AND status IN ('queued','cancelling')").bind_refs([&a,&i,&c,&c])?.run().await?;
    }
    let Some(mut job)=db.prepare("SELECT id,status,request_count,created_at,updated_at,request_json FROM batch_jobs WHERE agency=? AND id=? AND (? IS NULL OR client=?)").bind_refs([&a,&i,&c,&c])?.first::<Value>(None).await? else{return missing()};
    let raw = job
        .as_object_mut()
        .unwrap()
        .remove("request_json")
        .unwrap_or_default();
    if action == "cancel" {
        if req.method() != Method::Post {
            return reply(405, json!({"error":"Use POST"}));
        }
        return reply(200, json!({"id":id,"status":job["status"]}));
    }
    if req.method() != Method::Get {
        return reply(405, json!({"error":"Use GET"}));
    }
    if action == "results" {
        if !matches!(job["status"].as_str(), Some("completed" | "failed")) {
            return reply(
                202,
                json!({"error":"Batch results are not ready","id":id,"status":job["status"]}),
            );
        }
        let doc: Value = serde_json::from_str(raw.as_str().unwrap_or_default())
            .map_err(|_| Error::RustError("Invalid saved batch".into()))?;
        let items: Vec<_> = doc["requests"]
            .as_array()
            .ok_or_else(|| Error::RustError("Missing requests".into()))?
            .iter()
            .map(|v| json!({"custom_id":v["custom_id"],"status":"unavailable"}))
            .collect();
        return reply(200, json!({"id":id,"data":items}));
    }
    reply(200, job)
}
