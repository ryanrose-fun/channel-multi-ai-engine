//! Run after worker-build with cargo test --test workflows -- --ignored.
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
            .args(["rust-gateway/tests/worker.cjs", "--bridge"])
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
