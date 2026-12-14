use super::*;
const WS: &str = "/v1/account/workspaces";
const IP: &str = "/v1/security/ips";
const PRIV: &str = "/v1/account/privacy";
pub async fn load(id: &str) -> Result<()> {
    match id {
        "security" => {
            let (rules, keys) = futures_util::try_join!(read(IP), read("/v1/keys"))?;
            put(
                "allowed-ips",
                &rows(&rules["addresses"])
                    .iter()
                    .map(s)
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            safety(rows(&keys["data"]));
            return Ok(());
        }
        "credits" => return payments::credits().await,
        _ => {}
    }
    let external = !val("agencyKey").is_empty();
    hidden("new-workspace", external);
    if external {
        set(
            "workspace-list",
            "Sign in with your account to manage workspaces.",
        );
        return Ok(());
    }
    let d = read(WS).await?;
    if id == "settings" {
        profile().await?
    }
    let items = rows(&d["workspaces"]);
    set(
        "profile-email",
        items
            .iter()
            .map(|w| s(&w["email"]))
            .find(|v| !v.is_empty())
            .unwrap_or_default(),
    );
    set("profile-summary", "");
    set("workspace-list", "");
    for w in items {
        let current = w["agency"] == d["selected"];
        let name = s(&w["name"]);
        let spend = gbp(n(&w["spend"]));
        let keys = n(&w["keys"]);
        if current {
            set(
                "profile-summary",
                &format!("{name} · {spend} lifetime spend · {keys} active client keys"),
            )
        }
        let a = el("article", "");
        let b = el(
            "button",
            if current {
                "Current workspace"
            } else {
                "Open workspace"
            },
        );
        flag(&b, "disabled", current);
        let agency = w["agency"].clone();
        on(&b, "click", move |_| {
            let body = json!({"agency":agency});
            report(async move {
                api(WS, "", Some(body)).await?;
                win().location().replace("/workspace")?;
                Ok(())
            })
        });
        append(
            &a,
            &[
                &el("strong", name),
                &el("p", &format!("{keys} keys · {spend} spent")),
                &b,
            ],
        );
        append(&get("workspace-list"), &[&a])
    }
    Ok(())
}
fn safety(items: &[V]) {
    let now = (Date::now() / 1000.) as i64;
    let (mut count, mut unlimited, mut idle) = (0, 0, 0);
    set("key-safety", "");
    for k in items {
        let active = keys::state(k, now) == "Active";
        let expiry = n(&k["expires_at"]);
        let last = n(&k["last_seen"]);
        let id = s(&k["id"]);
        let name = s(&k["client"]);
        let title = el(
            "strong",
            &format!(
                "{name} · {}",
                id.get(id.len().saturating_sub(8)..).unwrap_or(id)
            ),
        );
        let day = |t: i64| {
            String::from(
                Date::new(&(t as f64 * 1000.).into())
                    .to_locale_date_string("en-GB", &JsValue::UNDEFINED),
            )
        };
        let expires = if expiry == 0 {
            "No expiry".into()
        } else {
            format!("Expiry {}", day(expiry))
        };
        let seen = if last == 0 {
            "No recorded use".into()
        } else {
            format!("Last authenticated {}", day(last))
        };
        let a = el("article", "");
        append(&a, &[&title, &el("p", &format!("{expires} · {seen}"))]);
        if active {
            count += 1;
            if expiry == 0 {
                unlimited += 1
            }
            if last > 0 && last < now - 90 * 86400 {
                idle += 1
            }
            let days = el("input", "");
            for (k, v) in [
                ("type", "number"),
                ("min", "1"),
                ("max", "365"),
                ("value", "30"),
            ] {
                attr(&days, k, v)
            }
            attr(
                &days,
                "aria-label",
                &format!("Days until expiry for {name}"),
            );
            let b = el("button", "Set expiry");
            let path = format!("/v1/keys/{}", enc(id));
            append(&a, &[&days, &b]);
            on(&b, "click", move |_| {
                let path = path.clone();
                let value = prop(&days, "value").parse::<u16>().unwrap_or_default();
                report(async move {
                    post(&path, json!({"days":value})).await?;
                    load("security").await
                })
            });
        }
        append(&get("key-safety"), &[&a])
    }
    set(
        "security-keys",
        &format!("{count} active · {unlimited} without expiry · {idle} idle over 90 days"),
    )
}
pub async fn logs() -> Result<()> {
    let d = read(&format!("/v1/logs?days={}", enc(&val("log-days")))).await?;
    set("request-log", "");
    for v in rows(&d["logs"]) {
        row(
            "request-log",
            &[
                "recorded_at",
                "client",
                "model",
                "app",
                "input_tokens",
                "output_tokens",
                "actual",
                "status",
            ]
            .map(|k| {
                if k == "actual" && !v[k].is_null() {
                    gbp(n(&v[k]))
                } else {
                    label(&v[k])
                }
            }),
        );
    }
    if rows(&d["logs"]).is_empty() {
        attr(
            &children(
                &row("request-log", &["No requests in this period.".into()]),
                "td",
            )[0],
            "colspan",
            "8",
        )
    }
    Ok(())
}
pub async fn privacy() -> Result<()> {
    hidden("account-privacy", true);
    if !val("agencyKey").is_empty() {
        return Ok(());
    }
    let d = read(PRIV).await?;
    get("global-zdr")
        .unchecked_into::<HtmlInputElement>()
        .set_checked(d["zdr"] == true);
    for e in all("[data-block]") {
        let k = e.get_attribute("data-block").unwrap();
        e.unchecked_into::<HtmlInputElement>()
            .set_checked(rows(&d["blocked"]).iter().any(|v| v == &k))
    }
    hidden("account-privacy", false);
    Ok(())
}
async fn profile() -> Result<()> {
    let days = val("profile-days")
        .parse::<usize>()
        .unwrap_or(30)
        .clamp(1, 365);
    let d = read("/v1/activity?days=365").await?;
    let metric = val("profile-metric");
    let dates = activity::dates(365);
    let cutoff = &dates[365 - days];
    let mut totals = std::collections::HashMap::<&str, i64>::new();
    let mut models: Vec<(&str, i64)> = vec![];
    for r in rows(&d["usage"]) {
        let day = s(&r["day"]);
        let model = s(&r["model"]);
        let v = if metric == "tokens" {
            n(&r["input"]) + n(&r["output"])
        } else {
            n(&r[&metric])
        };
        *totals.entry(day).or_default() += v;
        if day >= cutoff.as_str() {
            if let Some(pair) = models.iter_mut().find(|p| p.0 == model) {
                pair.1 += v
            } else {
                models.push((model, v))
            }
        }
    }
    let max = totals.values().copied().max().unwrap_or(1).max(1) as f64;
    let show = |v| {
        if metric == "spend" {
            gbp(v)
        } else {
            format!("{v} {metric}")
        }
    };
    set("profile-chart", "");
    set("profile-calendar", "");
    set("profile-models", "");
    for day in &dates {
        let v = totals.get(day.as_str()).copied().unwrap_or_default();
        let ratio = v as f64 / max;
        let title = format!("{day} · {}", show(v));
        if day >= cutoff {
            let bar = el("span", "");
            attr(&bar, "title", &title);
            attr(&bar, "aria-label", &title);
            attr(
                &bar,
                "style",
                &format!("height:{}%", (100. * ratio).max(2.)),
            );
            append(&get("profile-chart"), &[&bar])
        }
        let cell = el("span", "");
        attr(&cell, "title", &title);
        attr(
            &cell,
            "style",
            &format!("opacity:{}", if v == 0 { 0.09 } else { 0.4 + 0.6 * ratio }),
        );
        append(&get("profile-calendar"), &[&cell])
    }
    models.sort_by_key(|m| std::cmp::Reverse(m.1));
    if models.is_empty() {
        set("profile-models", "No usage in this period.")
    }
    for (m, v) in models.into_iter().take(5) {
        append(
            &get("profile-models"),
            &[&el("p", &format!("{m} · {}", show(v)))],
        )
    }
    Ok(())
}
pub fn start() {
    action("new-workspace", "submit", || async {
        api(WS, "", Some(json!({"name":val("workspace-name")}))).await?;
        put("workspace-name", "");
        load("workspaces").await
    });
    action("ip-form", "submit", || async {
        post(
            IP,
            json!({"addresses":val("allowed-ips").split_whitespace().collect::<Vec<_>>()}),
        )
        .await?;
        set("status", "IP allowlist saved.");
        Ok(())
    });
    action("account-privacy", "submit", || async {
        let blocked = all("[data-block]:checked")
            .iter()
            .filter_map(|e| e.get_attribute("data-block"))
            .collect::<Vec<_>>();
        api(
            PRIV,
            "",
            Some(json!({"zdr":checked("global-zdr"),"blocked":blocked})),
        )
        .await?;
        routing::policy();
        set("status", "Account privacy saved.");
        Ok(())
    });
    listen("log-days", "change", |_| report(logs()));
    for id in ["profile-days", "profile-metric"] {
        listen(id, "change", |_| report(profile()))
    }
}
