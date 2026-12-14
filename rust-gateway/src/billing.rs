use crate::{
    checkout_fee_pence, checkout_preflight,
    exports::{new_id, reply},
    validate_credit_pence,
};
use serde_json::{Value, json};
use worker::*;

pub struct Merchant {
    secret: String,
    sandbox: bool,
}
fn invalid() -> Error {
    Error::RustError("Invalid payment service response".into())
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid)
}
fn identifier<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    field(v, key).and_then(|s| {
        if s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            Ok(s)
        } else {
            Err(invalid())
        }
    })
}
impl Merchant {
    pub fn configured(env: &Env) -> std::result::Result<Self, crate::ApiResponse> {
        let secret = env
            .secret("REVOLUT_SECRET")
            .ok()
            .map(|v| v.to_string())
            .unwrap_or_default();
        let mode = env.var("REVOLUT_MODE").ok().map(|v| v.to_string());
        let mixed = crate::provider::ROUTES.iter().any(|r| {
            env.secret(r.secret)
                .is_ok_and(|v| !v.to_string().is_empty())
        });
        if let Some(e) = checkout_preflight(!secret.is_empty(), mode.as_deref(), mixed) {
            return Err(e);
        }
        Ok(Self {
            secret,
            sandbox: mode.as_deref() == Some("sandbox"),
        })
    }
    async fn call(&self, path: &str, body: Option<Value>) -> Result<Value> {
        let host = if self.sandbox {
            "sandbox-merchant.revolut.com"
        } else {
            "merchant.revolut.com"
        };
        let headers = Headers::new();
        headers.set("Authorization", &format!("Bearer {}", self.secret))?;
        headers.set("Content-Type", "application/json")?;
        headers.set("Revolut-Api-Version", "2026-10-06")?;
        let mut opts = RequestInit::new();
        opts.with_headers(headers)
            .with_redirect(RequestRedirect::Manual);
        if let Some(b) = body {
            opts.with_method(Method::Post)
                .with_body(Some(b.to_string().into()));
        }
        let req = Request::new_with_init(&format!("https://{host}/api/{path}"), &opts)?;
        let mut res = crate::live::fetch(req).await?;
        match res.status_code() {
            204 => Ok(Value::Null),
            200..=299 => res.json().await,
            _ => Err(invalid()),
        }
    }
    async fn reconcile(&self, db: &D1Database, order: &Value) -> Result<String> {
        let provider = identifier(order, "provider_id")?;
        let remote = self.call(&format!("orders/{provider}"), None).await?;
        let p = order["credit_pence"]
            .as_i64()
            .filter(|v| (2000..=100000).contains(v))
            .ok_or_else(invalid)?;
        let amount = p + checkout_fee_pence(p);
        let id = field(order, "id")?;
        if remote["id"] != provider
            || remote["currency"] != "GBP"
            || remote["amount"] != amount
            || remote["merchant_order_data"]["reference"] != id
        {
            return Err(invalid());
        }
        let state = field(&remote, "state")?;
        let mut writes = Vec::new();
        if state == "completed" {
            writes.push(db.prepare("INSERT INTO topups(payment,agency,credit_pence,paid_pence) VALUES(?,?,?,?) ON CONFLICT(payment) DO NOTHING").bind_refs([&D1Type::Text(&format!("revolut:{provider}")),&D1Type::Text(field(order,"agency")?),&D1Type::Real(p as f64),&D1Type::Real(amount as f64)])?);
        }
        let resolved = matches!(state, "completed" | "failed" | "cancelled");
        writes.push(db.prepare("UPDATE checkout_orders SET checked_at=unixepoch(),resolved=max(resolved,?) WHERE id=?").bind_refs([&D1Type::Real(if resolved{1.}else{0.}),&D1Type::Text(id)])?);
        if resolved {
            writes.push(db.prepare("UPDATE auto_topups SET pending=NULL,status=?,enabled=CASE WHEN ?='completed' THEN enabled ELSE 0 END WHERE agency=? AND pending=?").bind_refs([&D1Type::Text(state),&D1Type::Text(state),&D1Type::Text(field(order,"agency")?),&D1Type::Text(id)])?);
        }
        db.batch(writes).await?;
        Ok(state.to_owned())
    }
    async fn checkout(&self, req: &mut Request, db: &D1Database, agency: &str) -> Result<Response> {
        let url = req.url()?;
        let a = D1Type::Text(agency);
        if req.method() == Method::Get {
            let id = url
                .query_pairs()
                .find(|(k, _)| k == "order")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            let Some(order)=db.prepare("SELECT * FROM checkout_orders WHERE id=? AND agency=? AND provider_id IS NOT NULL").bind_refs([&D1Type::Text(&id),&a])?.first::<Value>(None).await? else{return reply(404,json!({"error":"Unknown order"}))};
            return reply(200, json!({"state":self.reconcile(db,&order).await?}));
        }
        if req.method() != Method::Post {
            return reply(405, json!({"error":"Use POST"}));
        }
        let p = match validate_credit_pence(&req.json::<Value>().await.unwrap_or_default()) {
            Ok(v) => v,
            Err(e) => return reply(e.status, e.body),
        };
        let id = new_id("")?;
        let i = D1Type::Text(&id);
        db.prepare("INSERT INTO checkout_orders(id,agency,credit_pence) VALUES(?,?,?)")
            .bind_refs([&i, &a, &D1Type::Real(p as f64)])?
            .run()
            .await?;
        let order=self.call("orders",Some(json!({"currency":"GBP","amount":p+checkout_fee_pence(p),"description":"Channel prepaid credits","merchant_order_data":{"reference":id},"redirect_url":format!("{}/?order={id}",url.origin().ascii_serialization())}))).await?;
        db.prepare("UPDATE checkout_orders SET provider_id=? WHERE id=? AND agency=?")
            .bind_refs([&D1Type::Text(identifier(&order, "id")?), &i, &a])?
            .run()
            .await?;
        let link = field(&order, "checkout_url")?;
        if !Url::parse(link).is_ok_and(|u| {
            u.scheme() == "https"
                && u.username().is_empty()
                && u.password().is_none()
                && u.host_str()
                    .is_some_and(|h| h == "revolut.com" || h.ends_with(".revolut.com"))
        }) {
            return Err(invalid());
        }
        reply(200, json!({"url":link,"id":id}))
    }
}

