//! Node-hosted Miniflare adapter for local Worker tests.
use js_sys::{Array, Function, JSON, Object, Promise, Reflect, Uint8Array};
use serde_json::{Value as V, json};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, future_to_promise, spawn_local};
mod upstream;
type J = JsValue;
type Result<T = J> = std::result::Result<T, J>;
#[wasm_bindgen]
extern "C" {
    fn require(name: &str) -> J;
    #[wasm_bindgen(js_namespace=console)]
    fn log(line: &str);
    #[wasm_bindgen(js_namespace=console)]
    fn error(value: &J);
    #[wasm_bindgen(js_namespace=process)]
    fn exit(code: i32);
}
fn get(obj: &J, key: &str) -> J {
    Reflect::get(obj, &key.into()).unwrap()
}
fn set(obj: &J, key: &str, value: J) {
    Reflect::set(obj, &key.into(), &value).unwrap();
}
fn global(key: &str) -> J {
    get(&js_sys::global(), key)
}
fn js(v: &V) -> J {
    JSON::parse(&v.to_string()).unwrap()
}
fn val(v: &J) -> V {
    serde_json::from_str(&JSON::stringify(v).unwrap().as_string().unwrap()).unwrap()
}
fn call(obj: &J, key: &str, args: &[J]) -> Result {
    let f: Function = get(obj, key).dyn_into()?;
    f.apply(obj, &args.iter().collect::<Array>())
}
fn new(f: J, args: &[J]) -> Result {
    Reflect::construct(&f.dyn_into::<Function>()?, &args.iter().collect::<Array>())
}
async fn wait(v: J) -> Result {
    JsFuture::from(Promise::resolve(&v)).await
}
async fn run(obj: &J, key: &str, args: &[J]) -> Result {
    wait(call(obj, key, args)?).await
}
fn hash(bytes: J, format: &str) -> Result {
    let hash = call(&require("node:crypto"), "createHash", &["sha256".into()])?;
    call(&hash, "update", &[bytes])?;
    call(&hash, "digest", &[format.into()])
}
fn query(url: &str, key: &str) -> Result {
    let url = new(global("URL"), &[url.into()])?;
    call(&get(&url, "searchParams"), "get", &[key.into()])
}
#[derive(Default)]
struct State {
    sandbox: bool,
    oauth: V,
    challenge: J,
    orders: V,
    payments: u32,
    calls: Vec<String>,
    requests: Vec<V>,
    script: Option<std::collections::VecDeque<V>>,
    provider: V,
    seq: u32,
    paused: bool,
    pending: Option<(J, String)>,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(f)
}

fn setup() -> Result {
    let process = global("process");
    let args = val(&get(&process, "argv"));
    let flag = |s: &str| args.as_array().unwrap().iter().any(|a| a == s);
    let module = get(&get(&process, "env"), "CHANNEL_MINIFLARE")
        .as_string()
        .unwrap_or_else(|| "miniflare".into());
    let lib = require(&module);
    let dir = if flag("--ledger-bench") {
        "build-bench"
    } else {
        "build"
    };
    let mut bindings = json!({"CHANNEL_APP_ORIGIN":"https://local.test","GITHUB_CLIENT_ID":"github-id","GITHUB_CLIENT_SECRET":"github-secret","GOOGLE_CLIENT_ID":"google-id","GOOGLE_CLIENT_SECRET":"google-secret","REVOLUT_SECRET":"test","CHANNEL_LIVE_PROVIDERS":"enabled"});
    for k in ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GEMINI_API_KEY"] {
        if flag("--sandbox") && !flag(k) || flag("--two-providers") && k == "ANTHROPIC_API_KEY" {
            continue;
        }
        bindings[k] = json!("mock");
    }
    if flag("--sandbox") {
        bindings["REVOLUT_MODE"] = json!("sandbox");
    }
    if flag("--ledger-bench") {
        bindings["BENCH_KEY"] = json!("fixture-only");
    }
    if flag("--flash35") {
        bindings["GEMINI_FLASH_LITE_35_ENABLED"] = json!("true");
    }
    state(|s| {
        s.sandbox = flag("--sandbox");
        s.oauth = json!({"email":"OAuth@Example.invalid","verified":true});
        s.orders = json!({});
    });
    let options = js(
        &json!({"workers":[{"name":"test","modules":[{"type":"ESModule","path":format!("rust-gateway/{dir}/index.js")},{"type":"CompiledWasm","path":format!("rust-gateway/{dir}/index_bg.wasm")}],"compatibilityDate":"2025-09-01","r2Buckets":["MODEL_FILES"],"d1Databases":["DB"],"bindings":bindings}]}),
    );
    let handler =
        Closure::<dyn FnMut(J) -> Promise>::new(|req| future_to_promise(upstream::respond(req)));
    set(
        &get(&get(&options, "workers"), "0"),
        "outboundService",
        handler.into_js_value(),
    );
    let options = call(&lib, "convertV4MiniflareOptions", &[options])?;
    new(get(&lib, "Miniflare"), &[options])
}
async fn migrate(db: &J) -> Result<()> {
    let fs = require("node:fs");
    let mut names: Vec<String> =
        serde_json::from_value(val(&call(&fs, "readdirSync", &["migrations".into()])?)).unwrap();
    names.sort();
    let pattern = js_sys::RegExp::new(
        r"CREATE TRIGGER[\s\S]*?^END;|(?:PRAGMA|CREATE|ALTER|DROP|INSERT|UPDATE)[\s\S]*?;",
        "gm",
    );
    for name in names.into_iter().filter(|n| n.ends_with(".sql")) {
        let src = call(
            &fs,
            "readFileSync",
            &[format!("migrations/{name}").into(), "utf8".into()],
        )?
        .as_string()
        .unwrap();
        let sql = src
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        while let Some(part) = pattern.exec(&sql) {
            let stmt = call(db, "prepare", &[part.get(0).into()])?;
            run(&stmt, "run", &[]).await?;
        }
    }
    Ok(())
}

