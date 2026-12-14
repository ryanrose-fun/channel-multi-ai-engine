use super::*;
use std::cell::RefCell;
thread_local! {
 static ROUTING:Cell<u64>=const{Cell::new(0)};
 static POLICY:Cell<u64>=const{Cell::new(0)};
 static DATA:RefCell<Option<(V,V,V)>>=const{RefCell::new(None)};
}
const ROUTE: &str = "/v1/routing/settings";
const RULE: &str = "/v1/guardrails/workspace";
fn list(t: &str) -> Vec<&str> {
    t.split([',', '\n'])
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect()
}
fn tick(id: &str, on: bool) {
    get(id).unchecked_into::<HtmlInputElement>().set_checked(on)
}
pub fn routing(save: bool) {
    let version = ROUTING.get() + 1;
    ROUTING.set(version);
    let fields = get("router-form")
        .query_selector("fieldset")
        .unwrap()
        .unwrap();
    flag(&fields, "disabled", true);
    set(
        "rt-status",
        if save {
            "Saving…"
        } else {
            "Loading routing settings…"
        },
    );
    spawn_local(async move {
        let result = if save {
            post(ROUTE,json!({"model":val("rt-model"),"sort":val("rt-sort"),"locked":checked("rt-lock"),"cost_tier":val("rt-cost"),"allowed_models":list(&val("rt-allow")),"excluded_models":list(&val("rt-exclude"))})).await
        } else {
            read(ROUTE).await
        };
        if ROUTING.get() != version {
            return;
        }
        match result {
            Err(e) => {
                set("rt-status", &e.message);
                if !save {
                    return;
                }
            }
            Ok(_) if save => set("rt-status", "Routing settings saved."),
            Ok(d) => {
                let settings = &d["settings"];
                let rule = &settings["rule"];
                let model = s(&settings["model"]);
                set("rt-model", "");
                option("rt-model", "", "Require an explicit model");
                option("rt-model", "channel/auto", "Auto Router");
                for m in rows(&d["models"]) {
                    option("rt-model", s(m), s(m))
                }
                if !matches!(model, "" | "channel/auto")
                    && !rows(&d["models"]).contains(&settings["model"])
                {
                    option("rt-model", model, &format!("{model} (unavailable)"))
                }
                put("rt-model", model);
                put("rt-sort", s(&settings["sort"]));
                tick(
                    "rt-lock",
                    settings["locked"] == true || n(&settings["locked"]) == 1,
                );
                put("rt-cost", s(&rule["cost_tier"]));
                for (id, k) in [
                    ("rt-allow", "allowed_models"),
                    ("rt-exclude", "excluded_models"),
                ] {
                    put(
                        id,
                        &rows(&rule[k]).iter().map(s).collect::<Vec<_>>().join("\n"),
                    )
                }
                set("rt-status", "")
            }
        }
        flag(&fields, "disabled", false)
    })
}
fn eligible(m: &V, p: &V, saved: &V, zdr: &V) -> bool {
    let owner = &m["owned_by"];
    let id = &m["id"];
    !rows(&saved["blocked"]).contains(owner)
        && (p["providers"].is_null() || rows(&p["providers"]).contains(owner))
        && (p["models"].is_null() || rows(&p["models"]).contains(id))
        && (p["tools"] != true
            || rows(&m["supported_parameters"])
                .iter()
                .any(|v| v == "tools"))
        && ((p["zdr"] != true && saved["account_zdr"] != true)
            || rows(&zdr["data"])
                .iter()
                .any(|v| v["model_id"] == *id && v["provider_name"] == *owner))
}
fn checkbox(group: &Element, name: &str, value: &str, active: bool) {
    let label = el("label", "");
    let input = el("input", "");
    attr(&input, "type", "checkbox");
    attr(&input, "value", value);
    input
        .unchecked_ref::<HtmlInputElement>()
        .set_checked(active);
    append(&label, &[&input, &el("span", &format!(" {name}"))]);
    append(group, &[&label])
}
fn form() -> V {
    let mut p = json!({"tools":checked("policy-tools"),"zdr":checked("policy-zdr")});
    for name in ["providers", "models"] {
        let inputs = children(&get(&format!("policy-{name}-options")), "input");
        let allow = inputs[0].unchecked_ref::<HtmlInputElement>().checked();
        let mut selected = vec![];
        for i in &inputs[1..] {
            flag(i, "disabled", allow);
            if i.unchecked_ref::<HtmlInputElement>().checked() {
                selected.push(prop(i, "value"))
            }
        }
        p[name] = if allow { V::Null } else { json!(selected) };
    }
    p
}
fn preview() {
    DATA.with_borrow(|data| {
        let Some((saved, catalogue, zdr)) = data else {
            return;
        };
        let p = form();
        let ids = rows(&catalogue["data"])
            .iter()
            .filter(|m| eligible(m, &p, saved, zdr))
            .map(|m| s(&m["id"]))
            .collect::<Vec<_>>();
        let t = if ids.is_empty() {
            "No eligible models. Saving this policy will block inference.".into()
        } else {
            format!("Eligible models · {}", ids.join(", "))
        };
        set("policy-preview", &t)
    })
}
pub fn policy() {
    let version = POLICY.get() + 1;
    POLICY.set(version);
    flag(&get("policy-fields"), "disabled", true);
    DATA.replace(None);
    set("policy-lists", "");
    set("policy-status", "Loading policy…");
    set("policy-preview", "");
    spawn_local(async move {
        let result = futures_util::try_join!(
            read(RULE),
            api("/v1/models", "", None),
            api("/v1/endpoints/zdr", "", None)
        );
        if POLICY.get() != version {
            return;
        }
        let (saved, catalogue, zdr) = match result {
            Ok(v) => v,
            Err(e) => return set("policy-status", &e.message),
        };
        for (name, k) in [("providers", "owned_by"), ("models", "id")] {
            let group = el("fieldset", "");
            attr(&group, "id", &format!("policy-{name}-options"));
            append(&group, &[&el("legend", &format!("Allowed {name}"))]);
            let allowed = &saved[name];
            checkbox(
                &group,
                &format!("Allow all, including future {name}"),
                "",
                allowed.is_null(),
            );
            let mut seen = std::collections::HashSet::new();
            for v in rows(&catalogue["data"])
                .iter()
                .map(|m| &m[k])
                .chain(rows(allowed))
            {
                if seen.insert(s(v)) {
                    checkbox(
                        &group,
                        s(v),
                        s(v),
                        allowed.is_null() || rows(allowed).contains(v),
                    )
                }
            }
            append(&get("policy-lists"), &[&group])
        }
        for k in ["zdr", "tools"] {
            tick(&format!("policy-{k}"), saved[k] == true)
        }
        DATA.replace(Some((saved, catalogue, zdr)));
        preview();
        flag(&get("policy-fields"), "disabled", false);
        set("policy-status", "")
    })
}
pub fn start() {
    listen("router-form", "submit", |e| {
        e.prevent_default();
        routing(true)
    });
    listen("policy-fields", "change", |_| {
        preview();
        set("policy-status", "Unsaved changes.")
    });
    listen("policy-form", "submit", |e| {
        e.prevent_default();
        if DATA.with_borrow(Option::is_none) {
            return;
        }
        let version = POLICY.get();
        let body = form();
        flag(&get("policy-fields"), "disabled", true);
        spawn_local(async move {
            let result = post(RULE, body).await;
            if version != POLICY.get() {
                return;
            }
            match result {
                Ok(_) => set("policy-status", "Workspace policy saved."),
                Err(e) => set("policy-status", &e.message),
            }
            flag(&get("policy-fields"), "disabled", false)
        })
    });
}
#[test]
fn restrictions() {
    assert_eq!(list(" a , b\n\n c "), ["a", "b", "c"]);
    let m = json!({"owned_by":"a","id":"x","supported_parameters":["tools"]});
    let p = json!({"tools":true,"providers":["a"]});
    let saved = json!({"account_zdr":true});
    assert!(!eligible(&m, &p, &saved, &V::Null));
    assert!(eligible(
        &m,
        &p,
        &saved,
        &json!({"data":[{"model_id":"x","provider_name":"a"}]})
    ));
    assert!(!eligible(&m, &p, &json!({"blocked":["a"]}), &V::Null));
    assert!(!eligible(&m, &json!({"models":[]}), &V::Null, &V::Null));
}
