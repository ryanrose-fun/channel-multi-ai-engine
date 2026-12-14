use super::*;
use std::cell::RefCell;
use web_sys::{HtmlDialogElement, KeyboardEvent};
thread_local! {static KEYS:RefCell<Vec<V>>=const{RefCell::new(Vec::new())};}
fn dialog() -> HtmlDialogElement {
    get("workspace-search").unchecked_into()
}
fn show() {
    let q = val("workspace-query").trim().to_lowercase();
    let list = get("workspace-results");
    set("workspace-results", "");
    let count = Cell::new(0);
    let result = |label: String, page: String, href: String, logs: bool| {
        if !label.to_lowercase().contains(&q) {
            return;
        }
        let b = el("button", &label);
        on(&b, "click", move |_| {
            dialog().close();
            if logs {
                put("log-days", &activity::DAYS.get().to_string())
            }
            if page.is_empty() {
                let _ = win().location().assign(&href);
            } else {
                workspace::page(&page, true)
            }
        });
        append(&list, &[&b]);
        count.set(count.get() + 1);
    };
    for item in all("#nav > [data-page],#more [data-page],#nav>a:not(.side-brand)") {
        result(
            text(&item),
            item.get_attribute("data-page").unwrap_or_default(),
            prop(&item, "href"),
            false,
        )
    }
    if !q.is_empty() {
        KEYS.with_borrow(|keys| {
            for k in keys {
                result(
                    format!("Key · {}", s(&k["client"])),
                    "security".into(),
                    String::new(),
                    false,
                )
            }
        });
        activity::LOGS.with_borrow(|logs| {
            for r in logs {
                if count.get() >= 20 {
                    break;
                }
                let model = s(&r["model"]);
                result(
                    format!(
                        "Request · {} · {} · {}",
                        s(&r["client"]),
                        if model.is_empty() {
                            s(&r["status"])
                        } else {
                            model
                        },
                        s(&r["recorded_at"])
                    ),
                    "logs".into(),
                    String::new(),
                    true,
                )
            }
        })
    }
    if count.get() == 0 {
        set(
            "workspace-results",
            "No matching pages, keys or recent requests.",
        )
    }
}
pub fn start() {
    listen("workspace-query", "input", |_| show());
    listen("find-workspace", "click", |_| {
        put("workspace-query", "");
        let _ = dialog().show_modal();
        let _ = get("workspace-query")
            .unchecked_into::<HtmlElement>()
            .focus();
        KEYS.with_borrow_mut(Vec::clear);
        show();
        spawn_local(async {
            if let Ok(d) = read("/v1/keys").await {
                KEYS.replace(rows(&d["data"]).to_vec());
                show()
            }
        })
    });
    on(&doc(), "keydown", |e| {
        let key = e.unchecked_into::<KeyboardEvent>();
        if (key.ctrl_key() || key.meta_key())
            && key.key().eq_ignore_ascii_case("k")
            && !get("workspace").has_attribute("hidden")
            && all("dialog[open]").is_empty()
        {
            key.prevent_default();
            get("find-workspace")
                .unchecked_into::<HtmlElement>()
                .click()
        }
    })
}
