use crate::{exports::reply, live, provider::ROUTES};
use serde_json::{Value, json};
use worker::*;

pub fn matches(path: &str) -> bool {
    matches!(
        path,
        "/v1/guardrails/providers" | "/v1/guardrails/workspace" | "/v1/security/ips"
    ) || path.starts_with("/v1/guardrails/keys/")
}
fn error(status: u16, msg: &str) -> Result<Response> {
    reply(status, json!({"error":msg}))
}
fn unique(v: &Value, known: impl Fn(&str) -> bool) -> bool {
    let mut seen = std::collections::HashSet::new();
    v.as_array().is_some_and(|list| {
        list.iter()
            .all(|p| p.as_str().is_some_and(|s| known(s) && seen.insert(s)))
    })
}
pub async fn privacy(req: &mut Request, db: &D1Database) -> Result<Response> {
    let denied = || error(403, "Account sign-in required");
    if req.headers().has("Authorization")? {
        return denied();
    }
    let cookie = req.headers().get("Cookie")?;
    let Some(token) = crate::session_token_from_cookie(cookie.as_deref()) else {
        return denied();
    };
    let Some(id) = db
        .prepare("SELECT agency FROM sessions WHERE digest=? AND expires>unixepoch()")
        .bind_refs([&D1Type::Text(&crate::key_digest(token))])?
        .first::<String>(Some("agency"))
        .await?
    else {
        return denied();
    };
    let a = D1Type::Text(&id);
    if req.method() == Method::Get {
        let row = db
            .prepare("SELECT zdr,blocked FROM account_privacy WHERE account=?")
            .bind_refs([&a])?
            .first::<Value>(None)
            .await?
            .unwrap_or_default();
        let blocked: Value = serde_json::from_str(row["blocked"].as_str().unwrap_or("[]"))?;
        return reply(200, json!({"zdr":row["zdr"]==1,"blocked":blocked}));
    }
    if req.method() != Method::Post {
        return error(405, "Use GET or POST");
    }
    let b = req.json::<Value>().await.unwrap_or_default();
    let invalid = || error(400, "Invalid privacy settings");
    let (Some(zdr), Some(list)) = (b["zdr"].as_bool(), b["blocked"].as_array()) else {
        return invalid();
    };
    let mut blocked = Vec::new();
    for p in list {
        if !ROUTES.iter().any(|r| p == r.provider) {
            return invalid();
        }
        if !blocked.contains(&p) {
            blocked.push(p)
        }
    }
    db.prepare("INSERT OR REPLACE INTO account_privacy(account,zdr,blocked) VALUES(?,?,?)")
        .bind_refs([
            &a,
            &D1Type::Integer(zdr as i32),
            &D1Type::Text(&json!(blocked).to_string()),
        ])?
        .run()
        .await?;
    reply(200, json!({"ok":true}))
}

