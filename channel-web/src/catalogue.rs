use super::*;
use js_sys::{Array, Date, Intl::NumberFormat, JsString, Object};
use serde_json::Value;
use std::{cell::RefCell, cmp::Ordering, collections::BTreeSet};
use web_sys::HtmlSelectElement;

const FIELDS: [&str; 8] = [
    "name",
    "weekly_usage",
    "prompt",
    "completion",
    "context_length",
    "latency_ms",
    "throughput_tps",
    "created",
];
const RANGES: [(&str, &str, f64); 4] = [
    ("prompt", "Maximum input price ($ per million tokens)", 1e6),
    (
        "completion",
        "Maximum output price ($ per million tokens)",
        1e6,
    ),
    ("latency_ms", "Maximum latency (ms)", 1.),
    ("throughput_tps", "Minimum throughput (tokens/s)", 1.),
];
thread_local! {static MODELS:RefCell<Vec<Value>>=const{RefCell::new(Vec::new())};}
fn string<'a>(m: &'a Value, k: &str) -> &'a str {
    m[k].as_str().unwrap_or("")
}
fn num(m: &Value, k: &str) -> Option<f64> {
    m[k].as_f64()
        .or_else(|| string(m, k).parse().ok())
        .filter(|x| x.is_finite() && *x >= 0.)
}
pub(super) fn modes<'a>(m: &'a Value, k: &str) -> impl Iterator<Item = &'a str> {
    m[k].as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}
