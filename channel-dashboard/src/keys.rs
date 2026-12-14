use super::*;
use std::cell::RefCell;
thread_local! {
 static VERSION:Cell<u64>=const{Cell::new(0)};
 static KEYS:RefCell<Vec<V>>=const{RefCell::new(Vec::new())};
}
fn pence() -> i64 {
    (val("amount").parse::<f64>().unwrap_or_default() * 100.).round() as i64
}
fn price(p: i64) -> String {
    let fee = (p * 45 + 500) / 1000;
    format!(
        "Credits £{:.2} + 4.5% fee £{:.2} = £{:.2}",
        p as f64 / 100.,
        fee as f64 / 100.,
        (p + fee) as f64 / 100.
    )
}
pub fn load() {
    let version = VERSION.get() + 1;
    VERSION.set(version);
    KEYS.with_borrow_mut(Vec::clear);
    set("key-list", "");
    set("key-count", "Loading keys…");
    spawn_local(async move {
        let result = read("/v1/keys").await;
        if VERSION.get() != version {
            return;
        }
        match result {
            Ok(d) => {
                KEYS.replace(rows(&d["data"]).to_vec());
                render()
            }
            Err(e) => set("key-count", &e.message),
        }
    });
}
fn date(v: &V, empty: &str) -> String {
    if n(v) == 0 {
        return empty.into();
    }
    let opts = js_sys::JSON::parse(r#"{"dateStyle":"medium","timeStyle":"short"}"#).unwrap();
    Date::new(&((n(v) as f64) * 1000.).into())
        .to_locale_string("en-GB", &opts)
        .into()
}
pub fn state(key: &V, now: i64) -> &'static str {
    let expiry = n(&key["expires_at"]);
    if expiry != 0 && expiry <= now {
        "Expired"
    } else if key["disabled"] == true || n(&key["disabled"]) != 0 {
        "Disabled"
    } else {
        "Active"
    }
}
fn render() {
    let q = val("key-search").trim().to_lowercase();
    let filter = val("key-filter");
    set("key-list", "");
    KEYS.with_borrow(|items| {
        let mut count = 0;
        for key in items {
            let status = state(key, (Date::now() / 1000.) as i64);
            let id = s(&key["id"]);
            let suffix = id.get(id.len().saturating_sub(8)..).unwrap_or(id);
            let client = s(&key["client"]);
            if (!filter.is_empty() && status != filter)
                || (!client.to_lowercase().contains(&q) && !suffix.contains(&q))
            {
                continue;
            }
            count += 1;
            let cap = &key["limit_micro_gbp"];
            let r = row(
                "key-list",
                &[
                    client.into(),
                    status.into(),
                    date(&key["expires_at"], "No expiry"),
                    date(&key["last_seen"], "Never"),
                    if cap.is_null() {
                        "No limit".into()
                    } else {
                        gbp(n(cap))
                    },
                    String::new(),
                ],
            );
            let cells = children(&r, "td");
            append(&cells[0], &[&el("code", suffix)]);
            attr(&cells[1], "data-state", status);
            if status == "Expired" {
                cells[5].set_text_content(Some("—"));
                continue;
            }
            let disable = status == "Active";
            let action = if disable { "Disable" } else { "Enable" };
            let toggle = el("button", action);
            let msg = format!("{action} the key for {client} ({suffix})?");
            let path = format!("/v1/keys/{}", enc(id));
            on(&toggle, "click", move |e| {
                if !win().confirm_with_message(&msg).unwrap_or(false) {
                    return;
                }
                let b: Element = e.current_target().unwrap().unchecked_into();
                flag(&b, "disabled", true);
                let path = path.clone();
                spawn_local(async move {
                    match post(&path, json!({"disabled":disable})).await {
                        Ok(_) => load(),
                        Err(e) => {
                            set("key-count", &e.message);
                            flag(&b, "disabled", false)
                        }
                    }
                });
            });
            append(&cells[5], &[&toggle])
        }
        let t = match count {
            0 if items.is_empty() => "No API keys yet.".into(),
            0 => "No matching keys.".into(),
            1 => "1 key".into(),
            n => format!("{n} keys"),
        };
        set("key-count", &t)
    })
}
pub fn start() {
    set("quote", &price(pence()));
    listen("amount", "input", |_| set("quote", &price(pence())));
    action("buy", "submit", || async {
        let d = post("/v1/checkout", json!({"credit_pence":pence()})).await?;
        win().location().assign(s(&d["url"]))?;
        Ok(())
    });
    action("create", "submit", || async {
        let name = val("name").trim().to_owned();
        let existing = all("#keyClients option")
            .iter()
            .any(|o| prop(o, "value") == name);
        let d = if existing {
            post("/v1/keys", json!({"client":name})).await?
        } else {
            post("/v1/clients", json!({"name":name})).await?
        };
        let key = s(&d["key"]);
        set(
            "issued",
            &format!("Save this client key now. It is shown once.\n{key}"),
        );
        put("clientKey", key);
        put("key-search", "");
        put("key-filter", "");
        load();
        playground::clients(s(&d["client"])).await?;
        playground::statement().await
    });
    listen("key-search", "input", |_| render());
    listen("key-filter", "change", |_| render());
    for b in all(".key-cta") {
        on(&b, "click", |_| {
            flag(&get("key-create"), "open", true);
            let _ = get("name").unchecked_into::<HtmlElement>().focus();
        })
    }
}
#[test]
fn key_states_and_rounding() {
    assert_eq!(
        state(&json!({"expires_at":20,"disabled":true}), 20),
        "Expired"
    );
    assert_eq!(state(&json!({"disabled":1}), 20), "Disabled");
    assert_eq!(state(&json!({"disabled":false}), 20), "Active");
    assert_eq!(price(100), "Credits £1.00 + 4.5% fee £0.05 = £1.05");
}
