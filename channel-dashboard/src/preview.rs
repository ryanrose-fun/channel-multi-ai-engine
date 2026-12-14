use super::*;
use web_sys::Storage;
fn store() -> Result<Storage> {
    win()
        .session_storage()?
        .ok_or_else(|| Failure::new("Session storage is unavailable"))
}
fn agency() -> Result<String> {
    Ok(store()?.get_item("channelAgency")?.unwrap_or_default())
}
fn clients() -> Result<Vec<V>> {
    Ok(
        serde_json::from_str(&store()?.get_item("channelClients")?.unwrap_or_default())
            .unwrap_or_default(),
    )
}
fn pounds(micro: i64) -> String {
    let p = (micro.unsigned_abs() + 5000) / 10000;
    let whole = (p / 100).to_string();
    let mut out = String::from(if micro < 0 { "-£" } else { "£" });
    for (i, c) in whole.chars().enumerate() {
        if i != 0 && (whole.len() - i) % 3 == 0 {
            out.push(',')
        }
        out.push(c)
    }
    format!("{out}.{:02}", p % 100)
}
async fn refresh() -> Result<()> {
    let d = api("/statement", &agency()?, None).await?;
    set(
        "period",
        &format!("{} · GBP · Synthetic billing", s(&d["month"])),
    );
    set("balance", &pounds(n(&d["wallet"]["available"])));
    set("rows", "");
    for c in rows(&d["clients"]) {
        let usage = n(&c["usage"]);
        let fee = n(&c["feePence"]) * 10000;
        row(
            "rows",
            &[
                label(&c["client"]),
                label(&c["requests"]),
                pounds(usage),
                pounds(fee),
                pounds(usage + fee),
            ],
        );
    }
    if rows(&d["clients"]).is_empty() {
        row("rows", &["No clients yet".into()]);
    }
    let receipts = rows(&d["receipts"])
        .iter()
        .map(|r| {
            format!(
                "{} UTC · Credits {} + fee {} = {}",
                s(&r["recorded_at"]),
                pounds(n(&r["credit_pence"]) * 10000),
                pounds(n(&r["fee_pence"]) * 10000),
                pounds(n(&r["paid_pence"]) * 10000)
            )
        })
        .collect::<Vec<_>>()
        .join(" | ");
    set(
        "receipts",
        if receipts.is_empty() {
            "No top-ups yet"
        } else {
            &receipts
        },
    );
    let prev = val("client");
    set("client", "");
    let saved = clients()?;
    for k in &saved {
        let name = s(&k["client"]);
        option("client", name, name)
    }
    if saved.iter().any(|k| k["client"] == prev) {
        put("client", &prev)
    }
    Ok(())
}
pub fn start() {
    report(async {
        if agency()?.is_empty() {
            let key = api("/session", "", Some(json!({}))).await?;
            store()?.set_item("channelAgency", s(&key["key"]))?;
        }
        refresh().await
    });
    action("fund", "click", || async {
        let storage = store()?;
        let id = match storage.get_item("pendingTopup")? {
            Some(t) => t,
            None => {
                let t = win().crypto()?.random_uuid();
                storage.set_item("pendingTopup", &t)?;
                t
            }
        };
        api("/demo/topup", &agency()?, Some(json!({"id":id}))).await?;
        storage.remove_item("pendingTopup")?;
        refresh().await
    });
    action("create", "submit", || async {
        let d = api(
            "/clients",
            &agency()?,
            Some(json!({"name":val("preview-name")})),
        )
        .await?;
        let mut keys = clients()?;
        keys.push(d.clone());
        store()?.set_item("channelClients", &json!(keys).to_string())?;
        set("issued", "");
        append(&get("issued"), &[&el("code", s(&d["key"]))]);
        refresh().await
    });
    action("chat", "submit", || async {
        let name = val("client");
        let d = clients()?
            .into_iter()
            .find(|k| k["client"] == name)
            .ok_or_else(|| Failure::new("Create a client key first"))?;
        let answer=api("/v1/chat/completions",s(&d["key"]),Some(json!({"model":"channel/demo","messages":[{"role":"user","content":val("preview-message")}]}))).await?;
        set("answer", s(&answer["choices"][0]["message"]["content"]));
        refresh().await
    });
}
#[test]
fn rounds_to_pence() {
    assert_eq!(pounds(1_500_005_000), "£1,500.01");
    assert_eq!(pounds(4999), "£0.00")
}
