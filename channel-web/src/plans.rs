use super::*;
use web_sys::{HtmlSelectElement, HtmlTableCellElement};
fn narrow() -> bool {
    win()
        .match_media("(max-width: 920px)")
        .unwrap()
        .unwrap()
        .matches()
}
fn hidden(e: &Element, v: bool) {
    e.unchecked_ref::<HtmlElement>().set_hidden(v)
}
fn column(e: &Element) -> usize {
    e.unchecked_ref::<HtmlTableCellElement>().cell_index() as usize + 1
}
fn picker() -> HtmlSelectElement {
    get(".plan-select select").unchecked_into()
}
fn show() {
    let small = narrow();
    hidden(&get(".plan-select"), !small);
    let index = picker().value().parse::<usize>().unwrap_or_default();
    let matrix = get(".matrix");
    for cell in list(&matrix, "tr > :not(:first-child)") {
        hidden(&cell, small && column(&cell) != index)
    }
    for h in list(&matrix, ".group th") {
        attr(&h, "colspan", if small { "2" } else { "6" })
    }
}
fn saving(monthly: &str, annual: &str) -> Option<i32> {
    let amount = |s: &str| s.strip_prefix('£')?.parse::<i32>().ok();
    Some(12 * amount(monthly)? - amount(annual)?)
}
fn period(year: bool) {
    let bar = get(".period-bar");
    for (i, b) in list(&bar, "button").iter().enumerate() {
        attr(b, "aria-pressed", &(i == year as usize).to_string())
    }
    let body = get("body");
    let amounts = list(&body, ".amount");
    let details = list(&body, ".tier small");
    for (i, h) in list(&body, ".plan b").iter().enumerate() {
        let col = column(&h.closest("th").unwrap().unwrap());
        let price = |id: &str| text(&get(&format!("#{id}-price > :nth-child({col})")));
        let monthly = price("monthly");
        let value = if year {
            price("yearly")
        } else {
            monthly.clone()
        };
        for item in std::iter::once(h).chain(amounts.get(i)) {
            item.set_text_content(Some(if value == "Free" { "£0" } else { &value }));
            if value != "Custom" {
                append(
                    item,
                    &[&el("span", if year { " / year" } else { " / month" })],
                )
            }
        }
        if let Some(d) = details.get(i) {
            let amount = saving(&monthly, &value).filter(|_| year);
            d.class_list()
                .toggle_with_force("saving", amount.is_some())
                .unwrap();
            let copy = amount
                .map(|n| {
                    format!(
                        "Save £{n} · {}",
                        if i == 3 {
                            "Five users"
                        } else {
                            "Billed yearly"
                        }
                    )
                })
                .or_else(|| d.get_attribute("data-original"));
            d.set_text_content(copy.as_deref())
        }
    }
    get(".period-bar [role=status]").set_text_content(Some(if year {
        "Two months free on Pro and Business"
    } else {
        "Get two months free with yearly billing"
    }));
}
fn byok() {
    attr(&get("#byok"), "open", "")
}
pub fn start() {
    on(&picker(), "change", |_| show());
    on(
        &win().match_media("(max-width: 920px)").unwrap().unwrap(),
        "change",
        |_| show(),
    );
    show();
    for d in list(&get("body"), ".tier small") {
        attr(&d, "data-original", &text(&d))
    }
    for (i, b) in list(&get(".period-bar"), "button").iter().enumerate() {
        on(b, "click", move |_| period(i == 1))
    }
    for id in ["#monthly-price", "#yearly-price"] {
        hidden(&get(id), true)
    }
    hidden(&get(".period-bar"), false);
    on(&get("#enterprise-link"), "click", |_| {
        if narrow() {
            picker().set_value("6");
            show()
        }
    });
    if win().location().hash().unwrap_or_default() == "#byok" {
        byok()
    }
    for a in list(&get("body"), r##"a[href="#byok"]"##) {
        on(&a, "click", |_| byok())
    }
}
#[test]
fn yearly_discount() {
    assert_eq!(saving("£79", "£790"), Some(158));
    assert_eq!(saving("£0", "Free"), None);
    assert_eq!(saving("From £499", "Custom"), None)
}
