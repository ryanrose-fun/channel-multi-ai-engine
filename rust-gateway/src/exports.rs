use super::{KeyOwner, hex, key_digest};
use serde_json::{Value, json};
use worker::*;

pub(super) fn reply(status: u16, body: Value) -> Result<Response> {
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

pub(super) async fn activity(req: &Request, db: &D1Database, agency: &str) -> Result<Response> {
    if req.method() != Method::Get {
        return reply(405, json!({"error":"Use GET"}));
    }
    let url = req.url()?;
    let params = url.query_pairs().collect::<Vec<_>>();
    let get = |key: &str| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_ref())
    };
    let month = get("month");
    if let Some(m) = month {
        if get("days").is_some()
            || params.iter().filter(|(k, _)| k == "month").count() != 1
            || m.len() != 7
            || !m.bytes().take(4).all(|b| b.is_ascii_digit())
            || m.as_bytes()[4] != b'-'
            || !matches!(
                &m[5..],
                "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"
            )
        {
            return reply(
                400,
                json!({"error":"Supply one UTC month in YYYY-MM format without days"}),
            );
        }
    }
    let days = get("days").unwrap_or("30");
    if !matches!(days, "1" | "7" | "30" | "90" | "365") {
        return reply(400, json!({"error":"Unsupported date range"}));
    }
    let format = get("format").unwrap_or("json");
    if !matches!(format, "json" | "csv") || params.iter().filter(|(k, _)| k == "format").count() > 1
    {
        return reply(400, json!({"error":"Choose json or csv"}));
    }
    let group = get("group_by").unwrap_or("model");
    let (expr, column, join) = match group {
        "model" => ("u.model", "model", ""),
        "client" => ("", "", ""),
        "app" => (
            "app.title",
            "app_title",
            "LEFT JOIN request_apps app USING(request)",
        ),
        "provider" => (
            "CASE WHEN json_extract(d.attempts,'$[#-1].outcome')='served' THEN json_extract(d.attempts,'$[#-1].provider') END",
            "serving_provider",
            "LEFT JOIN routing_decisions d USING(request)",
        ),
        _ => {
            return reply(
                400,
                json!({"error":"Choose model, app, provider or client for group_by"}),
            );
        }
    };
    let projection = if expr.is_empty() {
        String::new()
    } else {
        format!(",{expr} AS {column}")
    };
    let dimension = if expr.is_empty() {
        String::new()
    } else {
        format!(",{expr}")
    };
    let period = if month.is_some() {
        "substr(s.recorded_at,1,7)=?"
    } else {
        "s.recorded_at>=datetime('now',?)"
    };
    let window = month
        .map(str::to_owned)
        .unwrap_or_else(|| format!("-{days} days"));
    let client = get("client").map(D1Type::Text).unwrap_or(D1Type::Null);
    let scope = "r.agency=? AND (? IS NULL OR r.client=?)";
    let sql=format!("SELECT substr(s.recorded_at,1,10) day,r.client{projection},count(*) requests,
 sum(s.actual) spend,sum(u.usd_nano) usd_nano, CASE WHEN count(e.micro_eur)=count(*) THEN sum(e.micro_eur) END micro_eur,
 sum(u.input_tokens) input,sum(u.output_tokens) output,sum(u.cached_tokens) cached
 FROM reservations r JOIN settlements s USING(request) JOIN openai_usage u USING(request)
 LEFT JOIN request_eur_fx e USING(request) {join} WHERE {scope} AND {period}
 GROUP BY day,r.client{dimension} ORDER BY day DESC,r.client{dimension}");
    let usage = db.prepare(&sql).bind_refs([
        &D1Type::Text(agency),
        &client,
        &client,
        &D1Type::Text(&window),
    ])?;
    let wallet = db
        .prepare("SELECT available,held FROM wallets WHERE agency=?")
        .bind_refs([&D1Type::Text(agency)])?;
    let history=db.prepare(format!("SELECT EXISTS(SELECT 1 FROM reservations r JOIN openai_usage u USING(request) WHERE {scope}) started")).bind_refs([&D1Type::Text(agency),&client,&client])?;
    let result = db.batch(vec![usage, wallet, history]).await?;
    let rows = result[0].results::<Value>()?;
    if format == "csv" {
        let mut fields = vec!["day", "client"];
        if !column.is_empty() {
            fields.push(column)
        }
        fields.extend([
            "requests",
            "input",
            "output",
            "cached",
            "spend",
            "usd_nano",
            "micro_eur",
        ]);
        let mut csv = fields.join(",") + "\r\n";
        for row in rows {
            csv.push_str(
                &fields
                    .iter()
                    .map(|k| cell(&row[*k]))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            csv.push_str("\r\n");
        }
        let label = month
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{days}-days"));
        let mut r = Response::ok(csv)?;
        r.headers_mut()
            .set("Content-Type", "text/csv; charset=utf-8")?;
        r.headers_mut().set("Cache-Control", "no-store")?;
        r.headers_mut().set(
            "Content-Disposition",
            &format!("attachment; filename=\"channel-activity-{label}.csv\""),
        )?;
        return Ok(r);
    }
    let mut body = json!({"group_by":group,"usage":rows,"wallet":result[1].results::<Value>()?.first(),"started":result[2].results::<Value>()?.first().is_some_and(|v|v["started"]==1)});
    if let Some(m) = month {
        body["month"] = json!(m)
    } else {
        body["days"] = json!(days.parse::<u16>().unwrap())
    }
    reply(200, body)
}

pub(super) async fn credits(db: &D1Database, agency: &str) -> Result<Response> {
    let wallet=db.prepare("SELECT 'GBP' AS currency, available AS available_micro_gbp, held AS held_micro_gbp,
 COALESCE((SELECT amount_micro_gbp FROM trial_grants WHERE agency=w.agency),0) AS trial_granted_micro_gbp,
 (SELECT COALESCE(SUM(s.actual),0) FROM reservations r JOIN settlements s USING(request)
 WHERE r.agency=w.agency) AS settled_usage_micro_gbp FROM wallets w WHERE agency=?")
 .bind_refs([&D1Type::Text(agency)])?.first::<Value>(None).await?;
    reply(200, wallet.unwrap_or(json!({"currency":"GBP"})))
}

pub(super) async fn support(req: &mut Request, db: &D1Database, agency: &str) -> Result<Response> {
    if req.method() == Method::Get {
        if let Some((_, id)) = req.url()?.query_pairs().find(|(key, _)| key == "id") {
            let ticket = db
                .prepare(
                    "SELECT id,message,created_at FROM support_tickets WHERE agency=? AND id=?",
                )
                .bind_refs([&D1Type::Text(agency), &D1Type::Text(&id)])?
                .first::<Value>(None)
                .await?;
            return match ticket {
                Some(t) => reply(200, json!({"ticket":t})),
                None => reply(404, json!({"error":"Unknown ticket"})),
            };
        }
        let tickets=db.prepare("SELECT id,created_at FROM support_tickets WHERE agency=? ORDER BY created_at DESC,id DESC LIMIT 100")
 .bind_refs([&D1Type::Text(agency)])?.all().await?.results::<Value>()?;
        return reply(200, json!({"tickets":tickets}));
    }
    let body = req.json::<Value>().await.unwrap_or(Value::Null);
    let message = body["message"].as_str().unwrap_or_default().trim();
    if !(1..=2000).contains(&message.encode_utf16().count()) {
        return reply(400, json!({"error":"Enter up to 2,000 characters."}));
    }
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|_| Error::RustError("Ticket ID generation failed".into()))?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let h = hex(&bytes);
    let id = format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    );
    db.prepare("INSERT INTO support_tickets(id,agency,message) VALUES(?,?,?)")
        .bind_refs([
            &D1Type::Text(&id),
            &D1Type::Text(agency),
            &D1Type::Text(message),
        ])?
        .run()
        .await?;
    reply(201, json!({"id":id}))
}

