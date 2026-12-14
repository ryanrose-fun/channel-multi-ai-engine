use super::catalogue::{formatted, formatter, modes, option};
use super::*;
use js_sys::{Date, Promise};
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen_futures::future_to_promise;
use web_sys::HtmlSelectElement;
const SECTIONS: [&str; 10] = [
    "Providers",
    "Pricing",
    "Performance",
    "Uptime",
    "Benchmarks",
    "Apps",
    "Activity",
    "Documentation",
    "FAQ",
    "Explore",
];
thread_local! {
static CACHE:RefCell<HashMap<String,Promise>>=RefCell::new(HashMap::new());
static FORMAT:js_sys::Function=formatter(Some("en"),r#"{"maximumFractionDigits":5}"#);
}
fn id() -> String {
    web_sys::UrlSearchParams::new_with_str(&win().location().search().unwrap())
        .unwrap()
        .get("id")
        .unwrap_or_default()
}
fn encode(s: &str) -> String {
    js_sys::encode_uri_component(s).into()
}
type Outcome<T> = Result<T, String>;
async fn read(section: &str, range: &str) -> Outcome<Value> {
    let mut url = format!("/api/model?id={}", encode(&id()));
    if !section.is_empty() {
        url.push_str(&format!("&section={section}"))
    }
    if !range.is_empty() {
        url.push_str(&format!("&range={}", encode(range)))
    }
    if section == "explore" {
        url = "/api/models".into()
    }
    let future = CACHE.with_borrow_mut(|c| {
        c.entry(url.clone())
            .or_insert_with(|| {
                let request = win().fetch_with_str(&url);
                future_to_promise(async move {
                    let r = JsFuture::from(request)
                        .await?
                        .dyn_into::<web_sys::Response>()?;
                    if !r.ok() {
                        return Err(JsValue::from(r.status()));
                    }
                    JsFuture::from(r.text()?).await
                })
            })
            .clone()
    });
    let response = JsFuture::from(future.clone()).await;
    if let Ok(raw) = &response
        && let Some(s) = raw.as_string()
        && let Ok(value) = serde_json::from_str(&s)
    {
        return Ok(value);
    }
    CACHE.with_borrow_mut(|c| {
        if c.get(&url)
            .is_some_and(|pending| js_sys::Object::is(pending, &future))
        {
            c.remove(&url);
        }
    });
    Err(if section == "explore" {
        "Catalogue unavailable."
    } else if response.err().and_then(|v| v.as_f64()) == Some(404.) {
        "Model not found."
    } else {
        "Could not load these figures."
    }
    .into())
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn label(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Null => "—".into(),
        _ => v.to_string(),
    }
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| s(v).parse().ok())
        .filter(|x| x.is_finite())
}
fn fmt(n: Option<f64>, unit: &str) -> String {
    n.filter(|v| v.is_finite())
        .map(|v| FORMAT.with(|f| formatted(f, v)) + unit)
        .unwrap_or("—".into())
}
fn money(n: Option<f64>) -> String {
    if n.is_some_and(|v| v >= 0.) {
        format!("${}", fmt(n, ""))
    } else {
        "—".into()
    }
}
fn million(v: &Value) -> String {
    money(number(v).map(|x| x * 1e6))
}
fn block(class: &str) -> Element {
    let div = el("div", "");
    div.set_class_name(class);
    div
}
fn clear(e: &Element) {
    e.set_text_content(None)
}
fn facts(items: &[(&str, String)]) -> Element {
    let grid = block("facts");
    for (name, v) in items {
        let card = block("fact");
        append(&card, &[&el("small", name), &el("strong", v)]);
        append(&grid, &[&card]);
    }
    grid
}
fn table(headers: &[&str], data: Vec<Vec<String>>) -> Element {
    if data.is_empty() {
        return el("p", "No reported data for this model.");
    }
    let wrap = block("scroll");
    let t = el("table", "");
    let head = el("thead", "");
    let h = el("tr", "");
    let body = el("tbody", "");
    for name in headers {
        append(&h, &[&el("th", name)])
    }
    for items in data {
        let row = el("tr", "");
        for item in items {
            append(&row, &[&el("td", &item)])
        }
        append(&body, &[&row])
    }
    append(&head, &[&h]);
    append(&t, &[&head, &body]);
    append(&wrap, &[&t]);
    wrap
}
fn selector(parent: &Element, title: &str, choices: &[(&str, &str)]) -> HtmlSelectElement {
    let wrapper = el("label", &format!("{title} "));
    let select = el("select", "");
    for (k, t) in choices {
        option(&select, k, t)
    }
    append(&wrapper, &[&select]);
    append(parent, &[&wrapper]);
    select.unchecked_into()
}
fn svg(name: &str) -> Element {
    doc()
        .create_element_ns(Some("http://www.w3.org/2000/svg"), name)
        .unwrap()
}
type Points = Vec<(String, f64)>;
fn short(d: &str) -> String {
    d.chars().take(10).collect()
}
fn chart(title: &str, points: &Points, unit: &str) -> Element {
    let b = el("figure", "");
    b.set_class_name("chart");
    append(&b, &[&el("figcaption", title)]);
    let mut data = points
        .iter()
        .map(|(d, y)| (Date::parse(d), *y, d))
        .filter(|(x, y, _)| x.is_finite() && y.is_finite())
        .collect::<Vec<_>>();
    data.sort_by(|a, b| a.0.total_cmp(&b.0));
    if data.is_empty() {
        append(&b, &[&el("p", "No history reported.")]);
        return b;
    }
    let first = data[0];
    let last = data[data.len() - 1];
    let lo = data.iter().map(|r| r.1).fold(f64::INFINITY, f64::min);
    let hi = data.iter().map(|r| r.1).fold(f64::NEG_INFINITY, f64::max);
    let span = |v: f64| if v == 0. { 1. } else { v };
    let coords = data
        .iter()
        .map(|(x, y, _)| {
            format!(
                "{},{}",
                4. + 692. * (x - first.0) / span(last.0 - first.0),
                150. - 140. * (y - lo) / span(hi - lo)
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let graph = svg("svg");
    attr(&graph, "viewBox", "0 0 700 160");
    attr(&graph, "preserveAspectRatio", "none");
    attr(&graph, "aria-hidden", "true");
    let line = svg("polyline");
    attr(&line, "points", &coords);
    attr(&line, "fill", "none");
    attr(&line, "stroke", "#00eff1");
    attr(&line, "stroke-width", "2");
    append(&graph, &[&line]);
    if data.len() == 1 {
        let dot = svg("circle");
        for (k, v) in [("cx", "4"), ("cy", "150"), ("r", "4"), ("fill", "#00eff1")] {
            attr(&dot, k, v)
        }
        append(&graph, &[&dot])
    }
    append(
        &b,
        &[
            &graph,
            &el(
                "small",
                &format!(
                    "{} – {} · Range {} – {}",
                    short(first.2),
                    short(last.2),
                    fmt(Some(lo), unit),
                    fmt(Some(hi), unit)
                ),
            ),
        ],
    );
    b
}
fn points(data: &Value, x: &str, y: &str) -> Points {
    rows(data)
        .iter()
        .filter_map(|r| Some((s(&r[x]).into(), number(&r[y])?)))
        .collect()
}
fn join(v: &Value, k: &str) -> String {
    modes(v, k).collect::<Vec<_>>().join(", ")
}
fn header(m: &Value) {
    let id = id();
    let name = s(&m["name"]);
    doc().set_title(&format!("{name} · Channel"));
    let h = el("h1", name);
    let logos: Value =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/logos.json"))).unwrap();
    if let Some(src) = logos[id.split('/').next().unwrap_or("").trim_start_matches('~')].as_str() {
        let img = el("img", "");
        attr(&img, "src", &format!("/model-logos/{src}"));
        attr(&img, "alt", "");
        h.prepend_with_node_1(&img).unwrap()
    }
    let copy = el("button", "Copy ID");
    on(&copy, "click", |e| {
        let button = e.current_target().unwrap().unchecked_into::<Element>();
        spawn_local(async move {
            button.set_text_content(Some(
                if JsFuture::from(win().navigator().clipboard().write_text(&self::id()))
                    .await
                    .is_ok()
                {
                    "Copied"
                } else {
                    "Select the ID to copy"
                },
            ))
        })
    });
    let overview = get("#overview");
    clear(&overview);
    append(
        &overview,
        &[
            &h,
            &el("code", &id),
            &copy,
            &link("Compare", "#explore"),
            &link("API", "#documentation"),
            &link("Build a request", &format!("/?request={}", encode(&id))),
        ],
    );
    if let Some(slug) = m["hugging_face_id"].as_str().filter(|v| !v.is_empty()) {
        append(
            &overview,
            &[&link(
                "Model weights ↗",
                &format!("https://huggingface.co/{slug}"),
            )],
        )
    }
    let arch = &m["architecture"];
    let date = number(&m["created"])
        .filter(|v| *v > 0.)
        .map(|v| {
            String::from(Date::new(&(v * 1000.).into()).to_locale_date_string(
                "en-GB",
                &js_sys::JSON::parse(r#"{"dateStyle":"medium"}"#).unwrap(),
            ))
        })
        .unwrap_or("—".into());
    append(
        &overview,
        &[
            &el("p", s(&m["description"])),
            &facts(&[
                (
                    "Modalities",
                    format!(
                        "{} → {}",
                        join(arch, "input_modalities"),
                        join(arch, "output_modalities")
                    ),
                ),
                (
                    "Input / output per 1M tokens",
                    format!(
                        "{} / {}",
                        million(&m["pricing"]["prompt"]),
                        million(&m["pricing"]["completion"])
                    ),
                ),
                (
                    "Context window",
                    fmt(number(&m["context_length"]), " tokens"),
                ),
                ("Released", date),
            ]),
        ],
    );
}
fn uptime(d: &Value) -> Option<f64> {
    let (sum, minutes) = rows(d)
        .iter()
        .filter_map(|day| Some((number(&day["uptime"])?, number(&day["judgedMinutes"])?)))
        .filter(|(_, m)| *m > 0.)
        .fold((0., 0.), |(sum, min), (u, m)| (sum + u * m, min + m));
    (minutes > 0.).then_some(sum / minutes)
}
fn pick(root: &Element, index: usize) -> String {
    list(root, "select")[index]
        .unchecked_ref::<HtmlSelectElement>()
        .value()
}
fn providers(v: &Element, data: &Value, history: &Value, full: bool) {
    let q = pick(v, 0);
    let p = pick(v, 1);
    let mut names = vec!["Provider"];
    if full {
        names.extend(["Listed prices", "Quantization", "Region", "Uptime · 3 days"])
    }
    names.extend(["Latency", "Throughput", "Requests sampled"]);
    let lines = rows(data)
        .iter()
        .filter(|r| q.is_empty() || r["quantization"] == q)
        .map(|r| {
            let mut row = vec![label(&r["name"])];
            if full {
                let prices = rows(&r["prices"])
                    .iter()
                    .map(|t| {
                        format!(
                            "{} {} {}",
                            s(&t["sku_label"]),
                            money(
                                number(&t["price"])
                                    .zip(number(&t["displayMultiplier"]))
                                    .map(|(a, b)| a * b)
                            ),
                            s(&t["unitLabel"])
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                row.extend([
                    prices,
                    label(&r["quantization"]),
                    label(&r["region"]),
                    fmt(uptime(&history[label(&r["id"])]), "%"),
                ])
            }
            let stats = &r["stats"];
            row.extend([
                fmt(number(&stats[format!("p{p}_latency")]), " ms"),
                fmt(number(&stats[format!("p{p}_throughput")]), " tok/s"),
                fmt(number(&stats["request_count"]), ""),
            ]);
            row
        })
        .collect();
    let result = v.query_selector(".provider-results").unwrap().unwrap();
    clear(&result);
    append(&result, &[&table(&names, lines)])
}
type Series = Vec<(String, Points)>;
fn series(
    parent: &Element,
    items: Series,
    caption: &str,
    suffix: &'static str,
    unit: &'static str,
    empty: &str,
) {
    clear(parent);
    if items.is_empty() {
        parent.set_text_content(Some(empty));
        return;
    }
    let choices = selector(parent, caption, &[]);
    for (i, (name, _)) in items.iter().enumerate() {
        option(&choices, &i.to_string(), name)
    }
    let plot = block("");
    append(parent, &[&plot]);
    let render = move |i: usize| {
        if let Some((name, pts)) = items.get(i) {
            clear(&plot);
            append(&plot, &[&chart(&format!("{name}{suffix}"), pts, unit)])
        }
    };
    render(0);
    let cb = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
        render(
            e.target()
                .unwrap()
                .unchecked_into::<HtmlSelectElement>()
                .selected_index() as usize,
        )
    });
    choices.set_onchange(Some(cb.into_js_value().unchecked_ref()));
}
fn history_points(d: &Value, scale: f64) -> HashMap<String, Points> {
    let mut series: HashMap<String, Points> = HashMap::new();
    for row in rows(d) {
        let mut x = s(&row["x"]).replacen(' ', "T", 1);
        if x.split_once('T')
            .is_some_and(|(_, t)| t.chars().all(|c| c.is_ascii_digit() || c == ':'))
        {
            x.push('Z')
        }
        let ms = Date::parse(&x);
        if !ms.is_finite() {
            continue;
        }
        let stamp = String::from(Date::new(&ms.into()).to_iso_string());
        if let Some(obj) = row["y"].as_object() {
            for (provider, val) in obj {
                if let Some(n) = val.as_f64().filter(|n| *n >= 0.) {
                    series
                        .entry(provider.clone())
                        .or_default()
                        .push((stamp.clone(), n * scale))
                }
            }
        }
    }
    series
}
fn histories(area: &Element, period: String, data: Rc<Value>) {
    clear(area);
    for (key, title, unit, scale) in [
        ("throughput", "Throughput · P50", " tok/s", 1.),
        ("e2e", "End-to-end latency · P50", " s", 0.001),
        ("toolErrors", "Tool call error rate", "%", 1.),
        ("structuredErrors", "Structured output error rate", "%", 1.),
    ] {
        let card = el("section", "");
        let body = block("");
        append(&body, &[&el("p", "Loading history…")]);
        append(&card, &[&el("h3", title), &body]);
        append(area, &[&card]);
        let period = period.clone();
        let data = data.clone();
        spawn_local(async move {
            if let Ok(d) = read(key, &period).await {
                let mut items = history_points(&d, scale)
                    .into_iter()
                    .map(|(id, pts)| {
                        let name = rows(&data)
                            .iter()
                            .find(|r| label(&r["id"]) == id)
                            .and_then(|r| r["name"].as_str())
                            .unwrap_or(&id);
                        (name.to_string(), pts)
                    })
                    .collect::<Series>();
                items.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
                series(
                    &body,
                    items,
                    "Endpoint",
                    "",
                    unit,
                    "No observations in this period.",
                );
            } else {
                clear(&body);
                let button = el("button", "Retry");
                attr(&button, "data-history", "retry");
                append(&body, &[&el("p", "History could not be loaded."), &button]);
            }
        });
    }
}
fn price_series(d: &Value, listed: bool, side: &str) -> Series {
    if listed {
        return rows(&d["series"])
            .iter()
            .map(|v| (label(&v["providerName"]), points(&v[side], "at", "value")))
            .collect();
    }
    d["endpointNames"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, name)| {
            let pts = rows(&d[format!("{side}ChartData")])
                .iter()
                .filter_map(|r| Some((s(&r["x"]).into(), number(&r["y"][id])?)))
                .collect();
            (label(name), pts)
        })
        .collect()
}
fn prices(v: &Element) {
    let mode = pick(v, 0);
    let side = pick(v, 1);
    let range = pick(v, 2);
    let box_ = v.query_selector(".price-history").unwrap().unwrap();
    let target = block("");
    clear(&box_);
    append(&box_, &[&target]);
    spawn_local(async move {
        match read(&mode, &range).await {
            Ok(d) => series(
                &target,
                price_series(&d, mode == "listed", &side),
                "Provider",
                " · USD per million tokens",
                " USD",
                "No price history reported.",
            ),
            Err(_) => target.set_text_content(Some("Price history is temporarily unavailable.")),
        }
    })
}
fn pricing(v: &Element, d: &Value) {
    append(
        v,
        &[&facts(&[
            (
                "Weighted input / 1M",
                money(number(&d["weightedInputPrice"])),
            ),
            (
                "Weighted output / 1M",
                money(number(&d["weightedOutputPrice"])),
            ),
        ])],
    );
    selector(
        v,
        "History",
        &[("pricing", "Effective"), ("listed", "Listed")],
    );
    selector(v, "Price", &[("input", "Input"), ("output", "Output")]);
    selector(
        v,
        "Period",
        &["3m", "1m", "1w", "3d", "1y", "all"].map(|k| (k, k)),
    );
    append(
        v,
        &[
            &block("price-history"),
            &table(
                &[
                    "Provider",
                    "Effective input / 1M",
                    "Effective output / 1M",
                    "Cache hit rate",
                ],
                rows(&d["providerSummaries"])
                    .iter()
                    .map(|p| {
                        vec![
                            label(&p["providerName"]),
                            money(number(&p["effectiveInputPrice"])),
                            money(number(&p["effectiveOutputPrice"])),
                            fmt(number(&p["cacheHitRate"]).map(|n| n * 100.), "%"),
                        ]
                    })
                    .collect(),
            ),
        ],
    );
    prices(v);
}
async fn provider_view(v: &Element, full: bool) -> Outcome<()> {
    let (data, history) = futures_util::join!(read("providers", ""), read("providerUptime", ""));
    let data = Rc::new(data?);
    let history = history.unwrap_or_default();
    let controls = block("provider-controls");
    if !full {
        let history_controls = block("history-controls");
        let area = block("history-grid");
        append(v, &[&history_controls, &area]);
        selector(
            &history_controls,
            "History",
            &[("1w", "Past week"), ("3d", "Past 3 days")],
        );
        histories(&area, "1w".into(), data.clone());
        let providers = data.clone();
        let refresh = move |target: Element| {
            let area = target.query_selector(".history-grid").unwrap().unwrap();
            histories(&area, pick(&target, 0), providers.clone())
        };
        let cb = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
            let target = e.target().unwrap().unchecked_into::<Element>();
            if target.has_attribute("data-history")
                || target.closest(".history-controls").unwrap().is_some() && e.type_() == "change"
            {
                refresh(e.current_target().unwrap().unchecked_into())
            }
        });
        let f = cb.into_js_value();
        for name in ["change", "click"] {
            v.add_event_listener_with_callback(name, f.unchecked_ref())
                .unwrap()
        }
    }
    let mut choices = vec![("", "All")];
    for item in rows(&data) {
        let x = s(&item["quantization"]);
        if !choices.contains(&(x, x)) {
            choices.push((x, x))
        }
    }
    selector(&controls, "Quantization", &choices);
    selector(
        &controls,
        "Percentile",
        &[
            ("50", "P50"),
            ("75", "P75"),
            ("90", "P90"),
            ("95", "P95"),
            ("99", "P99"),
        ],
    );
    append(&controls, &[&block("provider-results")]);
    append(v, &[&controls]);
    providers(&controls, &data, &history, full);
    let cb = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
        providers(
            &e.current_target().unwrap().unchecked_into(),
            &data,
            &history,
            full,
        )
    });
    controls
        .add_event_listener_with_callback("change", cb.into_js_value().unchecked_ref())
        .unwrap();
    Ok(())
}
async fn render(section: &str, v: &Element, record: &Value) -> Outcome<()> {
    let m = &record["model"];
    match section{
"Providers"|"Performance"=>provider_view(v,section=="Providers").await?,
"Pricing"=>pricing(v,&read("pricing","").await?),
"Uptime"=>{
let d=read("uptime","").await?;
append(v,&[&facts(&[("Uptime · 3 days",fmt(number(&d["uptime"]),"%")),("Availability · 3 days",fmt(number(&d["availability"]),"%"))])]);
for (title,k,val) in [("Availability · last 3 days","hourly","availability"),("Availability · last 24 hours","buckets","availability"),("Availability without routing","buckets","availabilityWithoutRouting")]{
append(v,&[&chart(title,&points(&d[k],"timestamp",val),"%")])
}
}
"Benchmarks"=>append(v,&[&table(&["Provider","Benchmark","Score","Runs"],rows(&read("benchmarks","").await?["scores"]).iter().map(|x|vec![if s(&x["display_name"]).is_empty(){label(&x["provider_name"])}else{label(&x["display_name"])},label(&x["benchmark_type"]),fmt(number(&x["score"]),""),fmt(number(&x["run_count"]),"")]).collect())]),
"Apps"=>append(v,&[&table(&["App","Requests","Tokens"],rows(&read("apps","").await?).iter().map(|x|vec![label(&x["name"]),fmt(number(&x["requests"]),""),fmt(number(&x["tokens"]),"")]).collect())]),
"Activity"=>{
let d=read("activity","").await?;
let data=&d["analytics"];
let unit=record["unit"].as_str().unwrap_or("tokens");
append(v,&[&facts(&[("Weekly usage",fmt(number(&record["weeklyUsage"]),&format!(" {unit}")))]),&chart("Requests by day",&points(data,"date","count"),""),&table(&["Date","Requests","Input tokens","Output tokens"],rows(data).iter().map(|x|vec![short(s(&x["date"])),fmt(number(&x["count"]),""),fmt(number(&x["total_prompt_tokens"]),""),fmt(number(&x["total_completion_tokens"]),"")]).collect())])
}
"Documentation"=>{
let params=join(m,"supported_parameters");
append(v,&[&el("p","Model identifier"),&el("pre",&id()),&el("h3","Supported parameters"),&el("p",if params.is_empty(){"No parameters reported."}else{&params}),&link("Channel API quickstart","/docs/quickstart")])
}
"FAQ"=>for (q,a) in [("What inputs does this model accept?",join(&m["architecture"],"input_modalities")),("What is the context window?",fmt(number(&m["context_length"])," tokens")),("Where do the figures come from?","The model catalogue is stored in Channel. Provider statistics, app activity and benchmarks are reported by OpenRouter.".into())]{
let item=el("details","");append(&item,&[&el("summary",q),&el("p",if a.is_empty(){"Unreported"}else{&a})]);append(v,&[&item])
},
_=>{
let data=read("explore","").await?;
let selected=id();
let models=std::iter::once(m).chain(rows(&data).iter().filter(|row|s(&row["id"])!=selected&&modes(row,"outputs").any(|o|modes(&m["architecture"],"output_modalities").any(|a|o==a)))).collect::<Vec<_>>();
let grid=table(&["Compare models","Context","Input / 1M","Output / 1M"],models.iter().map(|r|{
let price=|k:&str|million(if r["pricing"][k].is_null(){&r[k]}else{&r["pricing"][k]});
vec![label(&r["name"]),fmt(number(&r["context_length"]),""),price("prompt"),price("completion")]
}).collect());
for (cell,item) in list(&grid,"tbody td:first-child").iter().zip(models).skip(1){
clear(cell);append(cell,&[&link(s(&item["name"]),&format!("/model?id={}",encode(s(&item["id"]))))])
}
append(v,&[&grid])
}
}
    Ok(())
}
fn show(record: Rc<Value>) {
    let hash = win().location().hash().unwrap_or_default();
    let section = SECTIONS
        .into_iter()
        .find(|s| hash == format!("#{}", s.to_lowercase()))
        .unwrap_or("Providers");
    for a in list(&get("#sections"), "a") {
        if text(&a) == section {
            attr(&a, "aria-current", "page")
        } else {
            a.remove_attribute("aria-current").unwrap()
        }
    }
    let panel = get("#panel");
    clear(&panel);
    let v = block("");
    let loading = el("p", "Loading…");
    append(&panel, &[&el("h2", section), &loading, &v]);
    spawn_local(async move {
        let outcome = render(section, &v, &record).await;
        loading.remove();
        if let Err(msg) = outcome {
            clear(&v);
            let retry = el("button", "Retry");
            attr(&retry, "data-retry", "");
            append(&v, &[&el("p", &msg), &retry])
        }
    })
}
pub fn start() {
    spawn_local(async {
        let record = match read("", "").await {
            Ok(d) => Rc::new(d),
            Err(msg) => {
                let overview = get("#overview");
                clear(&overview);
                append(
                    &overview,
                    &[&el("h1", &msg), &link("Browse models", "/models")],
                );
                return;
            }
        };
        header(&record["model"]);
        for name in SECTIONS {
            append(
                &get("#sections"),
                &[&link(name, &format!("#{}", name.to_lowercase()))],
            )
        }
        let state = record.clone();
        on(&win(), "hashchange", move |_| show(state.clone()));
        let state = record.clone();
        on(&get("#panel"), "click", move |e| {
            if e.target()
                .unwrap()
                .unchecked_into::<Element>()
                .has_attribute("data-retry")
            {
                show(state.clone())
            }
        });
        on(&get("#panel"), "change", |e| {
            let target = e.target().unwrap().unchecked_into::<Element>();
            if target.closest(".price-history").unwrap().is_none()
                && text(&get("#panel h2")) == "Pricing"
            {
                prices(&get("#panel > div"))
            }
        });
        show(record)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn weighted_uptime() {
        assert_eq!(
            uptime(
                &json!([{"uptime":100,"judgedMinutes":3},{"uptime":0,"judgedMinutes":1},{"uptime":null,"judgedMinutes":2}])
            ),
            Some(75.)
        );
        assert_eq!(uptime(&json!([{"uptime":0,"judgedMinutes":0}])), None);
    }
    #[test]
    fn history_shapes() {
        let d = json!({"endpointNames":{"abc":"Example"},"inputChartData":[{"x":"day","y":{"abc":"0.12"}},{"x":"missing","y":{}}]});
        let listed =
            json!({"series":[{"providerName":"Example","output":[{"at":"day","value":0.12}]}]});
        let expected = vec![("Example".to_string(), vec![("day".to_string(), 0.12)])];
        assert_eq!(price_series(&d, false, "input"), expected);
        assert_eq!(price_series(&listed, true, "output"), expected);
    }
}