pub async fn handle(
    req: &mut Request,
    db: &D1Database,
    env: &Env,
    agency: &str,
    path: &str,
) -> Result<Response> {
    let a = D1Type::Text(agency);
    let method = req.method();
    if path == "/v1/security/ips" {
        if method == Method::Get {
            let row = db
                .prepare("SELECT addresses FROM workspace_ip_rules WHERE agency=?")
                .bind_refs([&a])?
                .first::<String>(Some("addresses"))
                .await?;
            let addresses: Value = serde_json::from_str(row.as_deref().unwrap_or("[]"))?;
            return reply(200, json!({"addresses":addresses}));
        }
        if method != Method::Post {
            return error(405, "Use GET or POST");
        }
        let b = req.json::<Value>().await.unwrap_or_default();
        let invalid = || error(400, "Enter individual IPv4 or IPv6 addresses");
        let Some(list) = b["addresses"].as_array().filter(|v| v.len() <= 100) else {
            return invalid();
        };
        let mut addresses = Vec::new();
        for p in list {
            let Some(ip) = p.as_str().and_then(|s| s.parse::<std::net::IpAddr>().ok()) else {
                return invalid();
            };
            if !addresses.contains(&ip) {
                addresses.push(ip)
            }
        }
        if addresses.is_empty() {
            db.prepare("DELETE FROM workspace_ip_rules WHERE agency=?")
                .bind_refs([&a])?
                .run()
                .await?;
        } else {
            db.prepare("INSERT OR REPLACE INTO workspace_ip_rules(agency,addresses) VALUES(?,?)")
                .bind_refs([&a, &D1Type::Text(&json!(addresses).to_string())])?
                .run()
                .await?;
        }
        return reply(200, json!({"ok":true}));
    }
    let routes = live::configured(env);
    let provider = |p: &str| routes.iter().any(|r| r.provider == p);
    if let Some(id) = path.strip_prefix("/v1/guardrails/keys/") {
        let i = D1Type::Text(id);
        if id.len()!=64||!id.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase())||
            db.prepare("SELECT digest FROM channel_keys WHERE digest=? AND agency=? AND client IS NOT NULL").bind_refs([&i,&a])?.first::<String>(Some("digest")).await?.is_none(){
            return error(404,"Unknown client key")
        }
        if method == Method::Get {
            let row = db
                .prepare(
                    "SELECT allowed_providers FROM key_provider_rules WHERE digest=? AND agency=?",
                )
                .bind_refs([&i, &a])?
                .first::<String>(Some("allowed_providers"))
                .await?;
            let providers: Value = serde_json::from_str(row.as_deref().unwrap_or("null"))?;
            return reply(200, json!({"allowed_providers":providers}));
        }
        if method == Method::Delete {
            db.prepare("DELETE FROM key_provider_rules WHERE digest=? AND agency=?")
                .bind_refs([&i, &a])?
                .run()
                .await?;
            return reply(200, json!({"allowed_providers":null}));
        }
        if method != Method::Put {
            return error(405, "Use GET, PUT or DELETE");
        }
        let b = req.json::<Value>().await.unwrap_or_default();
        if b.as_object().is_none_or(|o| o.len() != 1) || !unique(&b["allowed_providers"], provider)
        {
            return error(
                400,
                "Supply an allowed_providers list of unique connected providers",
            );
        }
        db.prepare("INSERT INTO key_provider_rules(digest,agency,allowed_providers) VALUES(?,?,?) ON CONFLICT(digest) DO UPDATE SET allowed_providers=excluded.allowed_providers")
            .bind_refs([&i,&a,&D1Type::Text(&b["allowed_providers"].to_string())])?.run().await?;
        return reply(200, b);
    }
    let full = path == "/v1/guardrails/workspace";
    if method == Method::Get {
        let row=db.prepare("SELECT (SELECT providers FROM workspace_provider_rules WHERE agency=?1) providers,
            (SELECT config FROM workspace_routing WHERE agency=?1) routing,m.models,m.zdr,m.tools,p.zdr account_zdr,p.blocked FROM (SELECT ?1 agency) w
            LEFT JOIN workspace_model_rules m USING(agency) LEFT JOIN account_workspaces aw ON aw.agency=w.agency LEFT JOIN account_privacy p ON p.account=coalesce(aw.account,w.agency)")
            .bind_refs([&a])?.first::<Value>(None).await?.unwrap_or_default();
        let mut out = json!({"providers":serde_json::from_str::<Value>(row["providers"].as_str().unwrap_or("null"))?});
        if full {
            for k in ["zdr", "tools", "account_zdr"] {
                out[k] = json!(row[k] == 1)
            }
            for k in ["models", "blocked", "routing"] {
                if k == "routing" && row[k].is_null() {
                    continue;
                }
                out[k] = serde_json::from_str(row[k].as_str().unwrap_or(if k == "blocked" {
                    "[]"
                } else {
                    "null"
                }))?;
            }
            out["key_providers"] = Value::Null;
        }
        return reply(200, out);
    }
    if !full && method == Method::Delete {
        db.prepare("DELETE FROM workspace_provider_rules WHERE agency=?")
            .bind_refs([&a])?
            .run()
            .await?;
        return reply(200, json!({"providers":null}));
    }
    if method != Method::Post {
        return error(
            405,
            if full {
                "Use GET or POST"
            } else {
                "Use GET, POST or DELETE"
            },
        );
    }
    let b = req.json::<Value>().await.unwrap_or_default();
    let valid_providers = unique(&b["providers"], provider);
    if full {
        if b.as_object().is_none_or(|o| o.len() != 4)
            || !b["zdr"].is_boolean()
            || !b["tools"].is_boolean()
            || !(valid_providers || b.get("providers") == Some(&Value::Null))
            || !(b.get("models") == Some(&Value::Null)
                || unique(&b["models"], |m| {
                    m == crate::embeddings::MODEL || routes.iter().any(|r| r.model == m)
                }))
        {
            return error(
                400,
                "Supply provider and model allowlists and both policy switches.",
            );
        }
    } else if !valid_providers || b.as_object().unwrap().len() != 1 {
        return error(
            400,
            "Supply a providers array of unique connected provider slugs",
        );
    }
    let providers = if b["providers"].is_null() {
        db.prepare("DELETE FROM workspace_provider_rules WHERE agency=?")
            .bind_refs([&a])?
    } else {
        db.prepare("INSERT INTO workspace_provider_rules(agency,providers) VALUES(?,?) ON CONFLICT(agency) DO UPDATE SET providers=excluded.providers")
            .bind_refs([&a,&D1Type::Text(&b["providers"].to_string())])?
    };
    if full {
        let models = b["models"].to_string();
        let rules=db.prepare("INSERT INTO workspace_model_rules(agency,models,zdr,tools) VALUES(?,?,?,?) ON CONFLICT(agency) DO UPDATE SET models=excluded.models,zdr=excluded.zdr,tools=excluded.tools")
            .bind_refs([&a,&if b["models"].is_null(){D1Type::Null}else{D1Type::Text(&models)},&D1Type::Integer((b["zdr"]==true) as i32),&D1Type::Integer((b["tools"]==true) as i32)])?;
        db.batch(vec![providers, rules]).await?;
    } else {
        providers.run().await?;
    }
    reply(200, b)
}