pub async fn handle(
    req: &mut Request,
    env: &Env,
    db: &D1Database,
    agency: &str,
    path: &str,
) -> Result<Response> {
    let merchant = Merchant::configured(env);
    let result = if path == "/v1/auto-topup" {
        manage(req, db, agency, merchant.ok()).await
    } else {
        match merchant {
            Ok(m) => m.checkout(req, db, agency).await,
            Err(e) => reply(e.status, e.body),
        }
    };
    result.or_else(|_| {
        reply(
            502,
            json!({"error":"Payment service unavailable. Check payment status before retrying."}),
        )
    })
}

async fn manage(
    req: &mut Request,
    db: &D1Database,
    agency: &str,
    merchant: Option<Merchant>,
) -> Result<Response> {
    let a = D1Type::Text(agency);
    let row = db
        .prepare("SELECT * FROM auto_topups WHERE agency=?")
        .bind_refs([&a])?
        .first::<Value>(None)
        .await?
        .unwrap_or_default();
    if req.method() == Method::Get {
        return reply(
            200,
            json!({"available":merchant.is_some(),"card":row["last_four"],"enabled":row["enabled"]==1,"threshold":row["threshold_pence"].as_i64().unwrap_or(500),"amount":row["credit_pence"].as_i64().unwrap_or(2000),"status":row["status"].as_str().unwrap_or("")}),
        );
    }
    if req.method() != Method::Post {
        return reply(405, json!({"error":"Use GET or POST"}));
    }
    let body = req.json::<Value>().await.unwrap_or_default();
    if body["action"] == "disable" {
        db.prepare("UPDATE auto_topups SET enabled=0 WHERE agency=?")
            .bind_refs([&a])?
            .run()
            .await?;
        return reply(200, json!({"ok":true}));
    }
    let Some(m) = merchant else {
        return reply(
            503,
            json!({"error":"Card payments are awaiting merchant activation."}),
        );
    };
    match body["action"].as_str() {
        Some("setup") => {
            if row["customer"].is_null() {
                let Some(email)=db.prepare("SELECT email FROM members WHERE agency=coalesce((SELECT account FROM account_workspaces WHERE agency=?1),?1)").bind_refs([&a])?.first::<String>(Some("email")).await? else{return reply(403,json!({"error":"Account sign-in required"}))};
                let customer = m.call("customers", Some(json!({"email":email}))).await?;
                db.prepare("INSERT INTO auto_topups(agency,customer) VALUES(?,?) ON CONFLICT(agency) DO UPDATE SET customer=excluded.customer WHERE customer IS NULL").bind_refs([&a,&D1Type::Text(identifier(&customer,"id")?)])?.run().await?;
            }
            let customer = db
                .prepare("SELECT customer FROM auto_topups WHERE agency=?")
                .bind_refs([&a])?
                .first::<String>(Some("customer"))
                .await?
                .ok_or_else(invalid)?;
            let setup=m.call("orders",Some(json!({"amount":0,"currency":"GBP","customer":{"id":customer},"description":"Authorise a card for Channel auto top-ups"}))).await?;
            db.prepare("UPDATE auto_topups SET setup_order=? WHERE agency=?")
                .bind_refs([&D1Type::Text(identifier(&setup, "id")?), &a])?
                .run()
                .await?;
            reply(
                200,
                json!({"token":field(&setup,"token")?,"mode":if m.sandbox{"sandbox"}else{"prod"}}),
            )
        }
        Some("confirm") if !row["setup_order"].is_null() => {
            let setup = identifier(&row, "setup_order")?;
            let customer = identifier(&row, "customer")?;
            let order = m.call(&format!("orders/{setup}"), None).await?;
            if order["id"] != setup
                || order["state"] != "completed"
                || order["customer"]["id"] != customer
            {
                return reply(
                    409,
                    json!({"error":"Card authorisation is pending. Refresh after verification."}),
                );
            }
            let methods = m
                .call(&format!("customers/{customer}/payment-methods"), None)
                .await?;
            let Some(card) = methods.as_array().ok_or_else(invalid)?.iter().find(|c| {
                c["type"] == "card"
                    && c["saved_for"] == "merchant"
                    && order["payments"]
                        .as_array()
                        .is_some_and(|ps| ps.iter().any(|p| p["payment_method"]["id"] == c["id"]))
            }) else {
                return reply(
                    409,
                    json!({"error":"No merchant-authorised card on this order"}),
                );
            };
            let last = card["card"]["card_last_four"]
                .as_str()
                .or_else(|| card["last_four"].as_str())
                .filter(|v| v.len() == 4 && v.bytes().all(|b| b.is_ascii_digit()))
                .unwrap_or("saved");
            if db.prepare("UPDATE auto_topups SET method=?,last_four=?,setup_order=NULL,enabled=0 WHERE agency=? AND setup_order=? RETURNING agency").bind_refs([&D1Type::Text(identifier(card,"id")?),&D1Type::Text(last),&a,&D1Type::Text(setup)])?.first::<Value>(None).await?.is_none(){return reply(409,json!({"error":"Card setup changed"}))}
            reply(200, json!({"ok":true}))
        }
        Some("enable") if !row["method"].is_null() => {
            let threshold = body["threshold"].as_i64().unwrap_or_default();
            let amount = body["amount"].as_i64().unwrap_or_default();
            if !(1..=100000).contains(&threshold) || !(2000..=100000).contains(&amount) {
                return reply(
                    400,
                    json!({"error":"Choose a threshold up to £1,000 and a top-up of £20–£1,000"}),
                );
            }
            if db.prepare("UPDATE auto_topups SET threshold_pence=?,credit_pence=?,enabled=1,status='' WHERE agency=? AND pending IS NULL AND method=? RETURNING agency").bind_refs([&D1Type::Real(threshold as f64),&D1Type::Real(amount as f64),&a,&D1Type::Text(identifier(&row,"method")?)])?.first::<Value>(None).await?.is_none(){return reply(409,json!({"error":"Payment pending or card changed"}))}
            reply(200, json!({"ok":true}))
        }
        _ => reply(
            400,
            json!({"error":"Save a card before enabling automatic payments"}),
        ),
    }
}

