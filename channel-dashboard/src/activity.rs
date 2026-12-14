use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
thread_local! {
pub(super) static DAYS:Cell<usize>=const{Cell::new(30)};
static VERSION:Cell<usize>=const{Cell::new(0)};
pub(super) static LOGS:RefCell<Vec<V>>=const{RefCell::new(Vec::new())};
}
#[derive(Default, Debug)]
struct Totals {
    input: i64,
    output: i64,
    cached: i64,
    spend: i64,
    requests: i64,
}
impl Totals {
    fn add(&mut self, r: &V) {
        self.input += n(&r["input"]);
        self.output += n(&r["output"]);
        self.cached += n(&r["cached"]);
        self.spend += n(&r["spend"]);
        self.requests += n(&r["requests"])
    }
    fn tokens(&self) -> i64 {
        self.input + self.output
    }
    fn rate(&self) -> f64 {
        if self.tokens() == 0 {
            0.
        } else {
            self.spend as f64 / self.tokens() as f64
        }
    }
    fn series(&self) -> [f64; 4] {
        [
            self.spend as f64,
            self.requests as f64,
            self.tokens() as f64,
            self.rate(),
        ]
    }
}
pub fn date(day: &str) -> String {
    let opts =
        js_sys::JSON::parse(r#"{"day":"numeric","month":"short","timeZone":"UTC"}"#).unwrap();
    Date::new(&day.into())
        .to_locale_date_string("en-GB", &opts)
        .into()
}
pub fn dates(days: usize) -> Vec<String> {
    let now = Date::now();
    (0..days)
        .rev()
        .map(|i| {
            String::from(Date::new(&(now - i as f64 * 86400000.).into()).to_iso_string())[..10]
                .into()
        })
        .collect()
}
fn breakdown(usage: &[V], field: &str) -> Vec<(String, i64)> {
    let mut data: Vec<(String, i64)> = vec![];
    for r in usage {
        let name = r[field]
            .as_str()
            .filter(|v| !v.is_empty())
            .unwrap_or("Unattributed");
        if let Some((_, total)) = data.iter_mut().find(|(k, _)| k == name) {
            *total += n(&r["spend"])
        } else {
            data.push((name.into(), n(&r["spend"])))
        }
    }
    data.sort_by(|a, b| b.1.cmp(&a.1));
    data
}
fn height(e: &Element, h: f64) {
    let _ = e
        .unchecked_ref::<HtmlElement>()
        .style()
        .set_property("height", &format!("{h}%"));
}
fn draw(d: &V, logs: &[V], days: usize) {
    let usage = rows(&d["usage"]);
    let mut buckets = dates(days)
        .into_iter()
        .map(|day| (day, Totals::default()))
        .collect::<BTreeMap<_, _>>();
    let mut totals = Totals::default();
    for r in usage {
        totals.add(r);
        if let Some(day) = r["day"].as_str().filter(|v| v.len() == 10 && v.is_ascii()) {
            buckets.entry(day.into()).or_default().add(r)
        }
    }
    let dates = buckets.keys().collect::<Vec<_>>();
    let last = dates.last().unwrap();
    set(
        "period-summary",
        &format!(
            "{} to {} {}, UTC, settled usage in GBP",
            date(dates[0]),
            date(last),
            &last[..4]
        ),
    );
    let available = gbp(n(&d["wallet"]["available"]));
    set(
        "wallet",
        &format!(
            "Available {available} · Reserved {}",
            gbp(n(&d["wallet"]["held"]))
        ),
    );
    for id in ["side-balance", "overview-credit"] {
        set(id, &available)
    }
    let cached = if totals.input > 0 {
        format!("{:.1}%", 100. * totals.cached as f64 / totals.input as f64)
    } else {
        "—".into()
    };
    set("cache-rate", &format!("Cached input {cached}"));
    set("metrics", "");
    let cards = [
        (
            "Model spend",
            gbp(totals.spend),
            "Settled usage in GBP".into(),
        ),
        (
            "Requests",
            totals.requests.to_string(),
            "Settled requests".into(),
        ),
        (
            "Tokens",
            totals.tokens().to_string(),
            format!("{} in, {} out", totals.input, totals.output),
        ),
        (
            "Cost per 1M tokens",
            if totals.tokens() > 0 {
                format!("£{:.2}", totals.rate())
            } else {
                "—".into()
            },
            "Blended input and output".into(),
        ),
    ];
    for (i, (name, value, note)) in cards.into_iter().enumerate() {
        let article = el("article", name);
        let bars = el("div", "");
        bars.set_class_name("metric-trend");
        attr(&bars, "aria-hidden", "true");
        let peak = buckets.values().map(|b| b.series()[i]).fold(0., f64::max);
        for b in buckets.values() {
            let bar = el("i", "");
            height(
                &bar,
                if peak > 0. {
                    b.series()[i] / peak * 100.
                } else {
                    0.
                },
            );
            append(&bars, &[&bar])
        }
        append(
            &article,
            &[&el("strong", &value), &el("small", &note), &bars],
        );
        append(&get("metrics"), &[&article])
    }
    for (field, id) in [("model", "model-breakdown"), ("client", "client-breakdown")] {
        set(
            id,
            if usage.is_empty() {
                "No settled usage in this period."
            } else {
                ""
            },
        );
        for (name, amount) in breakdown(usage, field) {
            let div = el("div", "");
            append(&div, &[&el("span", &name), &el("span", &gbp(amount))]);
            append(&get(id), &[&div])
        }
    }
    let peak = buckets.values().map(|t| t.spend).max().unwrap_or(1).max(1);
    set("spend-bars", "");
    set("spend-axis", "");
    for (day, b) in &buckets {
        let bar = el("span", "");
        let title = format!("{day} · {}", gbp(b.spend));
        for k in ["title", "aria-label"] {
            attr(&bar, k, &title)
        }
        if b.spend != 0 {
            bar.set_class_name("has-spend")
        }
        height(&bar, (b.spend as f64 * 100. / peak as f64).max(3.));
        append(&get("spend-bars"), &[&bar])
    }
    let end = dates.len() - 1;
    let mut indexes = vec![0, end / 2, end];
    indexes.dedup();
    for i in indexes {
        append(&get("spend-axis"), &[&el("span", &date(dates[i]))])
    }
    set("latest-requests", "");
    for r in logs.iter().take(5) {
        let tokens = if r["input_tokens"].is_null() {
            "—".into()
        } else {
            format!(
                "{} / {}",
                label(&r["input_tokens"]),
                label(&r["output_tokens"])
            )
        };
        row(
            "latest-requests",
            &[
                label(&r["recorded_at"]),
                label(&r["client"]),
                label(&r["model"]),
                tokens,
                if r["actual"].is_null() {
                    "—".into()
                } else {
                    gbp(n(&r["actual"]))
                },
            ],
        );
    }
    if logs.is_empty() {
        let line = row("latest-requests", &["No requests in this period.".into()]);
        attr(&line.first_element_child().unwrap(), "colspan", "5")
    }
    set(
        "first-request",
        if d["started"] == true {
            "✓  First request sent"
        } else {
            "Send your first request from the playground."
        },
    );
}
pub async fn refresh() -> Result<()> {
    let version = VERSION.get() + 1;
    VERSION.set(version);
    let days = DAYS.get();
    let a = format!("/v1/activity?group_by=model&days={days}");
    let b = format!("/v1/logs?days={days}");
    let result = futures_util::try_join!(read(&a), read(&b));
    if VERSION.get() != version {
        return Ok(());
    }
    let (d, logs) = result?;
    let requests = rows(&logs["logs"]);
    LOGS.with_borrow_mut(|data| *data = requests.to_vec());
    draw(&d, requests, days);
    Ok(())
}
pub fn start() {
    for b in all("[data-days]") {
        on(&b, "click", |e| {
            let target = e.current_target().unwrap().unchecked_into::<Element>();
            if let Some(days) = target
                .get_attribute("data-days")
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|n| *n > 0)
            {
                DAYS.set(days);
                for item in children(&target.parent_element().unwrap(), "[data-days]") {
                    attr(&item, "aria-pressed", &(item == target).to_string())
                }
                report(refresh())
            }
        })
    }
}
#[test]
fn weighted_rate_and_attribution() {
    let data = json!([{"input":5,"output":5,"spend":10,"model":"A"},{"input":60,"output":30,"spend":270,"model":"B"},{"spend":5,"model":"A"}]);
    let mut totals = Totals::default();
    for r in rows(&data) {
        totals.add(r)
    }
    assert_eq!(totals.rate(), 2.85);
    assert_eq!(
        breakdown(rows(&data), "model"),
        vec![("B".into(), 270), ("A".into(), 15)]
    );
    assert_eq!(
        breakdown(rows(&data), "client"),
        vec![("Unattributed".into(), 285)]
    )
}
