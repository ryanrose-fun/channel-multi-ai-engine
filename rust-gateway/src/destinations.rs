use crate::exports::{new_id, reply};
use serde_json::{Value, json};
use worker::*;
const PRIVATE: &str = "/v1/private-endpoints";
const BROADCAST: &str = "/v1/broadcasts/destinations";
pub fn matches(path: &str) -> bool {
    [PRIVATE, BROADCAST].iter().any(|base| {
        path.strip_prefix(base)
            .is_some_and(|s| s.is_empty() || s.starts_with('/'))
    })
}
// Registration only. Actual delivery must also check resolved addresses.
fn safe(value: &str, private: bool) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if value.encode_utf16().count() > 2048
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || private && url.query().is_some()
    {
        return false;
    }
    let host = url.host_str().unwrap_or("").trim_end_matches('.');
    if host.is_empty()
        || matches!(host, "localhost" | "localhost.localdomain")
        || host.ends_with(".localhost")
        || host.ends_with(".local")
    {
        return false;
    }
    match host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(ip) => match ip.to_canonical() {
            std::net::IpAddr::V4(v) => {
                !(v.is_private()
                    || v.is_loopback()
                    || v.is_link_local()
                    || v.is_unspecified()
                    || v.is_multicast()
                    || v.is_broadcast())
            }
            std::net::IpAddr::V6(v) => {
                !(v.is_loopback()
                    || v.is_unspecified()
                    || v.is_multicast()
                    || v.is_unique_local()
                    || v.is_unicast_link_local())
            }
        },
        Err(_) => true,
    }
}
fn shape(mut row: Value, private: bool, detail: bool) -> Result<Value> {
    row["enabled"] = json!(row["enabled"] == 1);
    if !private {
        row["events"] = serde_json::from_str(row["events"].as_str().unwrap_or(""))
            .map_err(|_| Error::RustError("Invalid event list".into()))?
    }
    if detail {
        if private {
            row["routing_status"] = json!("not_enabled_for_inference")
        } else {
            row["delivery_status"] = json!("not_dispatched")
        }
    }
    Ok(row)
}
pub async fn handle(
    req: &mut Request,
    db: &D1Database,
    agency: &str,
    path: &str,
) -> Result<Response> {
    let private = path.starts_with(PRIVATE);
    let (base, table, fields, prefix) = if private {
        (
            PRIVATE,
            "private_provider_endpoints",
            "id,name,model,url,weight,enabled,created_at",
            "ep",
        )
    } else {
        (
            BROADCAST,
            "broadcast_destinations",
            "id,url,events,enabled,created_at",
            "dest",
        )
    };
    let a = D1Type::Text(agency);
    let missing = || {
        reply(
            404,
            json!({"error":if private{"Unknown private endpoint"}else{"Unknown destination"}}),
        )
    };
    if path == base {
        if req.method() == Method::Get {
            let rows = db
                .prepare(format!(
                    "SELECT {fields} FROM {table} WHERE agency=? ORDER BY created_at,id"
                ))
                .bind_refs([&a])?
                .all()
                .await?
                .results::<Value>()?;
            let data = rows
                .into_iter()
                .map(|r| shape(r, private, false))
                .collect::<Result<Vec<_>>>()?;
            return reply(200, json!({"data":data}));
        }
        if req.method() != Method::Post {
            return reply(405, json!({"error":"Use GET or POST"}));
        }
        let b = req.json::<Value>().await.unwrap_or_default();
        let url = b["url"].as_str().unwrap_or_default();
        if !safe(url, private) {
            return reply(400, json!({"error":"Supply a public HTTPS URL"}));
        }
        let id = new_id(prefix)?;
        let i = D1Type::Text(&id);
        let u = D1Type::Text(url);
        if private {
            let name = b["name"].as_str().unwrap_or_default().trim();
            let model = b["model"].as_str().unwrap_or_default();
            let weight = b["weight"].as_u64().unwrap_or_default();
            if name.is_empty()
                || name.encode_utf16().count() > 100
                || model.trim().is_empty()
                || model.encode_utf16().count() > 200
                || !(1..=100).contains(&weight)
                || b.as_object().unwrap().len() != 4
            {
                return reply(
                    400,
                    json!({"error":"Supply a name, qualified model, safe HTTPS URL and weight from 1 to 100"}),
                );
            }
            let row=db.prepare("INSERT INTO private_provider_endpoints(id,agency,name,model,url,weight) VALUES(?,?,?,?,?,?) RETURNING id,name,model,url,weight,enabled,created_at").bind_refs([&i,&a,&D1Type::Text(name),&D1Type::Text(model.trim()),&u,&D1Type::Real(weight as f64)])?.first::<Value>(None).await?.ok_or_else(||Error::RustError("Insert failed".into()))?;
            return reply(201, shape(row, true, true)?);
        }
        let Some(events) = b["events"].as_array().filter(|list| {
            !list.is_empty()
                && b.as_object().unwrap().len() == 2
                && list.iter().enumerate().all(|(i, e)| {
                    !list[..i].contains(e)
                        && matches!(
                            e.as_str(),
                            Some(
                                "request.completed"
                                    | "request.failed"
                                    | "batch.completed"
                                    | "batch.failed"
                                    | "credit.low"
                            )
                        )
                })
        }) else {
            return reply(400, json!({"error":"Supply supported unique event names"}));
        };
        db.prepare("INSERT INTO broadcast_destinations(id,agency,url,events) VALUES(?,?,?,?)")
            .bind_refs([&i, &a, &u, &D1Type::Text(&b["events"].to_string())])?
            .run()
            .await?;
        return reply(
            201,
            json!({"id":id,"url":url,"events":events,"enabled":true,"delivery_status":"not_dispatched"}),
        );
    }
    let id = &path[base.len() + 1..];
    if !id.starts_with(prefix) || id.len() != prefix.len() + 37 || id.contains('/') {
        return missing();
    }
    let i = D1Type::Text(id);
    let row = match req.method() {
        Method::Get => db
            .prepare(format!(
                "SELECT {fields} FROM {table} WHERE id=? AND agency=?"
            ))
            .bind_refs([&i, &a])?,
        Method::Patch => {
            let b = req.json::<Value>().await.unwrap_or_default();
            let Some(enabled) = b["enabled"]
                .as_bool()
                .filter(|_| b.as_object().unwrap().len() == 1)
            else {
                return reply(400, json!({"error":"Supply enabled as a boolean"}));
            };
            db.prepare(format!(
                "UPDATE {table} SET enabled=? WHERE id=? AND agency=? RETURNING id,enabled"
            ))
            .bind_refs([&D1Type::Real(if enabled { 1. } else { 0. }), &i, &a])?
        }
        Method::Delete => db
            .prepare(format!(
                "DELETE FROM {table} WHERE id=? AND agency=? RETURNING id"
            ))
            .bind_refs([&i, &a])?,
        _ => return reply(405, json!({"error":"Use GET, PATCH or DELETE"})),
    }
    .first::<Value>(None)
    .await?;
    let Some(mut row) = row else { return missing() };
    match req.method() {
        Method::Delete => reply(200, json!({"id":id,"deleted":true})),
        Method::Patch => {
            row["enabled"] = json!(row["enabled"] == 1);
            if private {
                row["routing_status"] = json!("not_enabled_for_inference")
            }
            reply(200, row)
        }
        _ => reply(200, shape(row, private, true)?),
    }
}
