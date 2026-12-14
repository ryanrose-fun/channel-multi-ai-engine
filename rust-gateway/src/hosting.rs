use crate::exports::{new_id, reply};
use serde_json::{Value, json};
use worker::*;

const PART: u64 = 8 * 1024 * 1024;
const MAX: u64 = 16 * 1024 * 1024 * 1024;

pub fn matches(path: &str) -> bool {
    path == "/v1/hosting" || path.starts_with("/v1/hosting/")
}
fn error(code: u16, msg: &str) -> Result<Response> {
    reply(code, json!({"error":msg}))
}

fn valid_name(s: &str) -> bool {
    (6..=155).contains(&s.encode_utf16().count())
        && s.to_ascii_lowercase().ends_with(".gguf")
        && !s.contains(['/', '\\', '\u{2028}', '\u{2029}'])
        && !s.bytes().any(|b| b < 32)
}

async fn create(req: &mut Request, db: &D1Database, env: &Env, agency: &str) -> Result<Response> {
    let data = req.json::<Value>().await.unwrap_or_default();
    let bytes = data["bytes"].as_u64().unwrap_or_default();
    let name = data["filename"].as_str().unwrap_or_default();
    if !valid_name(name) || !(4..=MAX).contains(&bytes) {
        return error(400, "Choose a GGUF model up to 16 GiB.");
    }
    let bucket = env.bucket("MODEL_FILES")?;
    let id = new_id("")?;
    let a = D1Type::Text(agency);
    let i = D1Type::Text(&id);
    let size = D1Type::Real(bytes as f64);
    let result=db.prepare("INSERT INTO hosted_models(id,agency,filename,bytes)
        SELECT ?,?,?,? WHERE (SELECT COALESCE(SUM(bytes),0) FROM hosted_models WHERE agency=?) + ? <= ?
        AND (SELECT COUNT(*) FROM hosted_models WHERE agency=?) < 16")
        .bind_refs([&i,&a,&D1Type::Text(name),&size,&a,&size,&D1Type::Real((MAX*2) as f64),&a])?.run().await?;
    if result.meta()?.and_then(|m| m.changes) != Some(1) {
        return error(
            409,
            "Workspace storage is full. Remove an upload and try again.",
        );
    }
    let key = format!("{agency}/{id}");
    let upload = bucket.create_multipart_upload(key).execute().await;
    let saved = match &upload {
        Ok(u) => {
            let upload_id = u.upload_id().await;
            async {
                let update = db
                    .prepare("UPDATE hosted_models SET upload_id=? WHERE id=? AND agency=?")
                    .bind_refs([&D1Type::Text(&upload_id), &i, &a])?
                    .run()
                    .await?;
                Ok::<_, Error>(update.meta()?.and_then(|m| m.changes) == Some(1))
            }
            .await
            .unwrap_or(false)
        }
        Err(_) => false,
    };
    if !saved {
        if let Ok(u) = upload {
            let _ = u.abort().await;
        }
        db.prepare("DELETE FROM hosted_models WHERE id=? AND agency=?")
            .bind_refs([&i, &a])?
            .run()
            .await?;
        return error(502, "Unable to initialise model upload");
    }
    reply(201, json!({"id":id,"partSize":PART}))
}

pub async fn handle(
    req: &mut Request,
    db: &D1Database,
    env: &Env,
    agency: &str,
    path: &str,
) -> Result<Response> {
    let a = D1Type::Text(agency);
    if path == "/v1/hosting" {
        return match req.method() {
            Method::Get => {
                let models=db.prepare("SELECT id,filename,bytes,state FROM hosted_models WHERE agency=? ORDER BY created DESC")
                    .bind_refs([&a])?.all().await?.results::<Value>()?;
                reply(200, json!({"models":models}))
            }
            Method::Post => create(req, db, env, agency).await,
            _ => error(405, "Use GET or POST"),
        };
    }
    let unknown = || error(404, "Unknown upload");
    let parts: Vec<_> = path.trim_start_matches("/v1/hosting/").split('/').collect();
    let id = parts[0];
    if id.len() != 36
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f' | b'-'))
    {
        return unknown();
    }
    let i = D1Type::Text(id);
    let Some(row) = db
        .prepare("SELECT upload_id,bytes FROM hosted_models WHERE agency=? AND id=?")
        .bind_refs([&a, &i])?
        .first::<Value>(None)
        .await?
    else {
        return unknown();
    };
    let size = row["bytes"]
        .as_u64()
        .ok_or_else(|| Error::RustError("Invalid stored size".into()))?;
    let bucket = env.bucket("MODEL_FILES")?;
    let key = format!("{agency}/{id}");
    let upload = row["upload_id"]
        .as_str()
        .map(|u| bucket.resume_multipart_upload(&key, u))
        .transpose()?;
    match &parts[1..] {
        [] if req.method() == Method::Delete => {
            if let Some(u) = upload
                && bucket.head(&key).await?.is_none()
                && let Err(e) = u.abort().await
                && !e.to_string().contains("10024")
                && bucket.head(&key).await?.is_none()
            {
                return Err(e);
            }
            bucket.delete(&key).await?;
            db.prepare("DELETE FROM hosted_models WHERE id=? AND agency=?")
                .bind_refs([&i, &a])?
                .run()
                .await?;
            return reply(200, json!({"removed":true}));
        }
        ["complete"] if req.method() == Method::Post => {
            if bucket.head(&key).await?.is_none() {
                let data = req.json::<Value>().await.unwrap_or_default();
                let invalid = || error(400, "Incomplete model upload");
                let (Some(u), Some(list)) = (upload, data["parts"].as_array()) else {
                    return invalid();
                };
                if list.len() as u64 != size.div_ceil(PART) {
                    return invalid();
                }
                let mut ordered = Vec::new();
                for (index, p) in list.iter().enumerate() {
                    let Some(etag) = p["etag"].as_str() else {
                        return invalid();
                    };
                    if p["partNumber"] != index + 1 {
                        return invalid();
                    }
                    ordered.push(UploadedPart::new((index + 1) as u16, etag.to_owned()));
                }
                u.complete(ordered).await?;
            }
            db.prepare(
                "UPDATE hosted_models SET state='stored',upload_id=NULL WHERE id=? AND agency=?",
            )
            .bind_refs([&i, &a])?
            .run()
            .await?;
            return reply(200, json!({"state":"stored"}));
        }
        ["parts", num] => {
            let Ok(n) = num.parse::<u16>() else {
                return unknown();
            };
            if !(1..=9999).contains(&n) || n.to_string() != *num {
                return unknown();
            }
            if let Some(u) = upload
                && req.method() == Method::Put
            {
                let expected = size.saturating_sub((n as u64 - 1) * PART).min(PART);
                if expected == 0
                    || req
                        .headers()
                        .get("Content-Length")?
                        .and_then(|s| s.parse::<u64>().ok())
                        != Some(expected)
                {
                    return error(400, "Incorrect part size");
                }
                let bytes = req.bytes().await?;
                if bytes.len() as u64 != expected || n == 1 && !bytes.starts_with(b"GGUF") {
                    return error(400, "Invalid GGUF part");
                }
                let result = u.upload_part(n, bytes).await?;
                return reply(
                    200,
                    json!({"partNumber":result.part_number(),"etag":result.etag()}),
                );
            }
        }
        [] | ["complete"] => {}
        _ => return unknown(),
    }
    error(400, "Invalid upload operation")
}
