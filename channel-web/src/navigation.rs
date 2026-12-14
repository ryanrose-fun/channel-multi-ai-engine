use super::*;
use web_sys::{HtmlIFrameElement, MessageEvent, MouseEvent, Url};
fn close() {
    let nav = get("#main-nav");
    nav.class_list().remove_1("open").unwrap();
    attr(&get("#nav-toggle"), "aria-expanded", "false");
    for d in list(&nav, "details[open]") {
        d.remove_attribute("open").unwrap()
    }
}
fn info(title: &str, body: &str) {
    get("#nav-info-title").set_text_content(Some(title));
    get("#nav-info-body").set_text_content(Some(body));
    show(&get("#nav-info"))
}
fn show(e: &Element) {
    let _ = e.unchecked_ref::<HtmlDialogElement>().show_modal();
}
fn popup(hosting: bool, trigger: Element) {
    let name = if hosting { "hosting" } else { "community" };
    let id = format!("{name}-dialog");
    if let Some(d) = doc().get_element_by_id(&id) {
        show(&d);
        return;
    }
    let dialog = el("dialog", "");
    dialog.set_id(&id);
    attr(&dialog, "aria-labelledby", &format!("{name}-title"));
    let (src, w, h, alt, title, copy) = if hosting {
        (
            "hosting-stack",
            "1721",
            "914",
            "",
            "Hosting is coming soon",
            "Host your own models on Channel and use them through the same API.",
        )
    } else {
        (
            "discord-community",
            "1250",
            "665",
            "Discord",
            "Coming soon to Discord",
            "We’ll post the invite here when the Channel community opens.",
        )
    };
    let img = el("img", "");
    attr(&img, "src", &format!("/{src}.png"));
    attr(&img, "width", w);
    attr(&img, "height", h);
    attr(&img, "alt", alt);
    if hosting {
        let art = el("div", "");
        art.set_class_name("hosting-art");
        append(&art, &[&img]);
        append(&dialog, &[&art])
    } else {
        append(&dialog, &[&img])
    }
    let form = el("form", "");
    attr(&form, "method", "dialog");
    let b = el("button", "×");
    attr(&b, "autofocus", "");
    attr(&b, "aria-label", &format!("Close {name} popup"));
    append(&form, &[&b]);
    let section = el("section", "");
    let heading = el("h2", title);
    heading.set_id(&format!("{name}-title"));
    append(&section, &[&heading, &el("p", copy)]);
    append(&dialog, &[&form, &section]);
    append(&get("body"), &[&dialog]);
    on(&dialog, "click", |e| {
        if e.target() != e.current_target() {
            return;
        }
        let d = e.target().unwrap().unchecked_into::<HtmlDialogElement>();
        let r = d.get_bounding_client_rect();
        let m = e.unchecked_into::<MouseEvent>();
        let x = m.client_x() as f64;
        let y = m.client_y() as f64;
        if x < r.left() || x > r.right() || y < r.top() || y > r.bottom() {
            d.close()
        }
    });
    on(&dialog, "close", move |_| {
        if trigger.unchecked_ref::<HtmlElement>().offset_width() > 0 {
            focus(&trigger)
        } else {
            focus(&get("#nav-toggle"))
        }
    });
    show(&dialog)
}
fn account() {
    let Some(auth) = doc().get_element_by_id("account") else {
        return;
    };
    for a in list(
        &get("body"),
        r#"a[href^="https://app.example.com/workspace"]"#,
    ) {
        on(&a, "click", |e| {
            let e = e.unchecked_into::<MouseEvent>();
            if e.ctrl_key() || e.meta_key() || e.shift_key() || e.alt_key() {
                return;
            }
            let a = e
                .current_target()
                .unwrap()
                .unchecked_into::<web_sys::HtmlAnchorElement>();
            let Ok(url) = Url::new(&a.href()) else { return };
            if url.origin() != "https://app.example.com" {
                return;
            }
            e.prevent_default();
            url.search_params().set("embed", "1");
            attr(&get("#account iframe"), "src", &url.href());
            show(&get("#account"))
        })
    }
    on(&get("#account [data-close-auth]"), "click", |_| {
        get("#account")
            .unchecked_into::<HtmlDialogElement>()
            .close()
    });
    on(&auth, "close", |_| {
        get("#account iframe").remove_attribute("src").unwrap()
    });
    on(&win(), "message", |e| {
        let m = e.unchecked_into::<MessageEvent>();
        if m.origin() != "https://app.example.com"
            || m.data().as_string().as_deref() != Some("channel-signed-in")
            || !get("#account").has_attribute("open")
        {
            return;
        }
        let frame = get("#account iframe").unchecked_into::<HtmlIFrameElement>();
        if let (Some(source), Some(window)) = (m.source(), frame.content_window())
            && js_sys::Object::is(&source, &window)
        {
            let _ = win().location().assign("https://app.example.com/workspace");
        }
    })
}
fn closest(e: &Event, sel: &str) -> Option<Element> {
    e.target()?
        .dyn_into::<Element>()
        .ok()?
        .closest(sel)
        .ok()
        .flatten()
}
fn mission() {
    on(&doc(), "click", |e| {
        let Some(k) = closest(&e, "[data-cc]").and_then(|x| x.get_attribute("data-cc")) else {
            return;
        };
        if k == "discord" {
            get("#main-nav [data-info=Community]")
                .unchecked_into::<HtmlElement>()
                .click();
            return;
        }
        if k != "mission" {
            return;
        }
        if let Some(d) = doc().query_selector(".cc-dialog").unwrap() {
            show(&d);
            return;
        }
        let dialog = el("dialog", "");
        dialog.set_class_name("cc-dialog");
        attr(&dialog, "aria-labelledby", "cc-title");
        let h = el("h2", "Our mission");
        h.set_id("cc-title");
        let form = el("form", "");
        attr(&form, "method", "dialog");
        let b = el("button", "Close");
        attr(&b, "autofocus", "");
        append(&form, &[&b]);
        append(
            &dialog,
            &[
                &h,
                &el(
                    "p",
                    "We want developers to be able to change models without rebuilding their apps, see what each step costs and decide where requests go.",
                ),
                &el(
                    "p",
                    "We plan to open up developer tools and integrations, recognise contributors and invite the community to help set our roadmap.",
                ),
                &form,
            ],
        );
        append(&get("body"), &[&dialog]);
        show(&dialog)
    })
}
pub fn start() {
    let nav = get("#main-nav");
    on(&get("#nav-toggle"), "click", |_| {
        let open = get("#main-nav").class_list().toggle("open").unwrap();
        attr(&get("#nav-toggle"), "aria-expanded", &open.to_string())
    });
    on(&nav, "click", |e| {
        let Some(item) = closest(&e, "a,button") else {
            return;
        };
        close();
        if item.id() == "nav-search" {
            if let Some(q) = doc().get_element_by_id("query") {
                focus(&q)
            } else {
                let _ = win().location().set_href("/models?search=1");
            }
        }
        let name = item.get_attribute("data-info").unwrap_or_default();
        let hosting =
            item.get_attribute("href").as_deref() == Some("/hosting") || name == "Hosting";
        if hosting || name == "Community" {
            e.prevent_default();
            popup(hosting, item)
        } else if !name.is_empty() {
            info(
                &name,
                if name == "Talk to sales" {
                    "A sales contact is not yet available on this site."
                } else {
                    ""
                },
            )
        }
    });
    for summary in list(&nav, "summary") {
        on(&summary, "click", |e| {
            let parent = e
                .current_target()
                .unwrap()
                .unchecked_into::<Element>()
                .parent_element();
            for d in list(&get("#main-nav"), "details[open]") {
                if Some(&d) != parent.as_ref() {
                    d.remove_attribute("open").unwrap()
                }
            }
        })
    }
    on(&doc(), "pointerdown", |e| {
        if closest(&e, "header").is_none() {
            close()
        }
    });
    on(&doc(), "keydown", |e| {
        let k = e.unchecked_into::<KeyboardEvent>();
        if k.key() == "Escape" {
            close()
        }
        if (k.meta_key() || k.ctrl_key())
            && k.key().eq_ignore_ascii_case("k")
            && doc().query_selector("dialog[open]").unwrap().is_none()
        {
            k.prevent_default();
            get("#nav-search").unchecked_into::<HtmlElement>().click()
        }
    });
    let platform = win().navigator().platform().unwrap_or_default();
    if !["Mac", "iPhone", "iPad"]
        .iter()
        .any(|p| platform.contains(p))
        && let Some(k) = doc().query_selector("#nav-search kbd").unwrap()
    {
        k.set_text_content(Some("Ctrl K"))
    }
    for button in list(&get("body"), "[data-plan-info]") {
        on(&button, "click", |e| {
            let b = e.current_target().unwrap().unchecked_into::<Element>();
            info(
                &text(&b),
                &b.get_attribute("data-plan-info").unwrap_or_default(),
            )
        })
    }
    account();
    mission()
}
