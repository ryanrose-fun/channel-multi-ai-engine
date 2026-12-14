//! Build with npm run fixtures:build and worker-build before cargo test --test workflows -- --ignored.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

struct Worker {
    child: Child,
    output: BufReader<ChildStdout>,
}
impl Worker {
    fn start() -> Self {
        Self::configured(&[])
    }
    fn configured(options: &[&str]) -> Self {
        let mut child = Command::new("node")
            .current_dir(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap(),
            )
            .arg("channel-fixtures/dist/channel_fixtures.js")
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, output }
    }
    fn send(&mut self, msg: Value) -> Value {
        writeln!(self.child.stdin.as_mut().unwrap(), "{msg}").unwrap();
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line).unwrap() > 0,
            "Worker exited during fixture operation"
        );
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("Unexpected Worker output {line}"))
    }
    fn sql(&mut self, sql: &str, args: Value) -> Value {
        self.send(json!({"sql":sql,"args":args}))
    }
    fn call(&mut self, key: &str, method: &str, path: &str, body: Value, status: u16) -> Value {
        let mut req = json!({"path":format!("/v1/{path}"),"method":method,"headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"}});
        if !body.is_null() {
            req["body"] = body;
        }
        let res = self.send(req);
        assert_eq!(res["status"], status, "{method} {path} {res}");
        serde_json::from_str(res["text"].as_str().unwrap()).unwrap_or_else(|_| res["text"].clone())
    }
    fn get(&mut self, key: &str, path: &str, status: u16) -> Value {
        self.call(key, "GET", path, Value::Null, status)
    }
    fn wallet(&mut self) -> Value {
        self.sql(
            "SELECT available,held FROM wallets WHERE agency='a'",
            json!([]),
        )
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let status = self.child.wait().unwrap();
        if !std::thread::panicking() {
            assert!(status.success())
        }
    }
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn keys_statements_and_usage() {
    let mut w = Worker::start();
    let owner = &format!("ch_{}", "2".repeat(64));
    let client = &format!("ch_{}", "1".repeat(64));
    let hash = |key: &str| format!("{:x}", Sha256::digest(key.as_bytes()));
    let id = hash(client);
    w.sql(
        "INSERT INTO wallets(agency,available) VALUES('a',1000000),('b',0)",
        json!([]),
    );
    w.sql(
        "INSERT INTO clients VALUES('a','demo'),('b','demo')",
        json!([]),
    );
    w.sql("INSERT INTO channel_keys(digest,agency,client) VALUES(?,'a',NULL),(?,'a','demo'),(?,'a','demo'),(?,'a','demo'),(?,'b','demo')",json!([hash(owner),id,"3".repeat(64),"4".repeat(64),"b".repeat(64)]));
    let initial = json!([{"available":1000000,"held":0}]);
    assert_eq!(w.wallet(), initial);
    assert_eq!(w.get(client, "key", 200)["data"]["scope"], "client");
    w.get(client, "statement?format=json&format=csv", 400);
    assert_eq!(
        w.get(client, "statement?format=json", 200)["total_micro_gbp"],
        0
    );
    assert!(w.get(client, "statement?format=csv", 200).is_string());
    let target = format!("keys/{id}");
    w.call(owner, "PATCH", &target, json!({"days":7}), 200);
    let meta = w.get(client, "key", 200);
    let expiry = chrono::DateTime::parse_from_rfc3339(meta["data"]["expires_at"].as_str().unwrap())
        .unwrap()
        .timestamp();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!((expiry - now - 7 * 86400).abs() < 10);
    w.call(owner, "PATCH", &target, json!({"days":0}), 400);
    w.call(client, "PATCH", &target, json!({"days":8}), 403);
    w.call(
        owner,
        "PATCH",
        &format!("keys/{}", "d".repeat(64)),
        json!({"days":7}),
        404,
    );
    let list = w.get(owner, "keys", 200);
    let rows = list["data"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|r| r["client"] == "demo" && r.get("key").is_none())
    );
    for skip in [1, 0, 2, 3, 99] {
        assert_eq!(
            w.get(owner, &format!("keys?offset={skip}"), 200)["data"],
            json!(&rows[skip.min(rows.len())..])
        );
    }
    for bad in ["-1", "1.5", "", "2x", "9007199254740992", "1&offset=2"] {
        w.get(owner, &format!("keys?offset={bad}"), 400);
    }
    w.get(client, "keys?offset=1", 403);
    assert_eq!(w.wallet(), initial);
    for (name, hold, actual) in [
        ("charged", 500, Some(300)),
        ("zero", 100, Some(0)),
        ("open", 200, None),
    ] {
        w.sql("INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,'a','demo',?,?)",json!([name,hold,id]));
        if let Some(n) = actual {
            w.sql(
                "INSERT INTO settlements(request,actual) VALUES(?,?)",
                json!([name, n]),
            );
        }
    }
    let aggregate = |r: &Value| {
        assert_eq!(
            json!([
                r["spent_micro_gbp"],
                r["held_micro_gbp"],
                r["settled_requests"],
                r["pending_requests"]
            ]),
            json!([300, 200, 2, 1])
        )
    };
    let list = w.get(owner, "keys", 200);
    let rows = list["data"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    aggregate(rows.iter().find(|r| r["id"] == id).unwrap());
    assert_eq!(
        w.get(owner, "keys?offset=1", 200)["data"],
        json!(&rows[1..])
    );
    assert_eq!(w.get(owner, "keys?offset=99", 200)["data"], json!([]));
    aggregate(&w.get(owner, &target, 200)["data"]);
    w.get(owner, &format!("keys/{}", "b".repeat(64)), 404);
    for disabled in [true, false] {
        w.call(owner, "PATCH", &target, json!({"disabled":disabled}), 200);
        aggregate(&w.get(owner, &target, 200)["data"]);
    }
    assert_eq!(w.wallet(), json!([{"available":999500,"held":200}]));
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn workspace_privacy_and_concurrent_topups() {
    let mut w = Worker::start();
    w.sql(
        "INSERT INTO wallets(agency) VALUES('root'),('child'),('sibling'),('external')",
        json!([]),
    );
    w.sql("INSERT INTO members VALUES('person@example.invalid','root','',''),('external@example.invalid','external','','')",json!([]));
    w.sql(
        "INSERT INTO account_workspaces VALUES('child','root','Test'),('sibling','root','Other')",
        json!([]),
    );
    w.sql(
        "INSERT INTO account_privacy VALUES('root',0,?)",
        json!([r#"["openai"]"#]),
    );
    let token = "a".repeat(64);
    w.sql(
        "INSERT INTO sessions VALUES(?,'root',unixepoch()+300)",
        json!([format!("{:x}", Sha256::digest(&token))]),
    );
    let workspace = |w: &mut Worker, id: &str, name: &str, foreign: bool, status: u16| {
        let mut request = json!({"path":format!("/v1/account/workspaces/{id}"),"method":"GET","headers":{"cookie":format!("__Host-channel={token}")}});
        if !name.is_empty() {
            request["method"] = json!("PATCH");
            request["body"] = json!({"name":name});
        }
        if foreign {
            request["headers"]["origin"] = json!("https://foreign.invalid");
        }
        let response = w.send(request);
        assert_eq!(response["status"], status, "{response}");
        serde_json::from_str::<Value>(response["text"].as_str().unwrap()).unwrap()["workspace"]
            .clone()
    };
    for id in ["root", "child"] {
        assert_eq!(workspace(&mut w, id, "", false, 200)["agency"], id);
    }
    workspace(&mut w, "external", "", false, 404);
    workspace(&mut w, "child", "Other", false, 409);
    workspace(&mut w, "external", "Changed", false, 404);
    workspace(&mut w, "root", "Changed", false, 400);
    workspace(&mut w, "child", "Changed", true, 403);
    assert_eq!(workspace(&mut w, "child", "", false, 200)["name"], "Test");
    workspace(&mut w, "child", "  Studio  ", false, 200);
    assert_eq!(workspace(&mut w, "child", "", false, 200)["name"], "Studio");
    let key = format!("ch_{}", "e".repeat(64));
    w.sql(
        "INSERT INTO channel_keys(digest,agency) VALUES(?,'child')",
        json!([format!("{:x}", Sha256::digest(&key))]),
    );
    assert_eq!(
        w.get(&key, "guardrails/workspace", 200)["blocked"],
        json!(["openai"])
    );
    let models = w.get(&key, "models/user", 200);
    let rows = models["data"].as_array().unwrap();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|row| row["id"] != "gpt-5.4-mini"));
    assert!(
        rows.iter()
            .all(|r| !r["id"].as_str().unwrap().starts_with("openai/"))
    );
    w.sql("INSERT INTO auto_topups(agency,customer,method,enabled) VALUES('child','customer','card',1)",json!([]));
    for ticks in [2, 1, 1] {
        assert_eq!(w.send(json!({"ticks":ticks}))["payments"], 1);
    }
    assert_eq!(
        w.sql(
            "SELECT available FROM wallets WHERE agency='child'",
            json!([])
        )[0]["available"],
        20000000
    );
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn sandbox_checkout() {
    let owner = &format!("ch_{}", "1".repeat(64));
    let other = &format!("ch_{}", "2".repeat(64));
    let setup = |options: &[&str]| {
        let mut w = Worker::configured(options);
        w.sql("INSERT INTO wallets(agency) VALUES('a'),('b')", json!([]));
        w.sql(
            "INSERT INTO channel_keys(digest,agency) VALUES(?,'a'),(?,'b')",
            json!([
                format!("{:x}", Sha256::digest(owner)),
                format!("{:x}", Sha256::digest(other))
            ]),
        );
        w
    };
    for provider in ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GEMINI_API_KEY"] {
        let mut w = setup(&["--sandbox", provider]);
        w.call(owner, "POST", "checkout", json!({"credit_pence":2000}), 503);
        assert_eq!(w.sql("SELECT * FROM checkout_orders", json!([])), json!([]));
    }
    let mut w = setup(&["--sandbox"]);
    w.sql(
        "INSERT INTO oauth_identities VALUES('google','g','a'),('github','h','a')",
        json!([]),
    );
    assert_eq!(w.wallet()[0]["available"], 250000);
    assert_eq!(
        w.sql("SELECT available FROM wallets WHERE agency='b'", json!([]))[0]["available"],
        0
    );
    w.sql("INSERT INTO clients VALUES('a','trial')", json!([]));
    w.sql(
        "INSERT INTO reservations(request,agency,client,maximum) VALUES('one','a','trial',250000)",
        json!([]),
    );
    w.sql(
        "INSERT INTO settlements(request,actual) VALUES('one',250000)",
        json!([]),
    );
    assert_eq!(w.wallet()[0]["available"], 0);
    let created = w.call(owner, "POST", "checkout", json!({"credit_pence":2000}), 200);
    let path = &format!("checkout?order={}", created["id"].as_str().unwrap());
    assert_eq!(w.send(json!({"order":"mock-0"}))["amount"], 2090);
    assert_eq!(w.get(owner, path, 200)["state"], "pending");
    assert_eq!(w.sql("SELECT * FROM topups", json!([])), json!([]));
    w.get(other, path, 404);
    w.send(json!({"order":"mock-0","patch":{"state":"completed","amount":1999}}));
    w.get(owner, path, 502);
    assert_eq!(w.wallet()[0]["available"], 0);
    w.send(json!({"order":"mock-0","patch":{"amount":2090}}));
    w.get(owner, path, 200);
    w.get(owner, path, 200);
    assert_eq!(
        w.sql(
            "SELECT credit_pence,fee_pence,paid_pence FROM topups",
            json!([])
        ),
        json!([{"credit_pence":2000,"fee_pence":90,"paid_pence":2090}])
    );
    assert_eq!(w.wallet()[0]["available"], 20000000);
    w.sql(
        "INSERT INTO reservations(request,agency,client,maximum) VALUES('two','a','trial',10000)",
        json!([]),
    );
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn routing_order_filtering_and_dispatch() {
    let mut w = Worker::start();
    let owner = &format!("ch_{}", "a".repeat(64));
    w.sql(
        "INSERT INTO wallets(agency,available) VALUES('a',1000000)",
        json!([]),
    );
    w.sql(
        "INSERT INTO channel_keys(digest,agency) VALUES(?,'a')",
        json!([format!("{:x}", Sha256::digest(owner))]),
    );
    let client = w.call(owner, "POST", "clients", json!({"name":"demo"}), 201);
    let key = client["key"].as_str().unwrap();
    let open = "gpt-5.4-mini";
    let google = "gemini-3.1-flash-lite";
    let claude = "claude-haiku-4-5-20251001";
    let messages = json!([{"role":"user","content":"test"}]);
    let preview = |w: &mut Worker, mut body: Value, status: u16| {
        body["messages"] = messages.clone();
        w.call(key, "POST", "routing/preview", body, status)
    };
    let routes = |v: Value| {
        v["routes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["provider"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let global = json!({"by":"price","partition":"none"});
    for (p, expected) in [
        (
            json!({"sort":"price"}),
            vec!["anthropic", "openai", "google"],
        ),
        (
            json!({"sort":"price","allow_fallbacks":false}),
            vec!["anthropic"],
        ),
        (
            json!({"sort":global}),
            vec!["google", "openai", "anthropic"],
        ),
        (
            json!({"sort":global,"order":["openai"]}),
            vec!["openai", "google", "anthropic"],
        ),
        (
            json!({"sort":global,"allow_fallbacks":false}),
            vec!["google"],
        ),
        (
            json!({"max_price":{"input_cache_read":0.025}}),
            vec!["google"],
        ),
        (
            json!({"max_price":{"input_cache_read":0.075}}),
            vec!["openai", "google"],
        ),
        (
            json!({"sort":"price","ignore":["google"],"max_price":{"completion":4.5}}),
            vec!["openai"],
        ),
        (
            json!({"order":["openai"],"allow_fallbacks":false}),
            vec!["openai"],
        ),
    ] {
        assert_eq!(
            routes(preview(
                &mut w,
                json!({"models":[claude,open,google],"provider":p}),
                200
            )),
            expected,
            "{p}"
        );
    }
    preview(
        &mut w,
        json!({"model":open,"provider":{"max_price":{"input_cache_read":0}}}),
        400,
    );
    let decision = &preview(
        &mut w,
        json!({"models":[claude,open,google],"provider":{"sort":global,"ignore":["anthropic"]}}),
        200,
    )["routing_decision"];
    assert_eq!(
        decision["price_basis"],
        "one_uncached_input_token_plus_one_output_token"
    );
    assert_eq!(
        decision["price_comparison"],
        json!([
 {"model":google,"provider":"google","input_usd_nano_per_token":250,"output_usd_nano_per_token":1500},
 {"model":open,"provider":"openai","input_usd_nano_per_token":750,"output_usd_nano_per_token":4500}])
    );
    let tools = json!([{"type":"function","function":{"name":"price","parameters":{"type":"object","properties":{}}}}]);
    assert_eq!(
        routes(preview(
            &mut w,
            json!({"models":[google,open],"tools":tools,"provider":{"require_parameters":true}}),
            200
        )),
        ["openai"]
    );
    for required in [true, false] {
        preview(
            &mut w,
            json!({"model":google,"tools":tools,"provider":{"require_parameters":required}}),
            400,
        );
    }
    preview(
        &mut w,
        json!({"model":open,"plugins":[{"id":"web"}],"provider":{"require_parameters":true}}),
        400,
    );
    let object = json!({"type":"json_object"});
    assert_eq!(
        routes(preview(
            &mut w,
            json!({"models":[claude,open],"response_format":object}),
            200
        )),
        ["openai"]
    );
    preview(
        &mut w,
        json!({"model":claude,"response_format":object}),
        400,
    );
    preview(
        &mut w,
        json!({"model":open,"response_format":{"type":"json_schema"}}),
        400,
    );
    let strict = json!({"type":"json_schema","json_schema":{"name":"case","strict":true,"schema":{"type":"object","additionalProperties":false}}});
    assert_eq!(
        routes(preview(
            &mut w,
            json!({"models":["deepseek-flash",open],"response_format":strict}),
            200
        )),
        ["openai"]
    );
    preview(
        &mut w,
        json!({"model":"deepseek-flash","response_format":strict}),
        400,
    );
    assert_eq!(w.send(json!({"provider":{"status":429}})), json!([]));
    let dispatch = |w: &mut Worker, mut body: Value, status: u16| {
        body["messages"] = messages.clone();
        w.call(key, "POST", "chat/completions", body, status)
    };
    for (order, retry) in [
        (json!(["openai", "google"]), true),
        (json!(["openai"]), false),
    ] {
        let body =
            json!({"models":[open,google],"provider":{"order":order,"allow_fallbacks":false}});
        let d = &preview(&mut w, body.clone(), 200)["routing_decision"];
        assert_eq!(d["can_try_another_provider"], retry);
        assert_eq!(d["max_provider_attempts"], order.as_array().unwrap().len());
        assert_eq!(d["fallbacks_allowed"], false);
        let result = dispatch(&mut w, body, if retry { 200 } else { 429 });
        let attempts = if retry {
            &result["channel"]["attempts"]
        } else {
            assert_eq!(result["billing_status"], "released");
            &result["attempts"]
        };
        assert_eq!(attempts[0]["outcome"], "unavailable");
        assert_eq!(attempts[0]["provider"], "openai");
        assert_eq!(
            attempts.as_array().unwrap().len(),
            order.as_array().unwrap().len()
        );
        if retry {
            assert_eq!(attempts[1]["provider"], "google");
            assert_eq!(attempts[1]["outcome"], "served");
        }
    }
    let pair = json!({"models":[open,google]});
    w.send(json!({"provider":{"status":500}}));
    let failed = dispatch(&mut w, pair.clone(), 502);
    assert_eq!(failed["billing_status"], "pending");
    assert_eq!(failed["attempts"][0]["outcome"], "uncertain");
    let first_only = json!(["api.frankfurter.dev", "api.openai.com"]);
    assert_eq!(w.send(json!({"provider":{"interrupt":true}})), first_only);
    let stream = dispatch(&mut w, json!({"models":[open,google],"stream":true}), 200);
    assert!(stream.as_str().unwrap().contains("hello"));
    assert_eq!(w.send(json!({"provider":{"status":429}})), first_only);
    let attempts = w.sql(
        "SELECT attempts FROM routing_decisions WHERE attempts LIKE '%stream_started%'",
        json!([]),
    );
    assert_eq!(attempts.as_array().unwrap().len(), 1);
    let rules = |w: &mut Worker, providers: Value, models: Value, zdr: bool| {
        w.call(
            owner,
            "POST",
            "guardrails/workspace",
            json!({"models":models,"providers":providers,"zdr":zdr,"tools":false}),
            200,
        )
    };
    rules(&mut w, json!(["google"]), Value::Null, false);
    preview(
        &mut w,
        json!({"models":[open,google],"provider":{"order":["openai"],"allow_fallbacks":false}}),
        403,
    );
    assert_eq!(routes(preview(&mut w, pair.clone(), 200)), ["google"]);
    rules(&mut w, Value::Null, json!([open]), false);
    for b in [
        pair,
        json!({"model":"channel/auto"}),
        json!({"models":[google,open],"provider":{"allow_fallbacks":false}}),
    ] {
        dispatch(&mut w, b, 429);
        assert_eq!(w.send(json!({"provider":{"status":429}})), first_only);
    }
    dispatch(&mut w, json!({"model":google}), 403);
    rules(&mut w, Value::Null, Value::Null, true);
    preview(&mut w, json!({"model":open}), 403);
    rules(&mut w, json!([]), Value::Null, false);
    preview(&mut w, json!({"model":open}), 403);
    rules(&mut w, Value::Null, Value::Null, false);
    w.call(owner,"POST","routing/settings",json!({"model":"channel/auto","locked":true,"sort":"","cost_tier":"low","allowed_models":["*/*"],"excluded_models":["google/*","anthropic/*"]}),200);
    assert_eq!(routes(preview(&mut w, json!({}), 200)), ["openai"]);
    preview(
        &mut w,
        json!({"model":"channel/auto","plugins":[{"id":"auto-router"}]}),
        400,
    );
    assert_eq!(
        routes(preview(&mut w, json!({"model":google}), 200)),
        ["google"]
    );
}

impl Worker {
    fn with_client() -> (Self, String, String) {
        Self::configured(&["--two-providers"]).seed_client()
    }
    fn seed_client(self) -> (Self, String, String) {
        let mut w = self;
        let owner = format!("ch_{}", "2".repeat(64));
        w.sql(
            "INSERT INTO wallets(agency,available) VALUES('a',1000000)",
            json!([]),
        );
        w.sql(
            "INSERT INTO channel_keys(digest,agency) VALUES(?,'a')",
            json!([format!("{:x}", Sha256::digest(&owner))]),
        );
        let client = w.call(&owner, "POST", "clients", json!({"name":"demo"}), 201);
        (w, owner, client["key"].as_str().unwrap().to_owned())
    }
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn dropped_provider_and_month_boundary() {
    use std::{io::Read, net::TcpListener, time::Duration};
    let (mut w, owner, client) = Worker::with_client();
    let key = &client;
    w.call(
        &owner,
        "POST",
        "presets",
        json!({"slug":"local","config":{"model":"gpt-5.4-mini","max_tokens":8}}),
        200,
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    w.send(json!({"provider":{"port":port}}));
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut size = None;
        for line in reader.by_ref().lines() {
            let line = line.unwrap();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                size = Some(n.trim().parse::<usize>().unwrap());
            }
        }
        let mut data = vec![0; size.unwrap()];
        reader.read_exact(&mut data).unwrap();
        let payload: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(payload["model"], "gpt-5.4-mini");
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100\r\nConnection: close\r\n\r\n{\"usage\":").unwrap();
    });
    let failure=w.send(json!({"path":"/v1/chat/completions","method":"POST","headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json","x-title":"Synthetic reader"},"body":{"preset":"local","messages":[{"role":"user","content":"Test"}]}}));
    assert_eq!(failure["status"], 502, "{failure}");
    assert_eq!(
        w.send(json!({"provider":{}})),
        json!(["api.frankfurter.dev", "api.openai.com"])
    );
    server.join().unwrap();
    assert_eq!(failure["headers"]["x-should-retry"], "false");
    let receipt: Value = serde_json::from_str(failure["text"].as_str().unwrap()).unwrap();
    assert_eq!(receipt["billing_status"], "pending");
    let id = receipt["request"].as_str().unwrap();
    assert_eq!(failure["headers"]["x-channel-request-id"], id);
    let path = &format!("generation?id={id}");
    let hold = &w.get(key, path, 200)["data"];
    assert_eq!(hold["status"], "pending");
    assert_eq!(hold["app_title"], "Synthetic reader");
    assert_eq!(hold["serving_provider"], Value::Null);
    assert_eq!(hold["held_micro_gbp"], 10000);
    assert_eq!(hold["micro_gbp"], Value::Null);
    w.send(json!({"ticks":1}));
    let statement = w.get(key, "statement", 200);
    assert_eq!(statement["requests"].as_array().unwrap().len(), 1);
    assert_eq!(statement["requests"][0]["request"], id);
    assert_eq!(statement["requests"][0]["status"], "pending");
    assert_eq!(statement["requests"][0]["micro_gbp"], Value::Null);
    assert_eq!(statement["total_held_micro_gbp"], 10000);
    for k in ["total_usd_nano", "total_micro_eur", "total_micro_gbp"] {
        assert_eq!(statement[k], 0, "{statement}");
    }
    assert_eq!(w.wallet(), json!([{"available":990000,"held":10000}]));
    assert_eq!(
        w.get(&owner, "credits", 200),
        json!({"currency":"GBP","trial_granted_micro_gbp":0,"available_micro_gbp":990000,"held_micro_gbp":10000,"settled_usage_micro_gbp":0})
    );
    w.sql(
        "UPDATE reservations SET recorded_at='2001-01-31 23:59:59' WHERE request=?",
        json!([id]),
    );
    for query in [
        "month=2026-13",
        "month=2026-1",
        "month=2026-01&month=2026-02",
    ] {
        w.get(key, &format!("statement?{query}"), 400);
    }
    let historical = "statement?month=2001-01";
    assert_eq!(
        w.get(key, historical, 200)["requests"][0]["status"],
        "pending"
    );
    w.send(json!({"ticks":2}));
    assert_eq!(w.get(key, historical, 200)["requests"], json!([]));
    let statement = w.get(key, "statement", 200);
    assert_eq!(statement["requests"].as_array().unwrap().len(), 1);
    assert_eq!(statement["requests"][0]["status"], "released");
    assert_eq!(statement["requests"][0]["micro_gbp"], 0);
    assert_eq!(statement["total_held_micro_gbp"], 0);
    assert_eq!(statement["total_micro_gbp"], 0);
    let released = &w.get(key, path, 200)["data"];
    assert_eq!(released["status"], "released");
    assert_eq!(released["held_micro_gbp"], 0);
    assert_eq!(released["micro_gbp"], 0);
    assert_eq!(
        w.sql("SELECT count(*) n FROM settlements", json!([]))[0]["n"],
        1
    );
    assert_eq!(w.wallet(), json!([{"available":1000000,"held":0}]));
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn catalogue_support_and_routing_guide() {
    let (mut w, owner, client) = Worker::with_client();
    let key = &client;
    let data = |w: &mut Worker, path: &str| w.get(key, path, 200)["data"].clone();
    assert_eq!(
        data(&mut w, "models/user?enforce_distillable_text=true"),
        json!([])
    );
    assert_eq!(
        data(&mut w, "models?enforce_distillable_text=false"),
        data(&mut w, "models")
    );
    w.get(
        key,
        "models?enforce_distillable_text=true&enforce_distillable_text=false",
        400,
    );
    let invoice = "models/user?endpoints=/v1/chat/completions&input_modalities=text&response_format=json_schema&max_price=3&max_output_price=15&sort=pricing-low-to-high";
    let eligible = data(&mut w, invoice);
    let rows = eligible.as_array().unwrap();
    assert!(!rows.is_empty());
    for entry in rows {
        assert!(
            entry["supported_parameters"]
                .as_array()
                .unwrap()
                .contains(&json!("structured_outputs"))
        );
        for (k, max) in [("prompt", 3.), ("completion", 15.)] {
            assert!(
                entry["pricing"][k]
                    .as_str()
                    .unwrap()
                    .parse::<f64>()
                    .unwrap()
                    * 1e6
                    <= max
            );
        }
        assert!(
            entry["qualified_id"]
                .as_str()
                .unwrap()
                .starts_with(&format!("{}/", entry["owned_by"].as_str().unwrap()))
        );
    }
    assert_eq!(
        data(&mut w, &invoice.replace("max_price=3", "max_price=0")),
        json!([])
    );
    let messages = |w: &mut Worker, param: &str| {
        data(
            w,
            &format!("models/user?endpoints=/v1/messages&supported_parameters={param}"),
        )
    };
    let stops = messages(&mut w, "stop_sequences");
    assert_eq!(stops, messages(&mut w, "stop"));
    assert!(!stops.as_array().unwrap().is_empty());
    assert!(stops.as_array().unwrap().iter().all(|r| {
        r["supported_parameters"]
            .as_array()
            .unwrap()
            .contains(&json!("stop"))
    }));
    assert_eq!(messages(&mut w, "stream"), json!([]));
    let ticket = w.call(
        &owner,
        "POST",
        "support",
        json!({"message":"Synthetic billing question"}),
        201,
    );
    let id = ticket["id"].as_str().unwrap();
    assert_eq!(
        w.get(&owner, &format!("support?id={id}"), 200)["ticket"]["message"],
        "Synthetic billing question"
    );
    w.sql("INSERT INTO wallets(agency) VALUES('other')", json!([]));
    w.sql(
        "INSERT INTO support_tickets(id,agency,message) VALUES('other-ticket','other','Private')",
        json!([]),
    );
    w.get(&owner, "support?id=other-ticket", 404);
    let tickets = w.get(&owner, "support", 200);
    assert_eq!(tickets["tickets"].as_array().unwrap().len(), 1);
    assert_eq!(tickets["tickets"][0]["id"], id);
    for path in ["support", "credits"] {
        w.get(key, path, 403);
    }
    assert_eq!(
        w.get(key, "key", 200),
        json!({"data":{"client":"demo","scope":"client","is_management_key":false,"expires_at":null}})
    );
    w.call(key, "POST", "key", json!({}), 405);
    let expiry = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 3600;
    w.sql(
        "UPDATE channel_keys SET expires_at=? WHERE client='demo'",
        json!([expiry]),
    );
    assert_eq!(
        data(&mut w, "key")["expires_at"],
        chrono::DateTime::from_timestamp(expiry, 0)
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    );
    w.sql(
        "UPDATE channel_keys SET expires_at=NULL WHERE client='demo'",
        json!([]),
    );
    let providers = data(&mut w, "providers");
    let provider = |name: &str| {
        providers
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["slug"] == name)
            .unwrap()
    };
    assert_eq!(
        provider("openai")["embedding_models"],
        json!(["text-embedding-3-small"])
    );
    assert_eq!(provider("openai")["models"], json!(["gpt-5.4-mini"]));
    assert_eq!(provider("google")["embedding_models"], json!([]));
    assert_eq!(
        data(&mut w, "model/openai/text-embedding-3-small")["endpoints"],
        json!(["/v1/embeddings"])
    );
    let clock = "strict=true&supported_hosted_tools=openrouter%3Adatetime";
    assert_eq!(
        data(&mut w, &format!("models?{clock}"))[0]["owned_by"],
        "openai"
    );
    assert_eq!(data(&mut w, &format!("models/count?{clock}"))["count"], 1);
    assert_eq!(
        data(&mut w, &format!("models?{clock}&provider=google")),
        json!([])
    );
    for row in data(&mut w, "models?output_modalities=all")
        .as_array()
        .unwrap()
    {
        let supported = row
            .get("supported_hosted_tools")
            .cloned()
            .unwrap_or(json!([]));
        assert_eq!(
            supported,
            if row["supported_parameters"]
                .as_array()
                .unwrap()
                .contains(&json!("tools"))
            {
                json!(["openrouter:datetime"])
            } else {
                json!([])
            }
        );
    }
    for (path, expected) in [
        ("models?q=GPT&providers=OpenAI,Google", vec!["openai"]),
        ("models/user?q=GPT&providers=Google", vec![]),
        ("models?provider=google&q=FLASH", vec!["google"]),
        ("models?min_price=0.25&max_price=0.25", vec!["google"]),
        ("models/user?min_price=0.5", vec!["openai"]),
        ("models?max_price=0", vec![]),
        ("models?model_authors=Google,Anthropic", vec!["google"]),
        ("models/user?model_authors=openai&providers=Google", vec![]),
        (
            "models?model_authors=OpenAI&output_modalities=embeddings",
            vec!["openai"],
        ),
        (
            "models?min_output_price=1.5&max_output_price=1.5",
            vec!["google"],
        ),
        ("models/user?min_output_price=4&max_price=0.25", vec![]),
        (
            "models?output_modalities=all&max_output_price=0",
            vec!["openai"],
        ),
        ("models?sort=pricing-low-to-high&limit=1", vec!["google"]),
        (
            "models/user?sort=pricing-low-to-high&limit=1&offset=1",
            vec!["openai"],
        ),
        ("models?q=gpt&offset=1", vec![]),
    ] {
        let found = data(&mut w, path);
        assert_eq!(
            found
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["owned_by"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected,
            "{path}"
        );
    }
    for (filter, n) in [
        ("q=GPT&providers=Google", 0),
        ("max_price=0.25", 1),
        ("min_output_price=4.5", 1),
        ("offset=2&limit=1", 2),
    ] {
        assert_eq!(data(&mut w, &format!("models/count?{filter}"))["count"], n);
    }
    for endpoint in ["models", "models/count"] {
        for filter in [
            "q=gpt&q=claude",
            "sort=pricing-low-to-high&sort=pricing-high-to-low",
        ] {
            w.get(key, &format!("{endpoint}?strict=true&{filter}"), 400);
        }
    }
    for q in [
        "min_output_price=2&max_output_price=1",
        "limit=0",
        "limit=1001",
        "offset=-1",
        "limit=2.5",
        "offset=",
        "limit=1&limit=2",
        "max_price=-1",
        "min_price=",
        "max_price=Infinity",
        "min_price=1&max_price=.5",
        "max_price=0&max_price=1",
    ] {
        w.get(key, &format!("models?{q}"), 400);
    }
    let routers = w.send(json!({"path":"/v1/routers","method":"GET"}));
    assert_eq!(
        serde_json::from_str::<Value>(routers["text"].as_str().unwrap()).unwrap()["data"],
        json!([{"id":"channel/auto","strategy":"price","supported_cost_tiers":["low"],"available":true,"models":["gemini-3.1-flash-lite","gpt-5.4-mini"]}])
    );
    w.call(key, "POST", "routers", json!({}), 405);
    let preview = |w: &mut Worker, body: Value| w.call(key, "POST", "routing/preview", body, 200);
    let routes = |v: &Value| {
        v["routes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["provider"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let fallback = preview(
        &mut w,
        json!({"models":["gpt-5.4-mini","claude-haiku-4-5-20251001"],"messages":[{"role":"user","content":"Hello"}]}),
    );
    assert_eq!(routes(&fallback), ["openai"]);
    assert_eq!(fallback["maximum_hold_micro_gbp"], 10000);
    let guide = include_str!("../../cloudflare-public/docs/routing.html");
    let samples: Vec<_> = guide
        .split("<pre")
        .skip(1)
        .filter_map(|s| {
            let (attrs, tail) = s.split_once('>')?;
            if !attrs.is_empty() && !attrs.starts_with(' ') {
                return None;
            }
            let raw = tail
                .split_once("</pre>")
                .unwrap()
                .0
                .replace("<code>", "")
                .replace("</code>", "");
            Some(serde_json::from_str::<Value>(&raw).unwrap())
        })
        .collect();
    let expected = [
        vec!["google"],
        vec!["google"],
        vec!["google", "openai"],
        vec!["openai", "google"],
        vec!["google"],
        vec!["openai"],
        vec!["google", "openai"],
    ];
    assert_eq!(samples.len(), expected.len());
    for (mut b, providers) in samples.into_iter().zip(expected) {
        let plan = preview(&mut w, b.clone());
        assert_eq!(routes(&plan), providers);
        if b["plugins"]
            .as_array()
            .is_some_and(|p| p.iter().any(|v| v["cost_tier"] == "low"))
        {
            let d = &plan["routing_decision"];
            assert_eq!(d["cost_tier"], "low");
            assert_eq!(d["output_token_budget"], b["max_tokens"]);
            let n = b["messages"].to_string().len().div_ceil(4) as u64;
            assert_eq!(d["estimated_input_tokens"], n);
            for price in d["price_comparison"].as_array().unwrap() {
                assert_eq!(
                    price["estimated_cost_usd_nano"],
                    n * price["input_usd_nano_per_token"].as_u64().unwrap()
                        + b["max_tokens"].as_u64().unwrap()
                            * price["output_usd_nano_per_token"].as_u64().unwrap()
                );
            }
        }
        if b["provider"]["sort"]["partition"] == "model" {
            b["provider"]["sort"]["partition"] = json!("none");
            for allow in [true, false] {
                b["provider"]["allow_fallbacks"] = json!(allow);
                assert_eq!(
                    routes(&preview(&mut w, b.clone())),
                    if allow {
                        vec!["google", "openai"]
                    } else {
                        vec!["google"]
                    }
                );
            }
        }
    }
    assert_eq!(w.wallet(), json!([{"available":1000000,"held":0}]));
}

#[path = "workflows/previews.rs"]
mod previews;

#[path = "workflows/providers.rs"]
mod providers;
#[path = "workflows/workspace.rs"]
mod workspace;

#[cfg(feature = "ledger-bench")]
#[test]
#[ignore = "requires build-bench and local Miniflare"]
fn ledger_burst() {
    let mut w = Worker::configured(&["--ledger-bench"]);
    let rejected = |w: &mut Worker, sql: &str, args: Value, expected: &str| {
        let error = w.send(json!({"sql":sql,"args":args,"captureError":true}));
        assert!(
            error.as_str().is_some_and(|s| s.contains(expected)),
            "{error}"
        );
    };
    let mut times = Vec::new();
    let headers = json!({"authorization":"Bearer fixture-only","content-type":"application/json"});
    for (method, h, status) in [
        ("POST", json!({}), 403),
        ("GET", headers.clone(), 405),
        ("POST", headers.clone(), 400),
    ] {
        let response = w.send(json!({"method":method,"path":"/bench","headers":h}));
        assert_eq!(response["status"], status, "{response}");
    }
    for round in 0..5 {
        let agency = format!("synthetic-bench-01234567-89ab-cdef-0123-456789abcdef-{round}");
        w.sql("INSERT INTO wallets(agency) VALUES(?)", json!([agency]));
        w.sql(
            "INSERT INTO clients VALUES(?1,'a'),(?1,'b')",
            json!([agency]),
        );
        let topup =
            "INSERT INTO topups(payment,agency,credit_pence,paid_pence) VALUES(?1,?1,2000,2090)";
        w.sql(topup, json!([agency]));
        rejected(&mut w, topup, json!([agency]), "UNIQUE");
        let balance = |w: &mut Worker| {
            w.sql(
                "SELECT available,held FROM wallets WHERE agency=?",
                json!([agency]),
            )
        };
        let calls:Vec<_>=(0..40).map(|i|json!({"path":"/bench","method":"POST","headers":headers,"body":{"agency":agency,"client":if i%2==0{"b"}else{"a"},"id":format!("{agency}-{i}")}})).collect();
        let start = std::time::Instant::now();
        let results = w.send(json!({"batch":calls}));
        let elapsed = start.elapsed();
        let mut winners = Vec::new();
        assert_eq!(results.as_array().unwrap().len(), 40);
        for (call, r) in calls.iter().zip(results.as_array().unwrap()) {
            assert_eq!(r["status"], 200, "{r}");
            let v: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
            times.push(r["elapsed"].as_f64().unwrap());
            if v["accepted"].as_bool().unwrap() {
                winners.push(&call["body"]);
            }
        }
        assert_eq!(winners.len(), 4);
        assert_eq!(balance(&mut w), json!([{"available":0,"held":20000000}]));
        let settle = "INSERT INTO settlements(request,actual) VALUES(?,?)";
        rejected(
            &mut w,
            settle,
            json!([winners[0]["id"], 5000001]),
            "exceeds reservation",
        );
        for row in &winners {
            w.sql(settle, json!([row["id"], 4000000]));
        }
        rejected(&mut w, settle, json!([winners[0]["id"], 4000000]), "UNIQUE");
        assert_eq!(balance(&mut w), json!([{"available":4000000,"held":0}]));
        for client in ["a", "b"] {
            let usage = w.sql(
                "SELECT usage_micro_gbp FROM client_usage WHERE agency=? AND client=?",
                json!([agency, client]),
            );
            let amount = winners.iter().filter(|r| r["client"] == client).count() * 4000000;
            assert_eq!(
                usage[0]["usage_micro_gbp"].as_u64().unwrap_or(0),
                amount as u64
            );
        }
        println!(
            "Round {} accepted 4 and declined 36 in {elapsed:?}",
            round + 1
        );
    }
    times.sort_by(f64::total_cmp);
    for p in [50, 95, 99] {
        println!("p{p} {:.1} ms", times[(times.len() * p).div_ceil(100) - 1]);
    }
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn public_release_contract() {
    use channel_gateway::release::{CHECKS, Check};
    let (mut w, _, key) = providers::setup();
    let mut quickstart = String::new();
    let mut failed = Vec::new();
    let before = w.wallet();
    w.send(json!({"script":[]}));
    for check in CHECKS {
        let path = check.path();
        let (status, text) = if path.starts_with("/docs/") {
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../cloudflare-public");
            let mut file = root.join(&path[1..]);
            if file.extension().is_none() {
                file.set_extension("html");
            }
            (200, std::fs::read_to_string(file).unwrap())
        } else {
            let mut req =
                json!({"path":path,"method":"GET","headers":{"content-type":"application/json"}});
            if let Some(body) = check.body() {
                req["body"] = body;
                req["method"] = json!("POST");
            }
            if check == Check::LowCost {
                req["headers"]["authorization"] = json!(format!("Bearer {key}"));
            }
            let r = w.send(req);
            (
                r["status"].as_u64().unwrap() as u16,
                r["text"].as_str().unwrap().to_owned(),
            )
        };
        assert!(!check.verify(500, &text, &quickstart));
        assert!(!check.verify(status, "{}", &quickstart));
        if !check.verify(status, &text, &quickstart) {
            failed.push((check, status, text.chars().take(800).collect::<String>()));
        }
        if check == Check::Quickstart {
            quickstart = text;
        } else if check == Check::LowCost {
            let mut plan: Value = serde_json::from_str(&text).unwrap();
            if let Some(row) = plan.pointer_mut("/routing_decision/price_comparison/0") {
                row["estimated_cost_usd_nano"] = json!(u64::MAX);
                assert!(!check.verify(status, &plan.to_string(), &quickstart));
            }
        }
    }
    assert_eq!(w.wallet(), before);
    assert_eq!(w.send(json!({"script":null}))["requests"], json!([]));
    assert!(failed.is_empty(), "{failed:?}");
}
