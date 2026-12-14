use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlDialogElement, HtmlElement, HtmlInputElement,
    KeyboardEvent, Window,
};
type Rows = Vec<(String, String, String)>;
fn win() -> Window {
    web_sys::window().unwrap()
}
fn doc() -> Document {
    win().document().unwrap()
}
fn el(tag: &str, text: &str) -> Element {
    let e = doc().create_element(tag).unwrap();
    e.set_text_content(Some(text));
    e
}
fn get(sel: &str) -> Element {
    doc().query_selector(sel).unwrap().unwrap()
}
fn list(root: &Element, sel: &str) -> Vec<Element> {
    let items = root.query_selector_all(sel).unwrap();
    (0..items.length())
        .map(|n| items.item(n).unwrap().unchecked_into())
        .collect()
}
fn attr(e: &Element, k: &str, v: &str) {
    e.set_attribute(k, v).unwrap()
}
fn append(parent: &Element, items: &[&Element]) {
    for e in items {
        parent.append_child(e).unwrap();
    }
}
fn on(e: &EventTarget, name: &str, f: impl FnMut(Event) + 'static) {
    let cb = Closure::<dyn FnMut(Event)>::new(f);
    e.add_event_listener_with_callback(name, cb.as_ref().unchecked_ref())
        .unwrap();
    cb.forget();
}
fn focus(e: &Element) {
    let _ = e.unchecked_ref::<HtmlElement>().focus();
}
fn link(name: &str, url: &str) -> Element {
    let a = el("a", name);
    attr(&a, "href", url);
    a
}
fn text(e: &Element) -> String {
    e.text_content().unwrap_or_default()
}
fn sections() -> Rows {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/sections.json"))).unwrap()
}
fn score(query: &str, rows: &Rows) -> Vec<usize> {
    let query = query.to_lowercase();
    let terms: Vec<_> = query
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| {
            s.len() > 2
                && !matches!(
                    *s,
                    "how" | "the" | "can" | "what" | "for" | "with" | "does" | "firstly"
                )
        })
        .collect();
    let mut hits = vec![];
    for (i, (title, _, body)) in rows.iter().enumerate() {
        let title = title.to_lowercase();
        let body = body.to_lowercase();
        let weight: usize = terms
            .iter()
            .map(|t| 4 * usize::from(title.contains(t)) + usize::from(body.contains(t)))
            .sum();
        if weight > 0 {
            hits.push((std::cmp::Reverse(weight), i))
        }
    }
    hits.sort();
    hits.into_iter().take(3).map(|(_, i)| i).collect()
}