fn developer(m: &Value) -> &str {
    string(m, "id").split('/').next().unwrap_or("")
}
fn compare(a: &Value, b: &Value, key: &str, asc: bool) -> Ordering {
    let v = if key == "name" {
        JsString::from(string(a, key))
            .locale_compare(string(b, key), &Array::new(), &Object::new())
            .cmp(&0)
    } else {
        match (num(a, key), num(b, key)) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap(),
            (x, y) => return y.is_some().cmp(&x.is_some()),
        }
    };
    if asc { v } else { v.reverse() }
}
#[derive(Default)]
struct Filter {
    category: String,
    inputs: Vec<String>,
    dev: String,
    context: f64,
    query: String,
    limits: [Option<f64>; 4],
}
impl Filter {
    fn matches(&self, m: &Value) -> bool {
        (self.category == "all" || modes(m, "outputs").any(|s| s == self.category))
            && self
                .inputs
                .iter()
                .all(|t| modes(m, "inputs").any(|s| s == t))
            && (self.dev.is_empty() || developer(m) == self.dev)
            && num(m, "context_length").unwrap_or_default() >= self.context
            && RANGES
                .iter()
                .zip(self.limits)
                .all(|(&(key, _, scale), limit)| {
                    limit.is_none_or(|bound| {
                        num(m, key).is_some_and(|v| {
                            if key == "throughput_tps" {
                                v >= bound
                            } else {
                                v * scale <= bound
                            }
                        })
                    })
                })
            && format!("{} {}", string(m, "name"), string(m, "id"))
                .to_lowercase()
                .contains(&self.query)
    }
    fn current() -> Self {
        let mut limits = [None; 4];
        for (i, (key, _, _)) in RANGES.iter().enumerate() {
            let field = get(&format!("#range-{key}")).unchecked_into::<HtmlInputElement>();
            if !field.value().is_empty() {
                limits[i] = Some(field.value_as_number())
            }
        }
        Self {
            limits,
            category: get("#tabs [aria-pressed=true]")
                .get_attribute("data-category")
                .unwrap(),
            inputs: list(&get("#facets"), "input:checked")
                .into_iter()
                .map(|e| e.unchecked_into::<HtmlInputElement>().value())
                .collect(),
            dev: select("#developer").value(),
            context: select("#minimum-context")
                .value()
                .parse()
                .unwrap_or_default(),
            query: get("#query")
                .unchecked_into::<HtmlInputElement>()
                .value()
                .trim()
                .to_lowercase(),
        }
    }
}
fn select(s: &str) -> HtmlSelectElement {
    get(s).unchecked_into()
}
pub(super) fn formatter(locale: Option<&str>, opts: &str) -> js_sys::Function {
    let locales = Array::new();
    if let Some(l) = locale {
        locales.push(&l.into());
    }
    NumberFormat::new(
        &locales,
        &js_sys::JSON::parse(opts).unwrap().unchecked_into(),
    )
    .format()
}
pub(super) fn formatted(f: &js_sys::Function, n: f64) -> String {
    f.call1(&JsValue::UNDEFINED, &n.into())
        .unwrap()
        .as_string()
        .unwrap()
}
fn empty() -> String {
    "—".into()
}
fn render(models: &[&Value], limit: usize) {
    let rows = get("#rows");
    rows.set_text_content(None);
    let logos: Value =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/logos.json"))).unwrap();
    let money = formatter(Some("en-US"), r#"{"maximumFractionDigits":5}"#);
    let compact = formatter(
        Some("en"),
        r#"{"notation":"compact","maximumFractionDigits":2}"#,
    );
    let number = formatter(None, "{}");
    for &m in models.iter().take(limit) {
        let row = el("tr", "");
        let dev = developer(m).strip_prefix('~').unwrap_or(developer(m));
        let initials = dev.chars().take(2).collect::<String>().to_uppercase();
        let badge = el("span", &initials);
        badge.set_class_name("model-logo");
        attr(&badge, "aria-hidden", "true");
        if let Some(src) = logos[dev].as_str() {
            let image = el("img", "");
            for (k, v) in [
                ("alt", ""),
                ("height", "24"),
                ("width", "24"),
                ("loading", "lazy"),
                ("data-fallback", &initials),
            ] {
                attr(&image, k, v)
            }
            attr(&image, "src", &format!("/model-logos/{src}"));
            badge.set_text_content(None);
            append(&badge, &[&image]);
        }
        let id = string(m, "id");
        let a = link(
            string(m, "name"),
            &format!(
                "/model?id={}",
                String::from(js_sys::encode_uri_component(id))
            ),
        );
        attr(&a, "title", id);
        let td = el("td", "");
        append(&td, &[&badge, &a]);
        append(&row, &[&td]);
        let price = |k| {
            num(m, k)
                .map(|v| format!("${}", formatted(&money, v * 1e6)))
                .unwrap_or_else(empty)
        };
        let unit = string(m, "usage_unit");
        let usage = num(m, "weekly_usage")
            .map(|v| {
                if unit == "hours" && v < 1. {
                    "<1 hour".into()
                } else {
                    format!("{} {unit}", formatted(&compact, v))
                }
            })
            .unwrap_or_else(empty);
        for s in [
            usage,
            price("prompt"),
            price("completion"),
            num(m, "context_length")
                .filter(|v| *v > 0.)
                .map(|v| formatted(&number, v))
                .unwrap_or_else(empty),
            num(m, "latency_ms")
                .map(|v| format!("{} ms", v.round()))
                .unwrap_or_else(empty),
            num(m, "throughput_tps")
                .map(|v| format!("{} t/s", formatted(&number, v)))
                .unwrap_or_else(empty),
        ] {
            append(&row, &[&el("td", &s)])
        }
        let age = el("td", "—");
        if let Some(sec) = num(m, "created").filter(|v| *v > 0. && *v < 8.64e12) {
            age.set_text_content(Some(&format!(
                "{}d ago",
                ((Date::now() / 1000. - sec) / 86400.).floor().max(0.)
            )));
            attr(
                &age,
                "title",
                &String::from(Date::new(&(sec * 1000.).into()).to_iso_string())[..10],
            );
        }
        append(&row, &[&age, &el("td", "")]);
        append(&rows, &[&row]);
    }
    let count = models.len();
    get("#total").set_text_content(Some(&format!("{count} models")));
    get("#status").set_text_content(Some(&if count == 0 {
        "No models match these filters.".into()
    } else {
        format!("Showing {} of {count}", count.min(limit))
    }));
    let more = get("#more");
    attr(&more, "data-limit", &limit.to_string());
    more.unchecked_into::<HtmlElement>()
        .set_hidden(limit >= count);
}
fn draw(limit: usize) {
    let order = select("#order").value();
    let (key, dir) = order.split_once(':').unwrap();
    let f = Filter::current();
    MODELS.with_borrow(|models| {
        let mut matches = models.iter().filter(|m| f.matches(m)).collect::<Vec<_>>();
        matches.sort_by(|a, b| compare(a, b, key, dir == "asc"));
        render(&matches, limit)
    })
}
fn reset(_: Event) {
    draw(60)
}
pub(super) fn option(parent: &Element, v: &str, s: &str) {
    let opt = el("option", s);
    attr(&opt, "value", v);
    append(parent, &[&opt])
}
fn control(tag: &str, id: &str, title: &str) -> Element {
    let label = el("label", title);
    label.set_class_name("select-filter");
    let e = el(tag, "");
    e.set_id(id);
    append(&label, &[&e]);
    append(&get("#facets"), &[&label]);
    e
}
fn title(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map(|c| format!("{}{}", c.to_uppercase(), chars.as_str()))
        .unwrap_or_default()
}
fn headers() -> Vec<Element> {
    list(&get(".results table"), "thead tr:first-child > th")
}
fn sort(key: &str, asc: bool) {
    let dir = if asc { "asc" } else { "desc" };
    select("#order").set_value(&format!("{key}:{dir}"));
    for (h, k) in headers().iter().zip(FIELDS) {
        attr(
            h,
            "aria-sort",
            if k != key {
                "none"
            } else if asc {
                "ascending"
            } else {
                "descending"
            },
        )
    }
    draw(60);
}
fn setup(models: Vec<Value>) {
    let field = el("fieldset", "");
    append(&field, &[&el("legend", "Input modalities")]);
    for mode in models
        .iter()
        .flat_map(|m| modes(m, "inputs"))
        .collect::<BTreeSet<_>>()
    {
        let label = el("label", &title(mode));
        let input = el("input", "");
        attr(&input, "type", "checkbox");
        attr(&input, "value", mode);
        label.prepend_with_node_1(&input).unwrap();
        append(&field, &[&label]);
        on(&input, "change", reset)
    }
    append(&get("#facets"), &[&field]);
    let dev = control("select", "developer", "Developer");
    option(&dev, "", "All developers");
    for d in models.iter().map(developer).collect::<BTreeSet<_>>() {
        option(&dev, d, d)
    }
    let ctx = control("select", "minimum-context", "Context length");
    for (v, s) in [
        ("0", "Any length"),
        ("32000", "32K or more"),
        ("128000", "128K or more"),
        ("1000000", "1M or more"),
    ] {
        option(&ctx, v, s)
    }
    for e in [dev, ctx] {
        on(&e, "change", reset)
    }
    let mut cats = vec![
        "all",
        "text",
        "image",
        "video",
        "speech",
        "decisions",
        "embeddings",
        "rerank",
        "transcription",
        "audio",
    ];
    for c in models.iter().flat_map(|m| modes(m, "outputs")) {
        if !cats.contains(&c) {
            cats.push(c)
        }
    }
    for c in cats {
        let count = models
            .iter()
            .filter(|m| c == "all" || modes(m, "outputs").any(|s| s == c))
            .count();
        let tab = el("button", &format!("{} {count}", title(c)));
        attr(&tab, "data-category", c);
        attr(
            &tab,
            "aria-pressed",
            if c == "all" { "true" } else { "false" },
        );
        on(&tab, "click", |e| {
            attr(&get("#tabs [aria-pressed=true]"), "aria-pressed", "false");
            attr(
                &e.current_target().unwrap().unchecked_into(),
                "aria-pressed",
                "true",
            );
            draw(60)
        });
        append(&get("#tabs"), &[&tab]);
    }
    for (k, title, _) in RANGES {
        let input = control("input", &format!("range-{k}"), title);
        for (a, v) in [
            ("type", "number"),
            ("min", "0"),
            ("step", "any"),
            ("placeholder", "Any"),
        ] {
            attr(&input, a, v)
        }
        on(&input, "input", reset)
    }
    let order = get("#order");
    order.set_text_content(None);
    for (h, key) in headers().into_iter().zip(FIELDS) {
        let name = text(&h);
        let b = el("button", &name);
        b.set_class_name("sort-column");
        h.set_text_content(None);
        append(&h, &[&b]);
        on(&b, "click", move |_| {
            let current = select("#order").value();
            let asc = if current.split(':').next() == Some(key) {
                current.ends_with(":desc")
            } else {
                matches!(key, "name" | "prompt" | "completion" | "latency_ms")
            };
            sort(key, asc)
        });
        for (dir, arrow) in [("asc", "↑"), ("desc", "↓")] {
            option(&order, &format!("{key}:{dir}"), &format!("{name} {arrow}"))
        }
    }
    on(&order, "change", |_| {
        let v = select("#order").value();
        let (key, d) = v.split_once(':').unwrap();
        sort(key, d == "asc")
    });
    on(&get("#query"), "input", reset);
    on(&get("#more"), "click", |_| {
        draw(
            get("#more")
                .get_attribute("data-limit")
                .unwrap()
                .parse::<usize>()
                .unwrap()
                + 60,
        )
    });
    if win()
        .match_media("(max-width:760px)")
        .unwrap()
        .is_some_and(|m| m.matches())
    {
        get(".filters details").remove_attribute("open").unwrap()
    }
    if web_sys::UrlSearchParams::new_with_str(&win().location().search().unwrap())
        .unwrap()
        .has("search")
    {
        focus(&get("#query"))
    }
    MODELS.with_borrow_mut(|v| *v = models);
    sort("created", false)
}
async fn load() -> Option<Vec<Value>> {
    let r = JsFuture::from(win().fetch_with_str("/api/models"))
        .await
        .ok()?
        .dyn_into::<web_sys::Response>()
        .ok()?;
    if !r.ok() {
        return None;
    }
    let raw = JsFuture::from(r.text().ok()?).await.ok()?.as_string()?;
    serde_json::from_str(&raw).ok()
}
pub fn start() {
    let fallback = Closure::<dyn FnMut(Event)>::new(|e: Event| {
        if let Some(img) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) {
            if let (Some(parent), Some(initials)) =
                (img.parent_element(), img.get_attribute("data-fallback"))
            {
                parent.set_text_content(Some(&initials))
            }
        }
    });
    get("#rows")
        .add_event_listener_with_callback_and_bool("error", fallback.as_ref().unchecked_ref(), true)
        .unwrap();
    fallback.forget();
    for (i, h) in headers().iter().enumerate().take(8).skip(1) {
        let label = el("label", &text(h));
        let b = el("input", "");
        attr(&b, "type", "checkbox");
        attr(&b, "checked", "");
        label.prepend_with_node_1(&b).unwrap();
        append(&get("#column-options"), &[&label]);
        on(&b, "change", move |e| {
            let checked = e
                .target()
                .unwrap()
                .unchecked_into::<HtmlInputElement>()
                .checked();
            get(".results table")
                .class_list()
                .toggle_with_force(&format!("hide-column-{}", i + 1), !checked)
                .unwrap();
        });
    }
    spawn_local(async {
        if let Some(m) = load().await {
            setup(m)
        } else {
            get("#total").set_text_content(Some("Catalogue unavailable"));
            get("#status").set_text_content(Some("Please reload to try again."))
        }
    })
}

#[test]
fn price_and_performance() {
    use serde_json::json;
    let filter = Filter {
        category: "text".into(),
        dev: "org".into(),
        inputs: vec!["image".into(), "audio".into()],
        limits: [Some(1.), None, None, Some(8.)],
        ..Default::default()
    };
    let mut m = json!({"id":"org/id","outputs":["text"],"inputs":["image","audio"],"prompt":"0.000001","throughput_tps":8});
    assert!(filter.matches(&m));
    for v in [json!(null), json!(-1), json!(0.000002)] {
        m["prompt"] = v;
        assert!(!filter.matches(&m));
    }
    for asc in [false, true] {
        assert_eq!(compare(&json!({}), &m, "prompt", asc), Ordering::Greater)
    }
}
