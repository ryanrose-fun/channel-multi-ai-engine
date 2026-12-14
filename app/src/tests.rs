use super::*;
use tokio::net::TcpListener;
async fn start(mut preview: Preview) -> (String, tokio::task::JoinHandle<()>) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    preview.host = socket.local_addr().unwrap().to_string();
    let base = format!("http://{}", preview.host);
    let task = tokio::spawn(async move { axum::serve(socket, router(preview)).await.unwrap() });
    (base, task)
}
fn preview(path: &Path) -> Preview {
    let mut p = Preview::new(db::open(path).unwrap(), 0).unwrap();
    p.agency.clear();
    p.token.clear();
    p
}
async fn call(base: &str, path: &str, key: &str, body: V, status: u16) -> V {
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("{base}{path}");
    let req = if body.is_null() {
        http.get(url)
    } else {
        http.post(url).json(&body)
    };
    let res = req.bearer_auth(key).send().await.unwrap();
    assert_eq!(res.headers()["cache-control"], "no-store");
    let code = res.status().as_u16();
    let v = res.json().await.unwrap();
    assert_eq!(code, status, "{path} {v}");
    v
}
async fn keys(base: &str) -> (String, String) {
    let a = call(base, "/session", "", json!({}), 201).await["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let c = call(
        base,
        "/clients",
        &a,
        json!({"name":"Channel provider pilot"}),
        201,
    )
    .await["key"]
        .as_str()
        .unwrap()
        .to_owned();
    (a, c)
}
const CHAT: &str = "/v1/chat/completions";
fn ask(model: &str, text: &str) -> V {
    json!({"model":model,"messages":[{"role":"user","content":text}]})
}
#[tokio::test]
async fn demo_and_access() {
    let (base, _task) = start(preview(Path::new(":memory:"))).await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    for (h, v) in [("host", "example.test"), ("origin", "https://example.test")] {
        assert_eq!(
            http.post(format!("{base}/session"))
                .header(h, v)
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    call(&base, "/statement", "", V::Null, 401).await;
    let (a, c) = keys(&base).await;
    call(
        &base,
        "/clients",
        &a,
        json!({"name":"Channel provider pilot"}),
        409,
    )
    .await;
    call(&base, "/clients", &a, json!({"name":" "}), 400).await;
    call(
        &base,
        "/clients",
        &a,
        json!({"name":"a".repeat(16400)}),
        413,
    )
    .await;
    call(&base, "/demo/topup", &c, json!({"id":"demo"}), 403).await;
    call(&base, CHAT, &c, ask("gpt-5.4-mini", "hi"), 403).await;
    let demo = ask("channel/demo", "hello");
    call(&base, CHAT, &c, demo.clone(), 402).await;
    for _ in 0..2 {
        call(&base, "/demo/topup", &a, json!({"id":"demo"}), 200).await;
    }
    call(&base, CHAT, &c, demo, 200).await;
    let d = call(&base, "/statement", &a, V::Null, 200).await;
    assert_eq!(d["wallet"], json!({"available":19900000,"held":0}));
    assert_eq!(d["receipts"].as_array().unwrap().len(), 1);
    assert_eq!(d["clients"][0]["feePence"], 0);
    assert_eq!(d["clients"][0]["usage"], 100000);
}
#[tokio::test]
async fn pilot_restart_and_billing() {
    let path = env::temp_dir().join(format!("channel-{}.sqlite", Uuid::new_v4()));
    let first = preview(&path);
    let db = first.db.lock().await;
    db.execute("INSERT INTO wallets(agency) VALUES('fixture')", [])
        .unwrap();
    let a = db::issue(&db, "fixture", None).unwrap();
    drop(db);
    let (base, first_task) = start(first).await;
    let client = call(&base, "/clients", &a, json!({"name":"pilot"}), 201).await;
    let c = client["key"].as_str().unwrap();
    call(&base, "/demo/topup", &a, json!({"id":"pilot-funding"}), 200).await;
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    first_task.abort();
    let _ = first_task.await;
    let mut state = preview(&path);
    state.endpoint = format!(
        "http://{}/v1/chat/completions",
        socket.local_addr().unwrap()
    );
    state.http = reqwest::Client::builder().no_proxy().build().unwrap();
    state.agency = "fixture".into();
    state.token = "offline".into();
    state.fx = 0.8;
    state.date = "2026-01-01".into();
    let mock=Router::new().route(CHAT,axum::routing::post(|headers:axum::http::HeaderMap,Json(v):Json<V>|async move{
 assert_eq!(headers["authorization"],"Bearer offline");assert_eq!(v["store"],false);assert_eq!(v["max_completion_tokens"],256);
 match v["messages"][0]["content"].as_str().unwrap(){
 "reject"=>error(429,"rate limit"),"unknown"=>error(500,"unknown"),
 _=>reply(200,json!({"id":"p1","model":"gpt-5.4-mini","choices":[{"message":{"content":"A barometer."},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"prompt_tokens_details":{"cached_tokens":2},"completion_tokens":3}}))
 }
 }));
    let upstream = tokio::spawn(async move { axum::serve(socket, mock).await.unwrap() });
    let (base, task) = start(state).await;
    let request = |s: &str| ask("gpt-5.4-mini", s);
    let answer = call(
        &base,
        CHAT,
        c,
        request("What instrument measures atmospheric pressure? Answer in one short sentence."),
        200,
    )
    .await;
    assert_eq!(answer["choices"][0]["message"]["content"], "A barometer.");
    assert_eq!(answer["channel"]["micro_gbp"], 17);
    call(&base, CHAT, c, request("reject"), 502).await;
    let d = call(&base, "/statement", &a, V::Null, 200).await;
    assert_eq!(d["wallet"], json!({"available":19999983,"held":0}));
    assert_eq!(d["providerUsage"][0]["usd_nano"], 21150);
    call(&base, CHAT, c, request("unknown"), 502).await;
    assert_eq!(
        call(&base, "/statement", &a, V::Null, 200).await["wallet"]["held"],
        10000
    );
    upstream.abort();
    task.abort();
    let _ = task.await;
    fs::remove_file(path).unwrap();
}