fn ask(query: &str) {
    let rows = sections();
    let hits = score(query, &rows);
    let out = get(".assistant [aria-live]");
    out.set_text_content(None);
    append(
        &out,
        &[&el(
            "p",
            if hits.is_empty() {
                "No matching section found."
            } else {
                "From the Channel docs"
            },
        )],
    );
    for i in hits {
        let (title, url, body) = &rows[i];
        append(&out, &[&link(title, url), &el("p", body)]);
    }
}
fn find() {
    let input = get("dialog input").unchecked_into::<HtmlInputElement>();
    let q = input.value().trim().to_lowercase();
    let out = get("dialog div");
    out.set_text_content(None);
    let mut rows: Rows = list(&get("body > nav"), "a")
        .iter()
        .map(|a| {
            (
                text(a),
                a.get_attribute("href").unwrap_or_default(),
                String::new(),
            )
        })
        .collect();
    if !q.is_empty() {
        rows.extend(sections())
    }
    for (title, url, _) in rows
        .iter()
        .filter(|(t, _, b)| format!("{t} {b}").to_lowercase().contains(&q))
        .take(12)
    {
        append(&out, &[&link(title, url)])
    }
    if out.child_element_count() == 0 {
        out.set_text_content(Some("No matching sections."))
    }
}
fn panel(open: bool) {
    get("aside.assistant")
        .unchecked_ref::<HtmlElement>()
        .set_hidden(!open);
    doc()
        .body()
        .unwrap()
        .class_list()
        .toggle_with_force("with-assistant", open)
        .unwrap();
    attr(
        &get("#ask-docs"),
        "aria-expanded",
        if open { "true" } else { "false" },
    );
}
fn setup_nav() {
    let nav = get("body > nav");
    let sidebar = get("main > aside");
    let header = get("header");
    let path = win().location().pathname().unwrap();
    let current = path.trim_end_matches('/').trim_end_matches(".html");
    let guide = el("div", "");
    for a in list(&nav, "a") {
        if a.unchecked_ref::<web_sys::HtmlAnchorElement>().pathname() == current {
            attr(&a, "aria-current", "page")
        }
        guide
            .append_child(&a.clone_node_with_deep(true).unwrap())
            .unwrap();
    }
    sidebar.prepend_with_node_1(&guide).unwrap();
    let toggle = el("button", "Topics");
    toggle.set_class_name("topic-toggle");
    append(&header, &[&toggle]);
    on(&toggle, "click", move |_| {
        let visible = sidebar.class_list().toggle("visible").unwrap();
        attr(
            &get(".topic-toggle"),
            "aria-expanded",
            if visible { "true" } else { "false" },
        );
    });
    let assistant = el("aside", "");
    assistant.set_class_name("assistant");
    attr(&assistant, "aria-label", "Documentation assistant");
    let close = el("button", "Close");
    let out = el("div", "");
    attr(&out, "aria-live", "polite");
    let form = el("form", "");
    let input = el("input", "");
    attr(&input, "placeholder", "Ask about the docs");
    attr(&input, "aria-label", "Ask about the docs");
    let suggestions = el("div", "");
    suggestions.set_class_name("suggestions");
    for q in [
        "Send my first request",
        "Choose a model",
        "Usage and billing",
    ] {
        let b = el("button", q);
        on(&b, "click", move |_| {
            get(".assistant input")
                .unchecked_ref::<HtmlInputElement>()
                .set_value(q);
            ask(q)
        });
        append(&suggestions, &[&b]);
    }
    append(&form, &[&input, &el("button", "Search")]);
    on(&form, "submit", |e| {
        e.prevent_default();
        ask(&get(".assistant input")
            .unchecked_ref::<HtmlInputElement>()
            .value())
    });
    append(
        &assistant,
        &[
            &el("strong", "✧  Assistant"),
            &close,
            &out,
            &suggestions,
            &form,
        ],
    );
    doc().body().unwrap().append_child(&assistant).unwrap();
    let ask_btn = el("button", "Ask Assistant");
    ask_btn.set_id("ask-docs");
    let last = header.query_selector("a:last-of-type").unwrap();
    header.insert_before(&ask_btn, last.as_deref()).unwrap();
    on(&ask_btn, "click", move |_| {
        let open = assistant.unchecked_ref::<HtmlElement>().hidden();
        panel(open);
        if open {
            focus(&input)
        }
    });
    on(&close, "click", |_| {
        panel(false);
        focus(&get("#ask-docs"))
    });
    panel(
        win()
            .match_media("(min-width:1200px)")
            .unwrap()
            .unwrap()
            .matches(),
    );
    let search = el("button", "Search docs");
    header.insert_before(&search, Some(&ask_btn)).unwrap();
    let dialog = el("dialog", "");
    attr(&dialog, "aria-label", "Search documentation");
    let query = el("input", "");
    attr(&query, "placeholder", "Search documentation");
    attr(&query, "aria-label", "Search documentation");
    let dismiss = el("button", "Close");
    let matches = el("div", "");
    append(&dialog, &[&query, &dismiss, &matches]);
    doc().body().unwrap().append_child(&dialog).unwrap();
    let dialog = dialog.unchecked_into::<HtmlDialogElement>();
    on(&query, "input", |_| find());
    on(&dismiss, "click", |_| {
        get("dialog").unchecked_ref::<HtmlDialogElement>().close()
    });
    on(&matches, "click", |_| {
        get("dialog").unchecked_ref::<HtmlDialogElement>().close()
    });
    on(&search, "click", move |_| {
        let _ = dialog.show_modal();
        focus(&query);
        find()
    });
    on(&doc(), "keydown", move |e| {
        let k = e.unchecked_into::<KeyboardEvent>();
        if k.key() == "Escape" && !get(".assistant").unchecked_ref::<HtmlElement>().hidden() {
            close.unchecked_ref::<HtmlElement>().click()
        }
        if (k.ctrl_key() || k.meta_key()) && k.key().eq_ignore_ascii_case("k") {
            k.prevent_default();
            search.unchecked_ref::<HtmlElement>().click()
        }
    });
}

