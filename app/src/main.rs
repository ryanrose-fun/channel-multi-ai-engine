mod db;
mod pilot;
#[cfg(test)]
mod tests;
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{Html, IntoResponse, Response},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value as V, json};
use std::{env, fs, path::Path, sync::Arc, time::Duration};
use tokio::sync::Mutex;
use uuid::Uuid;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
struct Preview {
    db: Mutex<Connection>,
    host: String,
    http: reqwest::Client,
    endpoint: String,
    agency: String,
    token: String,
    fx: f64,
    date: String,
}
impl Preview {
    fn new(db: Connection, port: u16) -> reqwest::Result<Self> {
        let var = |name: &str| env::var(name).unwrap_or_default();
        Ok(Self {
            db: Mutex::new(db),
            host: format!("127.0.0.1:{port}"),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            endpoint: "https://api.openai.com/v1/chat/completions".into(),
            agency: var("CHANNEL_PROVIDER_AGENCY"),
            token: var("OPENAI_API_KEY"),
            fx: var("CHANNEL_GBP_PER_USD").parse().unwrap_or(0.),
            date: var("CHANNEL_FX_DATE"),
        })
    }
}
fn reply(code: u16, v: V) -> Response {
    (
        StatusCode::from_u16(code).unwrap(),
        [("cache-control", "no-store")],
        Json(v),
    )
        .into_response()
}
fn error(code: u16, msg: &str) -> Response {
    reply(code, json!({"error":msg}))
}
async fn serve(State(state): State<Arc<Preview>>, req: Request) -> Response {
    match handle(&state, req).await {
        Ok(r) => r,
        Err(e) if e.to_string().contains("insufficient credit") => {
            error(402, "Insufficient credits")
        }
        Err(e) => {
            eprintln!("Preview database error: {e}");
            error(500, "Operation failed")
        }
    }
}
async fn handle(state: &Preview, req: Request) -> rusqlite::Result<Response> {
    let (head, body) = req.into_parts();
    let path = head.uri.path();
    let header = |k: &str| {
        head.headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
    };
    if header("host") != state.host {
        return Ok(error(403, "Use the loopback URL"));
    }
    if head.headers.contains_key("origin") && header("origin") != format!("http://{}", state.host) {
        return Ok(error(403, "Invalid origin"));
    }
    if head.method == Method::GET {
        if path == "/" {
            return Ok(Html(include_str!("../index.html")).into_response());
        }
        if matches!(
            path,
            "/wasm/dashboard.js" | "/wasm/channel_dashboard.js" | "/wasm/channel_dashboard_bg.wasm"
        ) {
            let mime = if path.ends_with(".wasm") {
                "application/wasm"
            } else {
                "text/javascript"
            };
            return Ok(
                match fs::read(Path::new(ROOT).join("../dashboard").join(&path[1..])) {
                    Ok(bytes) => ([("content-type", mime)], bytes).into_response(),
                    Err(_) => error(503, "Build the dashboard WebAssembly bundle first"),
                },
            );
        }
    }
    if head.method == Method::POST && path == "/session" {
        let mut db = state.db.lock().await;
        let tx = db.transaction()?;
        let agency = Uuid::new_v4().to_string();
        tx.execute("INSERT INTO wallets(agency) VALUES(?)", [&agency])?;
        let key = db::issue(&tx, &agency, None)?;
        tx.commit()?;
        return Ok(reply(201, json!({"key":key})));
    }
    let auth = header("authorization");
    let digest = db::digest(auth.strip_prefix("Bearer ").unwrap_or(auth));
    let owner=state.db.lock().await.query_row("SELECT agency,client FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())",[&digest],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?))).optional()?;
    let Some((agency, client)) = owner else {
        return Ok(error(401, "A valid Channel key is required"));
    };
    if head.method == Method::GET && path == "/statement" && client.is_none() {
        let db = state.db.lock().await;
        return Ok(reply(200, db::statement(&db, &agency)?));
    }
    if head.method != Method::POST {
        return Ok(error(404, "Unknown endpoint"));
    }
    let Ok(bytes) = to_bytes(body, 65536).await else {
        return Ok(error(413, "Request too large"));
    };
    let Ok(raw) = std::str::from_utf8(&bytes) else {
        return Ok(error(400, "Invalid JSON"));
    };
    if raw.encode_utf16().count() > 16384 {
        return Ok(error(413, "Request too large"));
    }
    let Ok(v) = serde_json::from_str::<V>(if raw.is_empty() { "{}" } else { raw }) else {
        return Ok(error(400, "Invalid JSON"));
    };
    match (path, client) {
        ("/clients", None) => {
            let name = v["name"].as_str().unwrap_or_default().trim();
            if name.is_empty() || name.encode_utf16().count() > 80 {
                return Ok(error(400, "Enter a client name (1–80 characters)"));
            }
            let mut db = state.db.lock().await;
            let tx = db.transaction()?;
            if tx
                .prepare("SELECT 1 FROM clients WHERE agency=? AND client=?")?
                .exists([&agency, name])?
            {
                return Ok(error(409, "Client already exists"));
            }
            tx.execute("INSERT INTO clients VALUES(?,?)", [&agency, name])?;
            let key = db::issue(&tx, &agency, Some(name))?;
            tx.commit()?;
            Ok(reply(201, json!({"key":key,"client":name})))
        }
        ("/demo/topup", None) => {
            let id = v["id"].as_str().unwrap_or_default();
            if !(1..=80).contains(&id.len())
                || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Ok(error(400, "Provide a payment reference"));
            }
            let db = state.db.lock().await;
            let payment = format!("{agency}-{id}");
            if !db
                .prepare("SELECT 1 FROM topups WHERE payment=?")?
                .exists([&payment])?
            {
                db.execute("INSERT INTO topups(payment,agency,credit_pence,paid_pence) VALUES(?,?,2000,2090)",[payment,agency])?;
            }
            Ok(reply(
                200,
                json!({"creditsPence":2000,"feePence":90,"paidPence":2090}),
            ))
        }
        ("/v1/chat/completions", Some(client)) => {
            let messages = v["messages"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let question = |m: &V| {
                m["role"] == "user" && m["content"].as_str().is_some_and(|t| !t.trim().is_empty())
            };
            let live = v["model"] == "gpt-5.4-mini";
            if live {
                if state.token.is_empty() || agency != state.agency {
                    return Ok(error(
                        403,
                        "Live provider access is disabled for this agency",
                    ));
                }
                if messages.len() != 1
                    || !question(&messages[0])
                    || messages[0]["content"].as_str().unwrap().len() > 4096
                {
                    return Ok(error(400, "Send one text question up to 4096 bytes"));
                }
                if !(state.fx > 0. && state.fx < 2.)
                    || state.date.len() != 10
                    || !state.date.bytes().enumerate().all(|(i, b)| {
                        if i == 4 || i == 7 {
                            b == b'-'
                        } else {
                            b.is_ascii_digit()
                        }
                    })
                {
                    return Ok(error(503, "GBP conversion unavailable"));
                }
            } else if v["model"] != "channel/demo" || !messages.iter().any(question) {
                return Ok(error(400, "Use channel/demo and supply a user message"));
            }
            let id = Uuid::new_v4().to_string();
            let amount = if live { 10000 } else { 100000 };
            state.db.lock().await.execute("INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,?,?,?,?)",params![id,agency,client,amount,digest])?;
            if live {
                return provider(state, &id, &messages[0]["content"]).await;
            }
            state.db.lock().await.execute(
                "INSERT INTO settlements(request,actual) VALUES(?,100000)",
                [&id],
            )?;
            Ok(reply(
                200,
                json!({"id":id,"object":"chat.completion","model":"channel/demo","choices":[{"index":0,"message":{"role":"assistant","content":"Channel received your test message. This simulated request used £0.10 of your client budget."},"finish_reason":"stop"}]}),
            ))
        }
        _ => Ok(error(403, "Unavailable for this key")),
    }
}
async fn provider(state: &Preview, id: &str, question: &V) -> rusqlite::Result<Response> {
    let failure = |msg: &str| reply(502, json!({"error":msg,"request":id}));
    let Ok(res)=state.http.post(&state.endpoint).bearer_auth(&state.token).json(&json!({"model":"gpt-5.4-mini","messages":[{"role":"user","content":question}],"store":false,"service_tier":"default","max_completion_tokens":256})).send().await else{return Ok(failure("OpenAI request failed"))};
    if !res.status().is_success() {
        let code = res.status().as_u16();
        if matches!(code, 400 | 401 | 402 | 403 | 404 | 429) {
            state
                .db
                .lock()
                .await
                .execute("INSERT INTO settlements(request,actual) VALUES(?,0)", [id])?;
        }
        return Ok(failure(&format!("OpenAI returned HTTP {code}")));
    }
    let Ok(data) = res.json::<V>().await else {
        return Ok(failure("Invalid provider response"));
    };
    let Ok(c) = channel_gateway::provider::completion("openai", data) else {
        return Ok(failure("Incomplete OpenAI usage"));
    };
    let actual = (c.nano as f64 * state.fx / 1000.).round() as i64;
    let mut data = c.data;
    let mut db = state.db.lock().await;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO openai_usage VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            id,
            data["id"].as_str(),
            data["model"].as_str(),
            c.input as i64,
            c.cached as i64,
            c.output as i64,
            c.nano as i64,
            state.fx,
            state.date
        ],
    )?;
    tx.execute(
        "INSERT INTO settlements(request,actual) VALUES(?,?)",
        params![id, actual],
    )?;
    tx.commit()?;
    data["channel"] = json!({"request":id,"micro_gbp":actual});
    Ok(reply(200, data))
}
fn router(state: Preview) -> Router {
    Router::new().fallback(serve).with_state(Arc::new(state))
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(ROOT).join("../.channel-local");
    fs::create_dir_all(&path)?;
    if env::args().nth(1).as_deref() == Some("--openai-pilot") {
        return pilot::run(&path.join("preview.sqlite")).await;
    }
    let db = if env::args().nth(1).as_deref() == Some("--temporary") {
        db::open(Path::new(":memory:"))?
    } else {
        db::open(&path.join("preview.sqlite"))?
    };
    let port = env::var("CHANNEL_PORT")
        .unwrap_or("8789".into())
        .parse::<u16>()?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let state = Preview::new(db, listener.local_addr()?.port())?;
    println!("Channel preview: http://{}", state.host);
    axum::serve(listener, router(state)).await?;
    Ok(())
}