async fn dispatch(mf: &J, m: &V) -> Result {
    let opts = js(&json!({"redirect":"manual"}));
    for field in ["method", "headers"] {
        if let Some(value) = m.get(field) {
            set(&opts, field, js(value));
        }
    }
    if let Some(raw) = m.get("raw") {
        set(&opts, "body", call(&global("Buffer"), "from", &[js(raw)])?);
    } else if let Some(body) = m.get("body") {
        set(&opts, "body", body.to_string().into());
    }
    run(
        mf,
        "dispatchFetch",
        &[
            format!("https://local.test{}", m["path"].as_str().unwrap()).into(),
            opts,
        ],
    )
    .await
}

async fn handle(mf: &J, db: &J, m: V) -> Result<V> {
    if let Some(sql) = m.get("sql") {
        let stmt = call(db, "prepare", &[js(sql)])?;
        let args = m["args"]
            .as_array()
            .map(|v| v.iter().map(js).collect::<Vec<_>>())
            .unwrap_or_default();
        let result = async {
            let stmt = if args.is_empty() {
                stmt
            } else {
                call(&stmt, "bind", &args)?
            };
            run(&stmt, "all", &[]).await
        }
        .await;
        return match result {
            Ok(rows) => Ok(val(&get(&rows, "results"))),
            Err(e) if m["captureError"] == true => Ok(val(&call(&e, "toString", &[])?)),
            Err(e) => Err(e),
        };
    }
    if let Some(key) = m.get("object") {
        let bucket = run(mf, "getR2Bucket", &["MODEL_FILES".into()]).await?;
        let item = run(&bucket, "get", &[js(key)]).await?;
        if item.is_null() {
            return Ok(V::Null);
        }
        let bytes = Uint8Array::new(&run(&item, "arrayBuffer", &[]).await?);
        return Ok(
            json!({"size":val(&get(&item,"size")),"digest":val(&hash(bytes.into(),"hex")?)}),
        );
    }
    if let Some(count) = m["ticks"].as_u64() {
        let service = run(mf, "getWorker", &["test".into()]).await?;
        let tasks = Array::new();
        for _ in 0..count {
            tasks.push(&call(
                &service,
                "scheduled",
                &[js(
                    &json!({"cron":"* * * * *","scheduledTime":js_sys::Date::now()}),
                )],
            )?);
        }
        wait(Promise::all(&tasks).into()).await?;
        return Ok(json!({"payments":state(|s|s.payments)}));
    }
    if let Some(batch) = m["batch"].as_array() {
        let tasks = Array::new();
        for req in batch.iter() {
            let worker = mf.clone();
            let req = req.clone();
            tasks.push(&future_to_promise(async move{
 let start=js_sys::Date::now();
 let r=dispatch(&worker,&req).await?;
 let text=run(&r,"text",&[]).await?;
 Ok(js(&json!({"status":val(&get(&r,"status")),"text":val(&text),"elapsed":js_sys::Date::now()-start})))
 }));
        }
        return Ok(val(&wait(Promise::all(&tasks).into()).await?));
    }
    if let Some(order) = m["order"].as_str() {
        return Ok(state(|s| {
            let o = &mut s.orders[order];
            if let Some(p) = m["patch"].as_object() {
                o.as_object_mut().unwrap().extend(p.clone());
            }
            o.clone()
        }));
    }
    if let Some(script) = m.get("script") {
        return Ok(state(|s| {
            let remaining = s.script.as_ref().map_or(0, |q| q.len());
            s.script = script.as_array().map(|v| v.clone().into());
            json!({"requests":std::mem::take(&mut s.requests),"remaining":remaining})
        }));
    }
    if m.get("provider").is_some() || m.get("oauth").is_some() {
        return Ok(state(|s| {
            if let Some(o) = m.get("oauth") {
                s.oauth = o.clone()
            } else {
                s.provider = m["provider"].clone()
            }
            json!(std::mem::take(&mut s.calls))
        }));
    }
    http(mf, &m).await
}

