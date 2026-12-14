use super::{KeyOwner, hex, key_digest};
use serde_json::{Value, json};
use worker::*;

fn reply(status: u16, body: Value) -> Result<Response> {
    let mut r = Response::from_json(&body)?.with_status(status);
    r.headers_mut().set("Cache-Control", "no-store")?;
    Ok(r)
}

pub(super) async fn clients(req: &mut Request, db: &D1Database, agency: &str) -> Result<Response> {
    if req.method() == Method::Get {
        let rows = db
            .prepare("SELECT client FROM clients WHERE agency=? ORDER BY client")
            .bind_refs([&D1Type::Text(agency)])?
            .all()
            .await?
            .results::<Value>()?;
        return reply(
            200,
            json!({"clients":rows.iter().map(|r|&r["client"]).collect::<Vec<_>>() }),
        );
    }
    let body = req.json::<Value>().await.unwrap_or(Value::Null);
    let name = body["name"].as_str().unwrap_or_default().trim();
    if !(1..=80).contains(&name.encode_utf16().count()) {
        return reply(
            400,
            json!({"error":"Enter a client name of 1–80 characters"}),
        );
    }
    let mut bytes = [0; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|_| Error::RustError("Key generation failed".into()))?;
    let key = format!("ch_{}", hex(&bytes));
    let digest = key_digest(&key);
    let client = db
        .prepare("INSERT INTO clients(agency,client) VALUES(?,?)")
        .bind_refs([&D1Type::Text(agency), &D1Type::Text(name)])?;
    let credential = db
        .prepare("INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)")
        .bind_refs([
            &D1Type::Text(&digest),
            &D1Type::Text(agency),
            &D1Type::Text(name),
        ])?;
    match db.batch(vec![client, credential]).await {
        Ok(_) => reply(201, json!({"client":name,"key":key})),
        Err(e) if e.to_string().contains("UNIQUE constraint") => {
            reply(409, json!({"error":"Client name already exists"}))
        }
        Err(e) => Err(e),
    }
}

fn cell(v: &Value) -> String {
    if v.is_null() {
        return String::new();
    }
    let text = match v.as_str() {
        Some(s)
            if s.trim_start().starts_with(['=', '+', '@', '-'])
                || s.starts_with(['\t', '\r', '\n']) =>
        {
            format!("'{s}")
        }
        Some(s) => s.to_owned(),
        None => v.to_string(),
    };
    format!("\"{}\"", text.replace('"', "\"\""))
}

pub(super) async fn statement(
    req: &Request,
    db: &D1Database,
    owner: &KeyOwner,
) -> Result<Response> {
    if req.method() != Method::Get {
        return reply(405, json!({"error":"Use GET"}));
    }
    let url = req.url()?;
    let values = |key: &str| {
        url.query_pairs()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .collect::<Vec<_>>()
    };
    let clients = values("client");
    let Some(client) = owner
        .client
        .as_deref()
        .or_else(|| clients.first().map(String::as_str))
        .filter(|c| !c.is_empty())
    else {
        return reply(400, json!({"error":"Select a client"}));
    };
    let formats = values("format");
    let format = formats.first().map(String::as_str).unwrap_or("json");
    if formats.len() > 1 || !matches!(format, "json" | "csv") {
        return reply(400, json!({"error":"Choose json or csv"}));
    }
    let months = values("month");
    let month = months.first().cloned().unwrap_or_else(|| {
        chrono::DateTime::from_timestamp_millis(Date::now().as_millis() as i64)
            .unwrap()
            .format("%Y-%m")
            .to_string()
    });
    if months.len() > 1
        || month.len() != 7
        || !month.bytes().take(4).all(|b| b.is_ascii_digit())
        || month.as_bytes()[4] != b'-'
        || !matches!(
            &month[5..],
            "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"
        )
    {
        return reply(
            400,
            json!({"error":"Supply one UTC month in YYYY-MM format"}),
        );
    }
    let mut rows = Vec::new();
    for sql in [include_str!("settled.sql"), include_str!("interrupted.sql")] {
        rows.extend(
            db.prepare(sql)
                .bind_refs([
                    &D1Type::Text(&owner.agency),
                    &D1Type::Text(client),
                    &D1Type::Text(&month),
                ])?
                .all()
                .await?
                .results::<Value>()?,
        );
    }
    rows.sort_by(|a, b| b["recorded_at"].as_str().cmp(&a["recorded_at"].as_str()));
    if format == "csv" {
        let fields = "client,month,request,recorded_at,status,model,input_tokens,cached_tokens,output_tokens,micro_gbp,usd_nano,micro_eur,held_micro_gbp,routing_attempts,app_title,provider_id,fx_date,gbp_per_usd,eur_per_usd,serving_provider";
        let mut csv = format!("{fields}\r\n");
        for mut row in rows {
            row["client"] = json!(client);
            row["month"] = json!(month);
            csv.push_str(
                &fields
                    .split(',')
                    .map(|k| cell(&row[k]))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            csv.push_str("\r\n");
        }
        let mut r = Response::ok(csv)?;
        r.headers_mut()
            .set("Content-Type", "text/csv; charset=utf-8")?;
        r.headers_mut().set("Cache-Control", "no-store")?;
        r.headers_mut().set(
            "Content-Disposition",
            &format!("attachment; filename=\"channel-statement-{month}.csv\""),
        )?;
        return Ok(r);
    }
    for row in &mut rows {
        if let Some(s) = row["routing_attempts"].as_str() {
            row["routing_attempts"] = serde_json::from_str(s)
                .map_err(|_| Error::RustError("Invalid routing record".into()))?;
        }
    }
    let total = |k: &str| {
        rows.iter()
            .map(|r| r[k].as_i64().unwrap_or_default())
            .sum::<i64>()
    };
    let eur = (!rows
        .iter()
        .any(|r| r["status"] == "settled" && r["micro_eur"].is_null()))
    .then(|| total("micro_eur"));
    reply(
        200,
        json!({"client":client,"month":month,"total_usd_nano":total("usd_nano"),"total_micro_eur":eur,"total_micro_gbp":total("micro_gbp"),"total_held_micro_gbp":total("held_micro_gbp"),"requests":rows}),
    )
}
