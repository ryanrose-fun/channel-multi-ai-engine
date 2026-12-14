use super::*;
use web_sys::{HtmlDialogElement, KeyboardEvent};
fn embedded() -> bool {
    query("embed").as_deref() == Some("1")
        && win().parent().ok().flatten().is_some_and(|p| p != win())
}
fn mode() {
    let signup = hash() == "#signup";
    set(
        "authTitle",
        if signup {
            "Create your Channel account"
        } else {
            "Sign in to Channel"
        },
    );
    let method = if signup { "signup" } else { "login" };
    for a in all(".auth-modes a") {
        attr(
            &a,
            "aria-current",
            if a.get_attribute("href") == Some(format!("#{method}")) {
                "page"
            } else {
                "false"
            },
        )
    }
    set(
        "switchPrompt",
        if signup {
            "Already have an account?"
        } else {
            "New to Channel?"
        },
    );
    hidden("passwordHint", !signup);
    put("authSubmit", method);
    set(
        "authSubmit",
        if signup { "Create account" } else { "Sign in" },
    );
    attr(
        &get("authSwitch"),
        "href",
        if signup { "#login" } else { "#signup" },
    );
    set(
        "authSwitch",
        if signup {
            "Sign in instead"
        } else {
            "Create an account"
        },
    );
    attr(
        &get("password"),
        "autocomplete",
        if signup {
            "new-password"
        } else {
            "current-password"
        },
    );
    set("loginStatus", "");
}
fn current() -> String {
    let h = hash();
    let id = h.trim_start_matches('#');
    if doc()
        .get_element_by_id(id)
        .is_some_and(|e| e.class_list().contains("page"))
    {
        id.into()
    } else {
        "activity".into()
    }
}
pub fn page(id: &str, remember: bool) {
    if remember && hash() != format!("#{id}") {
        let _ = win().history().unwrap().push_state_with_url(
            &JsValue::NULL,
            "",
            Some(&format!("#{id}")),
        );
    }
    attr(&get("workspace-menu"), "aria-expanded", "false");
    for p in all(".page") {
        flag(&p, "hidden", p.id() != id)
    }
    let mut title = String::new();
    for b in all("#nav > button[data-page], #more button[data-page]") {
        let selected = b.get_attribute("data-page").as_deref() == Some(id);
        if selected {
            title = text(&b)
        }
        attr(&b, "aria-current", if selected { "page" } else { "false" })
    }
    set(
        "heading",
        if id == "workspaces" {
            "Workspaces"
        } else {
            &title
        },
    );
    match id {
        "chatPanel" => report(playground::models()),
        "keys" => keys::load(),
        "routing" => routing::routing(false),
        "policies" => {
            routing::policy();
            report(account::privacy())
        }
        "logs" => report(account::logs()),
        "workspaces" | "settings" | "credits" | "security" => {
            let id = id.to_owned();
            report(async move { account::load(&id).await })
        }
        "hosting" => hosting::load(),
        "activity" if remember => report(activity::refresh()),
        _ => {}
    }
}
async fn open() -> Result<()> {
    playground::clients("").await?;
    activity::refresh().await?;
    if val("agencyKey").is_empty() {
        let d = read("/v1/account/workspaces").await?;
        let name = rows(&d["workspaces"])
            .iter()
            .find(|r| r["agency"] == d["selected"])
            .map(|v| s(&v["name"]))
            .unwrap_or_default();
        let (top, side) = match name {
            "Default Workspace" => ("Personal workspace", "Personal"),
            "" => ("Workspaces", "Workspace"),
            v => (v, v),
        };
        set("workspace-selector", top);
        set("side-name", side);
        set(
            "side-avatar",
            &side.chars().take(1).collect::<String>().to_uppercase(),
        )
    }
    if embedded() {
        win()
            .parent()?
            .unwrap()
            .post_message(&"channel-signed-in".into(), "https://example.com")?;
        return Ok(());
    }
    hidden("workspace", false);
    hidden("access", true);
    hidden("logout", false);
    hidden("linkProviders", !val("agencyKey").is_empty());
    page(&current(), false);
    playground::statement().await?;
    if let Some(order) = query("order").filter(|v| !v.is_empty()) {
        let result = read(&format!("/v1/checkout?order={}", enc(&order))).await?;
        set("status", &format!("Payment {}", s(&result["state"])));
        activity::refresh().await?;
        page("credits", true)
    }
    Ok(())
}
async fn authenticate() -> Result<()> {
    api(
        &format!("/auth/{}", val("authSubmit")),
        "",
        Some(json!({"email":val("email"),"password":val("password")})),
    )
    .await?;
    put("password", "");
    put("agencyKey", "");
    open().await
}
fn providers() {
    if embedded() {
        doc()
            .document_element()
            .unwrap()
            .class_list()
            .add_1("embedded-auth")
            .unwrap();
        for a in all("[data-oauth],.auth-brand") {
            attr(&a, "target", "_top")
        }
    }
    spawn_local(async {
        if let Ok(data) = api("/auth/providers", "", None).await {
            for a in all("[data-oauth]") {
                let k = a.get_attribute("data-oauth").unwrap();
                let available = data[k] == true;
                if let Some(start) = a.get_attribute("data-start") {
                    if available {
                        attr(&a, "href", &start);
                        a.remove_attribute("aria-disabled").unwrap();
                        if let Some(note) = a.query_selector("small").unwrap() {
                            note.remove()
                        }
                    }
                } else {
                    flag(&a, "hidden", !available)
                }
            }
        }
    });
    let reason = match query("auth_error").as_deref() {
        Some("link") => {
            "Sign in with your existing account, then link this provider in your workspace."
        }
        Some("conflict") => "This provider cannot be linked to this workspace.",
        Some("email") => "A verified primary email address is required.",
        Some("expired") => "Your sign-in expired. Please try again.",
        Some("cancelled") => "Sign-in cancelled.",
        Some("retry") => "Sign-in could not finish. Please try again.",
        Some("unavailable") => "This sign-in option is currently unavailable.",
        _ => return,
    };
    set("loginStatus", reason);
    set("status", reason)
}
fn apply_theme() {
    let mode = val("theme");
    let light = mode == "light"
        || mode == "system"
            && win()
                .match_media("(prefers-color-scheme: light)")
                .unwrap()
                .unwrap()
                .matches();
    get_body()
        .class_list()
        .toggle_with_force("light", light)
        .unwrap();
}
fn dialogs() {
    for b in all("[data-dialog]") {
        let id = b.get_attribute("data-dialog").unwrap();
        on(&b, "click", move |_| {
            flag(&get("more"), "open", false);
            let _ = get(&id).unchecked_into::<HtmlDialogElement>().show_modal();
        })
    }
    listen("check-service", "click", |_| {
        flag(&get("more"), "open", false);
        let _ = get("service")
            .unchecked_into::<HtmlDialogElement>()
            .show_modal();
        set("service-result", "Checking workspace API…");
        spawn_local(async {
            set(
                "service-result",
                if read("/v1/activity?days=1").await.is_ok() {
                    "Workspace API and usage database reachable."
                } else {
                    "Unable to reach your workspace activity."
                },
            )
        })
    });
    action("ticket-form", "submit", || async {
        let d = post("/v1/support", json!({"message":val("ticket-message")})).await?;
        set(
            "ticket-result",
            &format!("Ticket saved · {}", label(&d["id"])),
        );
        put("ticket-message", "");
        Ok(())
    });
    let theme = win()
        .local_storage()
        .ok()
        .flatten()
        .and_then(|s| s.get_item("channel-theme").ok().flatten())
        .unwrap_or("dark".into());
    put("theme", &theme);
    apply_theme();
    listen("theme", "change", |_| {
        if let Ok(Some(s)) = win().local_storage() {
            let _ = s.set_item("channel-theme", &val("theme"));
        }
        apply_theme()
    });
    on(
        &win()
            .match_media("(prefers-color-scheme: light)")
            .unwrap()
            .unwrap(),
        "change",
        |_| apply_theme(),
    );
    on(&doc(), "click", |e| {
        if let Some(node) = e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok())
            && !get("more").contains(Some(&node))
        {
            flag(&get("more"), "open", false)
        }
    });
    on(&doc(), "keydown", |e| {
        if e.unchecked_ref::<KeyboardEvent>().key() == "Escape" && get("more").has_attribute("open")
        {
            flag(&get("more"), "open", false);
            let _ = get("more")
                .query_selector("summary")
                .unwrap()
                .unwrap()
                .unchecked_into::<HtmlElement>()
                .focus();
        }
    })
}
pub fn start() {
    action("login", "submit", open);
    on(&win(), "hashchange", |_| {
        mode();
        if !get("workspace").has_attribute("hidden") {
            page(&current(), false)
        }
    });
    mode();
    flag(&get("authSubmit"), "disabled", false);
    listen("account", "submit", |e| {
        e.prevent_default();
        let buttons = children(&get("account"), "button");
        for b in &buttons {
            flag(b, "disabled", true)
        }
        spawn_local(async move {
            if let Err(e) = authenticate().await {
                set("loginStatus", &e.message)
            }
            for b in buttons {
                flag(&b, "disabled", false)
            }
        })
    });
    action("logout", "click", || async {
        api("/auth/logout", "", Some(json!({}))).await?;
        win().location().replace("/workspace")?;
        Ok(())
    });
    listen("workspace-menu", "click", |_| {
        let b = get("workspace-menu");
        let open = b.get_attribute("aria-expanded").as_deref() != Some("true");
        attr(&b, "aria-expanded", &open.to_string())
    });
    for b in all("[data-page]") {
        let id = b.get_attribute("data-page").unwrap();
        on(&b, "click", move |_| page(&id, true))
    }
    activity::start();
    playground::start();
    keys::start();
    routing::start();
    hosting::start();
    account::start();
    payments::start();
    search::start();
    dialogs();
    providers();
    spawn_local(async {
        if let Err(e) = open().await
            && e.message != "Invalid client key"
        {
            set("status", &e.message)
        }
    })
}