fn scan(line: &str) -> Vec<(&str, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut parts = vec![];
    while i < bytes.len() {
        let start = i;
        let c = bytes[i];
        i += 1;
        let kind = match c {
            b'"' | b'\'' | b'`' => {
                while i < bytes.len() {
                    let next = bytes[i];
                    i += 1;
                    if next == c {
                        break;
                    }
                    if next == b'\\' && i < bytes.len() {
                        i += 1
                    }
                }
                "string"
            }
            b'/' if bytes.get(i) == Some(&b'/') => {
                i = bytes.len();
                "comment"
            }
            b'#' if bytes.get(i).is_some_and(u8::is_ascii_whitespace) => {
                i = bytes.len();
                "comment"
            }
            b'0'..=b'9' => {
                while i < bytes.len()
                    && (bytes[i].is_ascii_digit()
                        || bytes[i] == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
                {
                    i += 1
                }
                "num"
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1
                }
                match &line[start..i] {
                    "import" | "from" | "as" | "const" | "let" | "async" | "await" | "function"
                    | "return" | "if" | "else" | "throw" | "new" | "try" | "except" | "with"
                    | "package" | "func" | "defer" | "use" | "fn" | "mut" | "int" | "class"
                    | "include" => "key",
                    _ if line[i..].trim_start().starts_with([':', '=']) => "param",
                    _ => "",
                }
            }
            _ => {
                while !line.is_char_boundary(i) {
                    i += 1
                }
                ""
            }
        };
        parts.push((kind, &line[start..i]));
    }
    parts
}
fn decorate(pre: &Element, label: &str, sample: bool) {
    let raw = text(pre);
    let box_el = el("div", "");
    box_el.set_class_name("snippet");
    let tools = el("div", "");
    tools.set_class_name("tools");
    let copy = el(
        "button",
        &if sample {
            format!("Copy {label}")
        } else {
            "Copy".into()
        },
    );
    attr(&copy, "data-code", &raw);
    append(&tools, &[&el("span", label), &copy]);
    pre.before_with_node_1(&box_el).unwrap();
    append(&box_el, &[&tools, pre]);
    pre.set_text_content(None);
    for (i, line) in raw.split('\n').enumerate() {
        let row = el("span", "");
        row.set_class_name("code-line");
        attr(&row, "data-line", &(i + 1).to_string());
        let mut plain = String::new();
        for (kind, value) in scan(line) {
            if kind.is_empty() {
                plain.push_str(value);
                continue;
            }
            if !plain.is_empty() {
                row.append_with_str_1(&plain).unwrap();
                plain.clear()
            }
            let tok = el("span", value);
            tok.set_class_name(&format!("tok-{kind}"));
            append(&row, &[&tok]);
        }
        if !plain.is_empty() {
            row.append_with_str_1(&plain).unwrap()
        }
        append(pre, &[&row]);
    }
}
const LANGS: [&str; 7] = [
    "TypeScript SDK",
    "TypeScript (fetch)",
    "Python",
    "cURL",
    "Go",
    "Rust",
    "C++",
];
fn show(lang: &str) {
    let data: Vec<(String, std::collections::HashMap<String, String>)> =
        serde_json::from_str(include_str!("../../guide-samples.json")).unwrap();
    let (_, sample) = data.iter().find(|(name, _)| name == lang).unwrap();
    let panel = get("#sample");
    panel.set_text_content(None);
    for tab in list(&get("#langs"), "button") {
        attr(
            &tab,
            "aria-pressed",
            if text(&tab) == lang { "true" } else { "false" },
        )
    }
    for (k, label) in [
        ("setup", "Setup"),
        ("code", sample["file"].as_str()),
        ("build", "CMakeLists.txt"),
        ("run", "Run"),
    ] {
        if let Some(value) = sample.get(k).filter(|v| !v.is_empty()) {
            let pre = el("pre", value);
            append(&panel, &[&pre]);
            decorate(&pre, label, true);
        }
    }
}
fn setup_code() {
    let article = get("article");
    let copy = el("button", "Copy page");
    copy.set_class_name("copy-page");
    article.prepend_with_node_1(&copy).unwrap();
    for pre in list(&article, "pre") {
        decorate(&pre, "Code", false)
    }
    on(&article, "click", |e| {
        let Some(button) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return;
        };
        let page = button.class_list().contains("copy-page");
        let raw = if page {
            let full = get("article").unchecked_ref::<HtmlElement>().inner_text();
            full.trim_start_matches(&text(&button))
                .trim_start()
                .to_owned()
        } else if let Some(code) = button.get_attribute("data-code") {
            code
        } else {
            return;
        };
        spawn_local(async move {
            let ok = JsFuture::from(win().navigator().clipboard().write_text(&raw))
                .await
                .is_ok();
            button.set_text_content(Some(if ok {
                "Copied"
            } else if page {
                "Copy unavailable"
            } else {
                "Select text to copy"
            }));
            if page && ok {
                let cb = Closure::once_into_js(move || button.set_text_content(Some("Copy page")));
                let _ = win().set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.unchecked_ref(),
                    1200,
                );
            }
        });
    });
    if let Some(tabs) = doc().get_element_by_id("langs") {
        for lang in LANGS {
            let button = el("button", lang);
            on(&button, "click", move |_| show(lang));
            append(&tabs, &[&button])
        }
        let lang = web_sys::UrlSearchParams::new_with_str(&win().location().search().unwrap())
            .unwrap()
            .get("lang");
        show(
            lang.as_deref()
                .filter(|s| LANGS.contains(s))
                .unwrap_or(LANGS[0]),
        );
    }
}
mod catalogue;
mod detail;
#[cfg(feature = "globe")]
mod globe;
mod home;
mod navigation;
mod plans;
mod rim;
mod stages;
#[wasm_bindgen(start)]
pub fn start() {
    #[cfg(feature = "globe")]
    if doc().get_element_by_id("earth").is_some() {
        globe::start();
    }
    let site = doc().get_element_by_id("main-nav").is_some();
    if site {
        navigation::start();
    }
    if doc().query_selector(".plan-select").unwrap().is_some() {
        return plans::start();
    }
    if doc().query_selector("main.detail").unwrap().is_some() {
        return detail::start();
    }
    if doc().get_element_by_id("facets").is_some() {
        return catalogue::start();
    }
    if doc().get_element_by_id("hero-phrase").is_some() {
        home::start();
        stages::start();
        rim::start();
    }
    if site {
        return;
    }
    #[cfg(feature = "globe")]
    if doc().get_element_by_id("earth").is_some() {
        return;
    }
    setup_nav();
    setup_code()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highlights_preserve_content() {
        let source = "let price = '£500'; // 字符 🦀";
        let tokens = scan(source);
        assert_eq!(tokens.iter().map(|(_, s)| *s).collect::<String>(), source);
        assert!(tokens.contains(&("string", "'£500'")));
        assert!(tokens.contains(&("key", "let")));
    }
    #[test]
    fn guides_are_searchable() {
        let rows = sections();
        assert!(rows.len() > 30);
        assert!(!score("usage billing", &rows).is_empty());
        assert!(score("how can the", &rows).is_empty());
    }
}
