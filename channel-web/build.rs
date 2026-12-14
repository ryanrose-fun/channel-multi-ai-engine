use scraper::{Html, Selector};
use std::{fs, path::Path};
fn main() {
    let logos = "../cloudflare-public/model-logos.js";
    println!("cargo:rerun-if-changed={logos}");
    let raw = fs::read_to_string(logos).unwrap();
    let map: serde_json::Value = serde_json::from_str(
        raw.trim()
            .trim_start_matches("const modelLogos = ")
            .trim_end_matches(';'),
    )
    .unwrap();
    fs::write(
        Path::new(&std::env::var("OUT_DIR").unwrap()).join("logos.json"),
        map.to_string(),
    )
    .unwrap();
    let dir = Path::new("../cloudflare-public/docs");
    println!("cargo:rerun-if-changed={}", dir.display());
    let select = |s| Selector::parse(s).unwrap();
    let nav = select("body > nav a");
    let section = select("article section");
    let title = select("h2,h3");
    let summary = select("p,dd");
    let home = Html::parse_document(&fs::read_to_string(dir.join("quickstart.html")).unwrap());
    let mut rows = vec![];
    for a in home.select(&nav) {
        let url = a.attr("href").unwrap();
        let Some(page) = url.strip_prefix("/docs/") else {
            continue;
        };
        assert!(!page.contains('/'));
        let html =
            Html::parse_document(&fs::read_to_string(dir.join(format!("{page}.html"))).unwrap());
        for s in html.select(&section) {
            let name = s
                .select(&title)
                .next()
                .unwrap_or(a)
                .text()
                .collect::<String>();
            let text = s
                .select(&summary)
                .next()
                .map(|p| p.text().collect::<String>())
                .unwrap_or_default();
            let link = format!("{}#{}", url, s.attr("id").unwrap_or_default());
            rows.push((name, link, text))
        }
    }
    assert!(!rows.is_empty());
    fs::write(
        Path::new(&std::env::var("OUT_DIR").unwrap()).join("sections.json"),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
}