impl Merchant {
    async fn charge(&self, db: &D1Database, row: &Value) -> Result<()> {
        let agency = field(row, "agency")?;
        let method = identifier(row, "method")?;
        let customer = identifier(row, "customer")?;
        let amount = row["credit_pence"]
            .as_i64()
            .filter(|n| (2000..=100000).contains(n))
            .ok_or_else(invalid)?;
        let threshold = row["threshold_pence"]
            .as_i64()
            .filter(|n| (1..=100000).contains(n))
            .ok_or_else(invalid)?;
        let id = new_id("")?;
        let i = D1Type::Text(&id);
        let a = D1Type::Text(agency);
        let p = D1Type::Real(amount as f64);
        // Claim before calling the merchant. Never blindly retry a payment after a timeout.
        let lock=db.prepare("UPDATE auto_topups SET pending=?,status='Processing' WHERE agency=? AND enabled=1 AND pending IS NULL AND method=? AND customer=? AND credit_pence=? AND threshold_pence=? AND EXISTS(SELECT 1 FROM wallets WHERE agency=? AND available+held<?) RETURNING agency").bind_refs([&i,&a,&D1Type::Text(method),&D1Type::Text(customer),&p,&D1Type::Real(threshold as f64),&a,&D1Type::Real((threshold*10000)as f64)])?.first::<Value>(None).await?;
        if lock.is_none() {
            return Ok(());
        }
        let order=self.call("orders",Some(json!({"currency":"GBP","amount":amount+checkout_fee_pence(amount),"customer":{"id":customer},"description":"Channel automatic credit top-up","merchant_order_data":{"reference":id}}))).await?;
        let provider = identifier(&order, "id")?;
        db.prepare(
            "INSERT INTO checkout_orders(id,agency,credit_pence,provider_id) VALUES(?,?,?,?)",
        )
        .bind_refs([&i, &a, &p, &D1Type::Text(provider)])?
        .run()
        .await?;
        self.call(
            &format!("orders/{provider}/payments"),
            Some(
                json!({"saved_payment_method":{"type":"card","id":method,"initiator":"merchant"}}),
            ),
        )
        .await?;
        Ok(())
    }
}

