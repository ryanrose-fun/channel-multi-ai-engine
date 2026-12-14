use super::{Digest, Sha256, Value, Worker, json};
fn digest(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn auth(w: &mut Worker, path: &str, cookie: &str, status: u16) -> Value {
    let r =
        w.send(json!({"method":"GET","path":format!("/auth/{path}"),"headers":{"cookie":cookie}}));
    assert_eq!(r["status"], status, "{r}");
    r
}
struct Login {
    provider: &'static str,
    ticket: String,
    state: String,
}
impl Login {
    fn begin(w: &mut Worker, provider: &'static str, cookie: &str) -> Self {
        let r = auth(w, &format!("oauth/{provider}/start"), cookie, 303);
        let url = r["headers"]["location"].as_str().unwrap();
        let host = if provider == "google" {
            "accounts.google.com"
        } else {
            "github.com"
        };
        assert!(url.starts_with(&format!("https://{host}/")));
        let query = |name: &str| {
            url.split_once('?')
                .unwrap()
                .1
                .split('&')
                .filter_map(|part| part.split_once('='))
                .find(|(k, _)| *k == name)
                .unwrap()
                .1
        };
        assert_eq!(query("code_challenge_method"), "S256");
        assert!(!query("code_challenge").is_empty());
        let ticket = r["headers"]["set-cookie"].as_str().unwrap();
        assert!(ticket.contains("Secure; HttpOnly; SameSite=Lax; Max-Age=600"));
        Self {
            provider,
            ticket: ticket.split(';').next().unwrap().into(),
            state: query("state").into(),
        }
    }
    fn finish(&self, w: &mut Worker, cookie: &str, expected: &str) -> String {
        let suffix = if expected == "cancelled" {
            ""
        } else {
            "&code=a%2Bb"
        };
        let state = if expected == "expired" && self.provider == "google" {
            "bad"
        } else {
            &self.state
        };
        let path = format!("oauth/{}/callback?state={state}{suffix}", self.provider);
        let mut header = self.ticket.clone();
        if !cookie.is_empty() {
            header.push_str("; ");
            header.push_str(cookie)
        }
        let r = auth(w, &path, &header, 303);
        let target = if expected.is_empty() {
            String::new()
        } else {
            format!("?auth_error={expected}")
        };
        let h = &r["headers"];
        assert_eq!(
            h["location"],
            format!("https://local.test/workspace{target}"),
            "{r}"
        );
        assert_eq!(h["referrer-policy"], "no-referrer");
        let set = h["set-cookie"].as_str().unwrap();
        assert!(set.contains("Max-Age=0"));
        if !expected.is_empty() {
            return String::new();
        }
        let token = set
            .split_once("__Host-channel=")
            .unwrap()
            .1
            .split(';')
            .next()
            .unwrap();
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
        format!("__Host-channel={token}")
    }
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn verified_identity_linking() {
    let mut w = Worker::start();
    let providers = auth(&mut w, "providers", "", 200);
    assert_eq!(
        serde_json::from_str::<Value>(providers["text"].as_str().unwrap()).unwrap(),
        json!({"google":true,"github":true})
    );
    auth(&mut w, "oauth/invalid/start", "", 404);
    let google = Login::begin(&mut w, "google", "");
    google.finish(&mut w, "", "expired");
    google.finish(&mut w, "", "cancelled");
    let set = |w: &mut Worker, email: &str, verified: bool| {
        w.send(json!({"oauth":{"email":email,"verified":verified}}))
    };
    let email = "OAuth@Example.invalid";
    assert_eq!(set(&mut w, email, false), json!([]));
    google.finish(&mut w, "", "email");
    set(&mut w, email, true);
    let session = Login::begin(&mut w, "google", "").finish(&mut w, "", "");
    let row = w.sql(
        "SELECT agency FROM members WHERE email='oauth@example.invalid'",
        json!([]),
    );
    let account = row[0]["agency"].as_str().unwrap();
    let sessions = w.sql(
        "SELECT agency FROM sessions WHERE digest=?",
        json!([digest(session.split_once('=').unwrap().1)]),
    );
    assert_eq!(sessions[0]["agency"], account);
    Login::begin(&mut w, "github", "").finish(&mut w, "", "link");
    let link = Login::begin(&mut w, "github", &session);
    link.finish(&mut w, "", "expired");
    link.finish(&mut w, &session, "");
    assert_eq!(
        w.sql(
            "SELECT COUNT(*) AS n FROM oauth_identities WHERE agency=?",
            json!([account])
        )[0]["n"],
        2
    );
    set(&mut w, "updated@example.invalid", true);
    Login::begin(&mut w, "github", "").finish(&mut w, "", "");
    assert_eq!(
        w.sql(
            "SELECT agency FROM members WHERE email='updated@example.invalid'",
            json!([])
        ),
        json!([])
    );
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn multipart_models_and_workspace_limits() {
    let (mut w, owner, client) = Worker::start().seed_client();
    let key = &owner;
    let token = "c".repeat(64);
    w.sql(
        "INSERT INTO sessions VALUES(?,'a',unixepoch()+120)",
        json!([digest(&token)]),
    );
    let listing = |w: &mut Worker| {
        w.send(json!({"path":"/v1/hosting","method":"GET","headers":{"cookie":format!("__Host-channel={token}")}}))
    };
    let create = |w: &mut Worker, name: &str, size: u64, status: u16| {
        w.call(
            key,
            "POST",
            "hosting",
            json!({"filename":name,"bytes":size}),
            status,
        )
    };
    let part = |w: &mut Worker, path: &str, n: u8, raw: &str, status: u16| {
        let r=w.send(json!({"path":format!("/v1/{path}/parts/{n}"),"method":"PUT","headers":{"authorization":format!("Bearer {key}")},"raw":raw}));
        assert_eq!(r["status"], status, "{r}");
        serde_json::from_str::<Value>(r["text"].as_str().unwrap()).unwrap()
    };
    let finish = |w: &mut Worker, path: &str, parts: Value, status: u16| {
        w.call(
            key,
            "POST",
            &format!("{path}/complete"),
            json!({"parts":parts}),
            status,
        )
    };
    let object = |w: &mut Worker, id: &str| w.send(json!({"object":format!("a/{id}")}));
    let remove = |w: &mut Worker, path: &str| w.call(key, "DELETE", path, Value::Null, 200);
    let limit = 16u64 << 30;
    w.get(&client, "hosting", 403);
    create(&mut w, "../x.gguf", 4, 400);
    create(&mut w, "x.gguf", limit + 1, 400);
    let upload = create(&mut w, "tiny.GGUF", 8, 201);
    let id = upload["id"].as_str().unwrap();
    let path = &format!("hosting/{id}");
    let size = 8usize << 20;
    assert_eq!(upload["partSize"], size);
    let r = listing(&mut w);
    assert_eq!(r["status"], 200);
    assert_eq!(
        serde_json::from_str::<Value>(r["text"].as_str().unwrap()).unwrap()["models"][0]["state"],
        "uploading"
    );
    part(&mut w, path, 1, "GGUF", 400);
    part(&mut w, path, 2, "GGUFtest", 400);
    part(&mut w, path, 1, "BAD!test", 400);
    let uploaded = part(&mut w, path, 1, "GGUFtest", 200);
    assert_eq!(uploaded["partNumber"], 1);
    finish(&mut w, path, json!([]), 400);
    let mut wrong = uploaded.clone();
    wrong["partNumber"] = json!(2);
    finish(&mut w, path, json!([wrong]), 400);
    assert_eq!(
        finish(&mut w, path, json!([uploaded]), 200)["state"],
        "stored"
    );
    assert_eq!(
        w.call(key, "POST", &format!("{path}/complete"), json!({}), 200)["state"],
        "stored"
    );
    assert_eq!(object(&mut w, id)["digest"], digest("GGUFtest"));
    remove(&mut w, path);
    assert!(object(&mut w, id).is_null());
    let upload = create(&mut w, "split.gguf", size as u64 + 4, 201);
    let id = upload["id"].as_str().unwrap();
    let path = &format!("hosting/{id}");
    let bytes = format!("GGUF{}", "A".repeat(size - 4));
    let last = part(&mut w, path, 2, "tail", 200);
    let first = part(&mut w, path, 1, &bytes, 200);
    finish(&mut w, path, json!([last, first]), 400);
    finish(&mut w, path, json!([first, last]), 200);
    let stored = object(&mut w, id);
    assert_eq!(stored["size"], size + 4);
    assert_eq!(stored["digest"], digest(bytes + "tail"));
    remove(&mut w, path);
    let paths = [0, 1].map(|_| {
        format!(
            "hosting/{}",
            create(&mut w, "max.gguf", limit, 201)["id"]
                .as_str()
                .unwrap()
        )
    });
    create(&mut w, "overflow.gguf", 4, 409);
    for path in paths {
        remove(&mut w, &path);
    }
    assert_eq!(w.get(key, "hosting", 200)["models"], json!([]));
    w.sql(
        "DELETE FROM sessions WHERE digest=?",
        json!([digest(&token)]),
    );
    assert_eq!(listing(&mut w)["status"], 401);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn client_catalogue_and_support() {
    let (mut w, owner, client) = Worker::start().seed_client();
    let key = &owner;
    assert_eq!(w.get(key, "clients", 200)["clients"], json!(["demo"]));
    w.call(key, "POST", "clients", json!({"name":"demo"}), 409);
    let ticket = w.call(key, "POST", "support", json!({"message":"help"}), 201);
    let path = format!("support?id={}", ticket["id"].as_str().unwrap());
    assert_eq!(w.get(key, &path, 200)["ticket"]["message"], "help");
    w.get(&client, "support", 403);
    w.get(&client, "credits", 403);
    assert_eq!(
        w.get(&client, "models/user", 200)["data"][0]["id"],
        "gpt-5.4-mini"
    );
    assert_eq!(w.get(key, "models/count", 200)["data"]["count"], 3);
    assert_eq!(
        w.get(key, "models/count?output_modalities=all&limit=1", 200)["data"]["count"],
        4
    );
    assert_eq!(
        w.get(key, "models?sort=pricing-low-to-high&limit=1", 200)["data"][0]["owned_by"],
        "google"
    );
    assert_eq!(
        w.get(
            key,
            "models?provider=google&supported_parameters=tools",
            200
        )["data"],
        json!([])
    );
    assert_eq!(
        w.get(&client, "routers/user", 200)["data"][0]["models"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        w.get(key, "providers", 200)["data"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        w.get(key, "models/openai%2Fgpt-5.4-mini/endpoints", 200)["data"]["endpoints"][0]["tool_limits"]
            ["max_definition_bytes"],
        4096
    );
    assert_eq!(
        w.get(key, "model/openai/gpt-5.4-mini", 200)["data"]["id"],
        "openai/gpt-5.4-mini"
    );
    assert_eq!(
        w.get(key, "embeddings/models", 200)["data"][0]["limits"]["max_dimensions"],
        1536
    );
    assert_eq!(w.get(key, "endpoints/zdr", 200)["data"], json!([]));
    w.get(key, "models?strict=true&bad=1", 400);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn shared_auth_window() {
    let mut w = Worker::start();
    let attempt = |w: &mut Worker, action: &str| {
        w.send(json!({"method":"POST","path":format!("/auth/{action}"),"headers":{"Content-Type":"application/json"},"body":{}}))["status"].clone()
    };
    for i in 0..10 {
        assert_eq!(
            attempt(&mut w, if i % 2 == 0 { "login" } else { "signup" }),
            400
        );
    }
    assert_eq!(attempt(&mut w, "login"), 429);
    assert_eq!(attempt(&mut w, "logout"), 200);
    w.sql(
        "UPDATE auth_rate_limits SET window_started=unixepoch()-61",
        json!([]),
    );
    assert_eq!(attempt(&mut w, "signup"), 400);
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn chat_receipts_and_compatibility() {
    let (mut w, owner, client) = Worker::start().seed_client();
    let key = &client;
    let open = "gpt-5.4-mini";
    let messages = json!([{"role":"user","content":"test"}]);
    let chat = |model: &str| json!({"model":model,"messages":messages});
    let result = w.call(key, "POST", "chat/completions", chat(open), 200);
    assert_eq!(result["channel"]["micro_gbp"], 26);
    assert_eq!(w.get(&owner, "credits", 200)["available_micro_gbp"], 999974);
    assert_eq!(
        w.get(key, "statement?client=other", 200)["total_micro_gbp"],
        26
    );
    assert!(
        w.get(&owner, "statement?client=demo&format=csv", 200)
            .as_str()
            .unwrap()
            .contains("synthetic")
    );
    assert_eq!(
        w.get(&owner, "activity?group_by=provider", 200)["usage"][0]["serving_provider"],
        "openai"
    );
    assert!(
        w.get(&owner, "activity?format=csv", 200)
            .as_str()
            .unwrap()
            .contains("demo")
    );
    for cap in [Some(Value::Null), None, Some(json!(0)), Some(json!(-1))] {
        let mut data = json!({"client":"demo","days":1});
        if let Some(value) = cap {
            data["limit_micro_gbp"] = value;
        }
        let k = w.call(
            &owner,
            "POST",
            "keys",
            data.clone(),
            if data["limit_micro_gbp"] == -1 {
                400
            } else {
                201
            },
        );
        if data["limit_micro_gbp"] == 0 {
            w.call(
                k["key"].as_str().unwrap(),
                "POST",
                "chat/completions",
                chat(open),
                402,
            );
        }
    }
    for name in ["claude-haiku-4-5-20251001", "gemini-3.1-flash-lite"] {
        let reply = w.call(key, "POST", "chat/completions", chat(name), 200);
        assert_eq!(reply["choices"][0]["message"]["content"], "ok");
        assert!(reply["channel"]["micro_gbp"].as_u64().unwrap() > 0);
    }
    let mut vector = json!({"model":"text-embedding-3-small","input":"abc","dimensions":1,"encoding_format":"base64"});
    assert_eq!(
        w.call(key, "POST", "embeddings", vector.clone(), 200)["data"][0]["embedding"],
        "AACAPw=="
    );
    w.call(key, "POST", "chat/completions", vector.clone(), 400);
    let preview = w.call(key, "POST", "embeddings/preview", vector.clone(), 200);
    assert_eq!(preview["input_count"], 1);
    assert_eq!(preview["encoding_format"], "base64");
    vector["provider"] = json!({"zdr":true});
    w.call(key, "POST", "embeddings", vector, 400);
    let turn = w.call(
        key,
        "POST",
        "responses",
        json!({"model":open,"input":"hello","store":false}),
        200,
    );
    assert_eq!(turn["output"][0]["content"][0]["text"], "ok");
    assert_eq!(turn["usage"]["total_tokens"], 24);
    w.call(
        key,
        "POST",
        "responses",
        json!({"model":open,"input":[messages[0],turn["output"][0],messages[0]]}),
        200,
    );
    w.call(
        key,
        "POST",
        "responses",
        json!({"model":open,"input":"hello","store":true}),
        400,
    );
    let body = json!({"model":open,"messages":messages,"max_tokens":5});
    assert_eq!(
        w.call(&owner, "POST", "messages", body.clone(), 403)["error"]["type"],
        "permission_error"
    );
    let reply=w.send(json!({"method":"POST","path":"/v1/messages","headers":{"x-api-key":key,"content-type":"application/json"},"body":body}));
    assert_eq!(reply["status"], 200);
    assert_eq!(
        serde_json::from_str::<Value>(reply["text"].as_str().unwrap()).unwrap()["content"][0]["text"],
        "ok"
    );
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn preset_revisions_and_rankings() {
    let (mut w, owner, client) = Worker::start().seed_client();
    let key = &owner;
    let preset = |n| json!({"slug":"short","config":{"model":"gpt-5.4-mini","max_tokens":n}});
    w.call(&client, "POST", "presets", preset(8), 403);
    w.call(key, "POST", "presets", preset(8), 200);
    let path = "presets/short/revisions";
    let revision = w.get(key, path, 200)["data"][0]["id"].clone();
    w.call(key, "POST", "presets", preset(20), 200);
    w.call(
        key,
        "POST",
        "presets/short/restore",
        json!({"revision":revision}),
        200,
    );
    assert_eq!(w.get(key, "presets?slug=short", 200)["data"], preset(8));
    assert_eq!(w.get(key, path, 200)["data"].as_array().unwrap().len(), 3);
    let messages = json!([{"role":"user","content":"test"}]);
    w.call(
        &client,
        "POST",
        "chat/completions",
        json!({"model":"@preset/short","messages":messages}),
        200,
    );
    w.call(
        &client,
        "POST",
        "chat/completions",
        json!({"preset":"short","messages":messages,"max_tokens":9}),
        400,
    );
    w.call(
        &client,
        "POST",
        "chat/completions",
        json!({"preset":"missing","messages":messages}),
        404,
    );
    w.call(key, "DELETE", "presets?slug=short", Value::Null, 200);
    w.get(key, path, 404);
    w.sql("INSERT INTO openrouter_models(id,name,metadata,fetched_at) VALUES('a','one','{}','2026-01-01'),('b','two','{}','2026-01-01')",json!([]));
    w.sql("INSERT INTO openrouter_model_metrics(id,weekly_usage,observed_at) VALUES('a',7,'2026-01-03'),('b',10,'2026-01-02')",json!([]));
    let ranked = w.get(&client, "rankings", 200);
    let positions = ranked["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| json!([r["rank"], r["model"]]))
        .collect::<Vec<_>>();
    assert_eq!(json!(positions), json!([[1, "b"], [2, "a"]]));
    assert_eq!(ranked["as_of"], "2026-01-03");
    w.get(key, "rankings?window=7d&window=7d", 400);
    w.get("invalid", "rankings", 401);
}

fn post(key: &str, path: &str, body: Value) -> Value {
    json!({"method":"POST","path":format!("/v1/{path}"),"headers":{"authorization":format!("Bearer {key}"),"content-type":"application/json"},"body":body})
}
fn reply(r: &Value, status: u16) -> Value {
    assert_eq!(r["status"], status, "{r}");
    serde_json::from_str(r["text"].as_str().unwrap()).unwrap()
}
#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn concurrent_batch_scopes_and_cancel() {
    let (mut w, owner, client) = Worker::start().seed_client();
    let entry = |id: &str| json!({"custom_id":id,"body":{"model":"gpt-5.4-mini","messages":[{"role":"user","content":"test"}]}});
    let data = json!({"requests":[entry("one")]});
    w.call(&owner, "POST", "batches", data.clone(), 400);
    let submit = |key: &str, body: Value| {
        let mut request = post(key, "batches", body);
        request["headers"]["Idempotency-Key"] = json!("demo");
        request
    };
    let req = submit(&owner, data.clone());
    let responses = w.send(json!({"batch":[req,req]}));
    let left = reply(&responses[0], 201);
    let right = reply(&responses[1], 201);
    assert_eq!(left["id"], right["id"]);
    let job = reply(&w.send(submit(&client, data)), 201);
    assert_ne!(job["id"], left["id"]);
    reply(
        &w.send(submit(&client, json!({"requests":[entry("two")]}))),
        409,
    );
    reply(
        &w.send(submit(
            &client,
            json!({"requests":[entry("one"),entry("one")]}),
        )),
        400,
    );
    assert_eq!(
        w.get(&client, "batches", 200)["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        w.get(&owner, "batches", 200)["data"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    w.get(
        &client,
        &format!("batches/{}", left["id"].as_str().unwrap()),
        404,
    );
    let path = format!("batches/{}", job["id"].as_str().unwrap());
    w.get(&client, &format!("{path}/results"), 202);
    assert_eq!(
        w.call(&client, "POST", &format!("{path}/cancel"), json!({}), 200)["status"],
        "cancelled"
    );
    assert_eq!(w.get(&owner, &path, 200)["status"], "cancelled");
}

#[test]
#[ignore = "requires built Worker and local Miniflare"]
fn workspace_files_artifacts_and_destinations() {
    let (mut w, owner, client) = Worker::start().seed_client();
    let key = &owner;
    let upload = |name: &str| json!({"filename":name,"mime_type":"text/plain","content":"£"});
    w.call(&client, "POST", "files", upload("demo.txt"), 403);
    w.call(key, "POST", "files", upload("../bad"), 400);
    let file = w.call(key, "POST", "files", upload("demo.txt"), 201);
    assert_eq!(file["size_bytes"], 2);
    let path = &format!("files/{}", file["id"].as_str().unwrap());
    assert_eq!(w.get(key, path, 200)["content"], "£");
    assert_eq!(
        w.get(key, "files", 200)["data"].as_array().unwrap().len(),
        1
    );
    w.call(key, "DELETE", path, Value::Null, 204);
    w.get(key, path, 404);
    w.call(key, "POST", "containers", json!({"network":"public"}), 400);
    let container = w.call(key, "POST", "containers", json!({"network":"none"}), 201);
    assert_eq!(container["status"], "not_started");
    let dir = format!("containers/{}/files", container["id"].as_str().unwrap());
    let artifact = w.call(
        key,
        "POST",
        &dir,
        json!({"name":"out.txt","content":"result"}),
        201,
    );
    let item = &format!("{dir}/{}", artifact["id"].as_str().unwrap());
    assert_eq!(w.get(key, item, 200)["content"], "result");
    w.call(key, "DELETE", item, Value::Null, 200);
    w.get(key, item, 404);
    for (path, mut entry) in [
        (
            "private-endpoints",
            json!({"model":"one","name":"test","weight":20}),
        ),
        ("broadcasts/destinations", json!({"events":["credit.low"]})),
    ] {
        entry["url"] = json!("https://localhost/test");
        w.call(key, "POST", path, entry.clone(), 400);
        entry["url"] = json!("https://example.org/test");
        w.call(&client, "POST", path, entry.clone(), 403);
        let created = w.call(key, "POST", path, entry.clone(), 201);
        let item = &format!("{path}/{}", created["id"].as_str().unwrap());
        assert_eq!(w.get(key, item, 200)["url"], entry["url"]);
        assert_eq!(
            w.call(key, "PATCH", item, json!({"enabled":false}), 200)["enabled"],
            false
        );
        assert_eq!(w.get(key, path, 200)["data"][0]["enabled"], false);
        w.call(key, "DELETE", item, Value::Null, 200);
        w.get(key, item, 404);
    }
}