pub(super) async fn rankings(req: &Request, db: &D1Database) -> Result<Response> {
    if req.method() != Method::Get {
        return reply(405, json!({"error":"Use GET"}));
    }
    let url = req.url()?;
    let mut windows = url.query_pairs().filter(|(k, _)| k == "window");
    if windows.next().is_some_and(|(_, v)| v != "7d") || windows.next().is_some() {
        return reply(
            400,
            json!({"error":"Only the 7d public weekly snapshot is available"}),
        );
    }
    let mut rows=db.prepare("SELECT id AS model,weekly_usage,usage_unit,latency_ms,throughput_tps,observed_at FROM openrouter_model_metrics WHERE weekly_usage IS NOT NULL AND weekly_usage>=0 ORDER BY weekly_usage DESC,id LIMIT 100").all().await?.results::<Value>()?;
    for (i, row) in rows.iter_mut().enumerate() {
        row["rank"] = json!(i + 1)
    }
    let latest = rows
        .iter()
        .filter_map(|r| r["observed_at"].as_str())
        .max()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            chrono::DateTime::from_timestamp_millis(Date::now().as_millis() as i64)
                .unwrap()
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        });
    reply(
        200,
        json!({"data":rows,"as_of":latest,"window":"7d","source":"OpenRouter public catalogue metrics","privacy":"Channel tenant usage is not included"}),
    )
}

pub(super) fn new_id(prefix: &str) -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|_| Error::RustError("Randomness unavailable".into()))?;
    b[6] = (b[6] & 15) | 64;
    b[8] = (b[8] & 63) | 128;
    let h = hex(&b);
    Ok(format!(
        "{prefix}{}{}-{}-{}-{}-{}",
        if prefix.is_empty() { "" } else { "_" },
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}