pub async fn sweep(env: &Env) -> Result<()> {
    let db = env.d1("DB")?;
    db.prepare("INSERT INTO settlements(request,actual) SELECT d.request,0 FROM routing_decisions d JOIN reservations r USING(request) LEFT JOIN settlements s USING(request) WHERE s.request IS NULL AND json_extract(d.attempts,'$[#-1].outcome')='uncertain' AND r.recorded_at<=datetime('now','-10 minutes') ORDER BY r.recorded_at LIMIT 500 ON CONFLICT(request) DO NOTHING").run().await?;
    let Ok(m) = Merchant::configured(env) else {
        return Ok(());
    };
    let due=db.prepare("SELECT t.* FROM auto_topups t JOIN wallets w USING(agency) WHERE pending IS NULL AND enabled=1 AND available+held<threshold_pence*10000 ORDER BY agency LIMIT 40").all().await?.results::<Value>()?;
    let orders=db.prepare("SELECT * FROM checkout_orders WHERE provider_id IS NOT NULL AND resolved=0 ORDER BY checked_at,id LIMIT 20").all().await?.results::<Value>()?;
    for order in orders {
        if m.reconcile(&db, &order).await.is_err() {
            db.prepare("UPDATE checkout_orders SET checked_at=unixepoch() WHERE id=?")
                .bind_refs([&D1Type::Text(field(&order, "id")?)])?
                .run()
                .await?;
        }
    }
    for row in due {
        if m.charge(&db, &row).await.is_err() {
            db.prepare("UPDATE auto_topups SET enabled=0,status='Payment requires review' WHERE agency=? AND pending IS NOT NULL").bind_refs([&D1Type::Text(field(&row,"agency")?)])?.run().await?;
        }
    }
    Ok(())
}
