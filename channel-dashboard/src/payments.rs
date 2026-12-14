use super::*;
use js_sys::{Function, Object, Promise};
use std::cell::RefCell;
const AUTO: &str = "/v1/auto-topup";
thread_local! {static SDK:RefCell<Option<(String,Function)>>=const{RefCell::new(None)};}
fn pennies(id: &str) -> i64 {
    (val(id).parse::<f64>().unwrap_or_default() * 100.).round() as i64
}
fn quote() {
    let p = pennies("auto-amount");
    set(
        "auto-charge",
        &format!(
            "Each charge including the 4.5% fee: £{:.2}",
            (p + (p * 45 + 500) / 1000) as f64 / 100.
        ),
    )
}
async fn refresh() -> Result<()> {
    let t = read(AUTO).await?;
    let available = t["available"] == true;
    let enabled = t["enabled"] == true;
    let card = s(&t["card"]);
    flag(&get("auto-controls"), "disabled", !available);
    flag(&get("auto-enable"), "disabled", card.is_empty());
    hidden("auto-disable", !enabled);
    for k in ["threshold", "amount"] {
        put(&format!("auto-{k}"), &(n(&t[k]) as f64 / 100.).to_string())
    }
    quote();
    let mut info = if card.is_empty() {
        "No saved card".into()
    } else {
        format!("Saved card · {card}")
    };
    info.push_str(if enabled { " · On" } else { " · Off" });
    if !s(&t["status"]).is_empty() {
        info.push_str(" · ");
        info.push_str(s(&t["status"]))
    }
    set(
        "auto-info",
        if available {
            &info
        } else {
            "Card payments are awaiting merchant activation."
        },
    );
    Ok(())
}
pub async fn credits() -> Result<()> {
    refresh().await?;
    let d = read("/v1/transactions").await?;
    set("transactions", "");
    for t in rows(&d["transactions"]) {
        append(
            &get("transactions"),
            &[&el(
                "p",
                &format!(
                    "{} UTC · £{:.2} credit · £{:.2} paid",
                    s(&t["recorded_at"]),
                    n(&t["credit_pence"]) as f64 / 100.,
                    n(&t["paid_pence"]) as f64 / 100.
                ),
            )],
        )
    }
    if rows(&d["transactions"]).is_empty() {
        set("transactions", "No payments yet.")
    }
    Ok(())
}
fn merchant(mode: &str) -> Option<&'static str> {
    match mode {
        "prod" | "" => Some("https://merchant.revolut.com"),
        "sandbox" => Some("https://sandbox-merchant.revolut.com"),
        "dev" => Some("https://merchant.revolut.codes"),
        _ => None,
    }
}
async fn script(url: &str, id: &str) -> Result<()> {
    let e = el("script", "");
    attr(&e, "id", id);
    attr(&e, "src", url);
    flag(&e, "async", true);
    let ready = Promise::new(&mut |resolve, reject| {
        Reflect::set(&e, &"onload".into(), &resolve).unwrap();
        Reflect::set(&e, &"onerror".into(), &reject).unwrap();
    });
    append(&get_body(), &[&e]);
    let result = JsFuture::from(ready).await;
    e.remove();
    result
        .map(|_| ())
        .map_err(|_| Failure::new("Checkout script failed to load."))
}
async fn checkout(mode: &str) -> Result<Function> {
    let host = merchant(mode).ok_or_else(|| Failure::new("Unknown checkout environment"))?;
    if let Some((h, f)) = SDK.with_borrow(Clone::clone)
        && h == host
    {
        return Ok(f);
    }
    let mut url = format!("{host}/embed.js");
    if script(
        &format!("{host}/version.js?version={}", Date::now()),
        "revolut-pay-version",
    )
    .await
    .is_ok()
    {
        let k = "__REV_PAY_VERSION__".into();
        if let Some(v) = Reflect::get(&win(), &k)?
            .as_string()
            .filter(|s| !s.is_empty())
        {
            url.push_str(&format!("?version={}", enc(&v)))
        }
        let _ = Reflect::delete_property(&win(), &k);
    }
    script(&url, "revolut-checkout").await?;
    let key = "RevolutCheckout".into();
    let f = Reflect::get(&win(), &key)?
        .dyn_into::<Function>()
        .map_err(|_| Failure::new("Checkout unavailable"))?;
    let _ = Reflect::delete_property(&win(), &key);
    SDK.replace(Some((host.into(), f.clone())));
    Ok(f)
}
async fn card() -> Result<()> {
    let key = val("agencyKey");
    let setup = api(AUTO, &key, Some(json!({"action":"setup"}))).await?;
    let sdk = checkout(s(&setup["mode"])).await?;
    let obj = JsFuture::from(Promise::resolve(
        &sdk.call1(&JsValue::UNDEFINED, &s(&setup["token"]).into())?,
    ))
    .await?;
    let popup = Reflect::get(&obj, &"payWithPopup".into())?.dyn_into::<Function>()?;
    let options = Object::new();
    let done = Promise::new(&mut |resolve, reject| {
        Reflect::set(&options, &"onSuccess".into(), &resolve).unwrap();
        Reflect::set(&options, &"onError".into(), &reject).unwrap();
        let cancel = reject.bind1(
            &JsValue::UNDEFINED,
            &js_sys::Error::new("Card setup cancelled"),
        );
        Reflect::set(&options, &"onCancel".into(), &cancel).unwrap();
    });
    Reflect::set(&options, &"savePaymentMethodFor".into(), &"merchant".into())?;
    popup.call1(&obj, &options)?;
    JsFuture::from(done).await?;
    api(AUTO, &key, Some(json!({"action":"confirm"}))).await?;
    refresh().await
}
pub fn start() {
    listen("auto-amount", "input", |_| quote());
    action("save-card", "click", card);
    action("auto-form", "submit", || async {
        post(AUTO,json!({"action":"enable","threshold":pennies("auto-threshold"),"amount":pennies("auto-amount")})).await?;
        refresh().await
    });
    action("auto-disable", "click", || async {
        post(AUTO, json!({"action":"disable"})).await?;
        refresh().await
    });
}
#[test]
fn checkout_hosts() {
    assert_eq!(
        merchant("sandbox"),
        Some("https://sandbox-merchant.revolut.com")
    );
    assert!(merchant("https://example.com").is_none());
}
