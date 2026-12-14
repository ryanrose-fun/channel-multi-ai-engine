use serde_json::{Value, json};
use worker::*;
fn valid(slug: &str) -> bool {
    (1..=64).contains(&slug.len())
        && !slug.starts_with('-')
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn reply(code: u16, data: Value) -> Result<Response> {
    let mut r = Response::from_json(&data)?.with_status(code);
    r.headers_mut().set("Cache-Control", "no-store")?;
    Ok(r)
}
fn parse(row: &Value) -> Result<Value> {
    serde_json::from_str(row["config"].as_str().unwrap_or_default())
        .map_err(|_| Error::RustError("Invalid stored preset".into()))
}
async fn load(db: &D1Database, agency: &str, slug: &str) -> Result<Option<Value>> {
    db.prepare("SELECT config FROM workspace_presets WHERE agency=? AND slug=?")
        .bind_refs([&D1Type::Text(agency), &D1Type::Text(slug)])?
        .first::<Value>(None)
        .await?
        .as_ref()
        .map(parse)
        .transpose()
}
pub async fn apply(db: &D1Database, agency: &str, b: &mut Value) -> Result<Option<Response>> {
    let alias = b["model"].as_str().and_then(|m| m.strip_prefix("@preset/"));
    if alias.is_none() && b.get("preset").is_none() {
        return Ok(None);
    }
    let slug = alias.or_else(|| b["preset"].as_str()).unwrap_or("");
    if !valid(slug)
        || b.get("preset").is_some() && b.get("model").is_some()
        || b.get("models").is_some()
        || b.get("provider").is_some()
    {
        return reply(
            400,
            json!({"error":"Supply one valid preset without model or provider overrides"}),
        )
        .map(Some);
    }
    let Some(config) = load(db, agency, slug).await? else {
        return reply(404, json!({"error":"Unknown preset"})).map(Some);
    };
    if let Some(max) = config["max_tokens"].as_u64() {
        for k in ["max_tokens", "max_completion_tokens"] {
            if b.get(k).is_some_and(|n| n.as_u64().is_none_or(|v| v > max)) {
                return reply(
                    400,
                    json!({"error":"Requested output exceeds preset max_tokens"}),
                )
                .map(Some);
            }
        }
        if b.get("max_tokens").is_none() && b.get("max_completion_tokens").is_none() {
            b["max_tokens"] = json!(max)
        }
    }
    if config.get("models").is_some() || config.get("provider").is_some() {
        return reply(400, json!({"error":"Unsupported saved routing policy"})).map(Some);
    }
    b.as_object_mut().unwrap().remove("preset");
    b["model"] = config["model"].clone();
    Ok(None)
}
pub async fn manage(
    req: &mut Request,
    db: &D1Database,
    agency: &str,
    path: &str,
) -> Result<Response> {
    let url = req.url()?;
    let slugs: Vec<_> = url
        .query_pairs()
        .filter(|(k, _)| k == "slug")
        .map(|(_, v)| v)
        .collect();
    let a = D1Type::Text(agency);
    let (slug, config) = if let Some(rest) = path.strip_prefix("/v1/presets/") {
        let Some((slug, op)) = rest.split_once('/').filter(|(s, _)| valid(s)) else {
            return reply(404, json!({"error":"Unknown preset path"}));
        };
        let s = D1Type::Text(slug);
        match (op, req.method()) {
            ("revisions", Method::Get) => {
                let mut rows=db.prepare("SELECT id,config,created_at FROM workspace_preset_revisions WHERE agency=? AND slug=? ORDER BY id DESC").bind_refs([&a,&s])?.all().await?.results::<Value>()?;
                if rows.is_empty() {
                    return reply(404, json!({"error":"Unknown preset"}));
                }
                for row in &mut rows {
                    row["config"] = parse(row)?
                }
                return reply(200, json!({"data":rows}));
            }
            ("restore", Method::Post) => {
                let body = req.json::<Value>().await.unwrap_or_default();
                let Some(id) = body["revision"]
                    .as_u64()
                    .filter(|i| (1..=9007199254740991).contains(i))
                else {
                    return reply(400, json!({"error":"Supply a valid preset revision ID"}));
                };
                let Some(row)=db.prepare("SELECT config FROM workspace_preset_revisions WHERE agency=? AND slug=? AND id=?").bind_refs([&a,&s,&D1Type::Real(id as f64)])?.first::<Value>(None).await? else{return reply(404,json!({"error":"Unknown preset revision"}))};
                (slug.to_owned(), parse(&row)?)
            }
            ("restore" | "revisions", _) => {
                return reply(405, json!({"error":"Invalid preset method"}));
            }
            _ => return reply(404, json!({"error":"Unknown preset path"})),
        }
    } else {
        match req.method() {
            Method::Get if slugs.is_empty() => {
                let mut rows = db
                    .prepare(
                        "SELECT slug,config FROM workspace_presets WHERE agency=? ORDER BY slug",
                    )
                    .bind_refs([&a])?
                    .all()
                    .await?
                    .results::<Value>()?;
                for row in &mut rows {
                    row["config"] = parse(row)?
                }
                return reply(200, json!({"data":rows}));
            }
            Method::Get | Method::Delete => {
                if slugs.len() != 1 || !valid(&slugs[0]) {
                    return reply(400, json!({"error":"Supply one valid preset slug"}));
                }
                let slug = slugs[0].as_ref();
                if req.method() == Method::Delete {
                    if db.prepare("DELETE FROM workspace_presets WHERE agency=? AND slug=? RETURNING slug").bind_refs([&a,&D1Type::Text(slug)])?.first::<Value>(None).await?.is_some(){return reply(200,json!({"deleted":slug}))}
                } else if let Some(c) = load(db, agency, slug).await? {
                    return reply(200, json!({"data":{"slug":slug,"config":c}}));
                }
                return reply(404, json!({"error":"Unknown preset"}));
            }
            Method::Post => {
                let body = req.json::<Value>().await.unwrap_or_default();
                (
                    body["slug"].as_str().unwrap_or("").to_string(),
                    body["config"].clone(),
                )
            }
            _ => return reply(405, json!({"error":"Use GET, POST or DELETE"})),
        }
    };
    let encoded = config.to_string();
    if !valid(&slug)
        || encoded.len() > 4096
        || config.as_object().is_none_or(|m| {
            m.keys()
                .any(|k| !matches!(k.as_str(), "model" | "max_tokens"))
        })
        || !crate::provider::ROUTES.iter().any(|r| {
            r.model != crate::embeddings::MODEL
                && (config["model"] == r.model
                    || config["model"] == format!("{}/{}", r.provider, r.model))
        })
        || config
            .get("max_tokens")
            .is_some_and(|n| n.as_u64().is_none_or(|v| !(1..=256).contains(&v)))
    {
        return reply(
            400,
            json!({"error":"Supply a valid slug, direct chat model and optional max_tokens (1-256)"}),
        );
    }
    let save = |sql: &str| {
        db.prepare(sql)
            .bind_refs([&a, &D1Type::Text(&slug), &D1Type::Text(&encoded)])
    };
    db.batch(vec![save("INSERT INTO workspace_presets(agency,slug,config) VALUES(?,?,?) ON CONFLICT(agency,slug) DO UPDATE SET config=excluded.config")?,save("INSERT INTO workspace_preset_revisions(agency,slug,config) VALUES(?,?,?)")?]).await?;
    reply(200, json!({"slug":slug,"config":config}))
}