thread_local! {static READER:RefCell<Option<(J,J)>>=const{RefCell::new(None)};}
async fn read(reader: &J, first: bool) -> Result<String> {
    let mut bytes = Vec::new();
    loop {
        let chunk = run(reader, "read", &[]).await?;
        if get(&chunk, "done").is_truthy() {
            break;
        }
        bytes.extend(Uint8Array::new(&get(&chunk, "value")).to_vec());
        if first && bytes.windows(2).any(|b| b == b"\n\n") {
            break;
        }
    }
    Ok(String::from_utf8(bytes).unwrap())
}
async fn http(mf: &J, m: &V) -> Result<V> {
    let stream = m["stream"].as_str().unwrap_or("");
    if matches!(stream, "finish" | "cancel") {
        let (reader, timer) = READER.with_borrow_mut(Option::take).unwrap();
        let cancel = if stream == "cancel" {
            Some(call(&reader, "cancel", &[])?)
        } else {
            None
        };
        let (controller, tail) = state(|s| {
            s.paused = false;
            s.pending.take().unwrap()
        });
        call(
            &controller,
            "enqueue",
            &[Uint8Array::from(tail.as_bytes()).into()],
        )?;
        call(&controller, "close", &[])?;
        let text = if let Some(cancel) = cancel {
            wait(cancel).await?;
            String::new()
        } else {
            read(&reader, false).await?
        };
        call(&js_sys::global(), "clearTimeout", &[timer])?;
        return Ok(json!(text));
    }
    let timer = if stream == "open" {
        state(|s| s.paused = true);
        let timeout = Closure::once_into_js(|| {
            error(&"Stream fixture timed out".into());
            exit(1)
        });
        call(&js_sys::global(), "setTimeout", &[timeout, 5000.into()])?
    } else {
        J::UNDEFINED
    };
    let r = dispatch(mf, m).await?;
    let h = get(&r, "headers");
    let headers = Object::from_entries(&h)?;
    let mut out = json!({"headers":val(&headers),"status":val(&get(&r,"status"))});
    // Iterating Headers can collapse multiple Set-Cookie values to the last one.
    if let Some(cookies) = call(&h, "get", &["set-cookie".into()])?.as_string() {
        out["headers"]["set-cookie"] = json!(cookies);
    }
    let path = m["path"].as_str().unwrap();
    if path.starts_with("/auth/oauth/") && path.ends_with("/start") && out["status"] == 303 {
        let c = query(
            out["headers"]["location"].as_str().unwrap(),
            "code_challenge",
        )?;
        state(|s| s.challenge = c);
    }
    match stream {
        "cancelImmediately" => {
            run(&get(&r, "body"), "cancel", &[]).await?;
        }
        "open" => {
            let reader = call(&get(&r, "body"), "getReader", &[])?;
            out["text"] = json!(read(&reader, true).await?);
            READER.with_borrow_mut(|slot| *slot = Some((reader, timer)));
        }
        _ => {
            out["text"] = val(&run(&r, "text", &[]).await?);
        }
    }
    Ok(out)
}
async fn serve(mf: &J) -> Result<()> {
    let db = run(mf, "getD1Database", &["DB".into()]).await?;
    migrate(&db).await?;
    let opts = Object::new();
    set(&opts, "input", get(&global("process"), "stdin"));
    let lines = call(&require("node:readline"), "createInterface", &[opts.into()])?;
    let iter: Function = Reflect::get(&lines, &js_sys::Symbol::async_iterator())?.dyn_into()?;
    let iter = iter.call0(&lines)?;
    loop {
        let next = run(&iter, "next", &[]).await?;
        if get(&next, "done").is_truthy() {
            break;
        }
        let line = get(&next, "value").as_string().unwrap();
        let m = serde_json::from_str(&line).unwrap();
        log(&handle(mf, &db, m).await?.to_string());
    }
    Ok(())
}
#[wasm_bindgen(start)]
pub fn start() {
    spawn_local(async {
        let result: Result<()> = async {
            let mf = setup()?;
            let result = serve(&mf).await;
            run(&mf, "dispose", &[]).await?;
            result
        }
        .await;
        if let Err(e) = result {
            error(&e);
            exit(1);
        }
    });
}
