use regex::{Captures, Regex};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::LazyLock,
};
use url::Url;

const BASE: &str = "https://example.com/docs/";
const MARKER: &str = "## Additional guide sections";
const GUIDES: [&str; 7] = [
    "quickstart",
    "overview",
    "routing",
    "api-reference",
    "client-sdks",
    "agents",
    "cookbook",
];
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn decode(s: &str) -> String {
    static ENTITY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)&(#(?:x[0-9a-f]+|[0-9]+)|[a-z]+);").unwrap());
    ENTITY
        .replace_all(s, |m: &Captures| {
            let name = m[1].to_ascii_lowercase();
            let c = match name.as_str() {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "copy" => '©',
                "reg" => '®',
                "trade" => '™',
                "pound" => '£',
                "euro" => '€',
                "mdash" => '—',
                "ndash" => '–',
                "hellip" => '…',
                "lsquo" => '‘',
                "rsquo" => '’',
                "ldquo" => '“',
                "rdquo" => '”',
                _ => {
                    let code = if let Some(hex) = name.strip_prefix("#x") {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        name.strip_prefix('#').and_then(|n| n.parse().ok())
                    };
                    return code
                        .and_then(char::from_u32)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| m[0].to_string());
                }
            };
            c.to_string()
        })
        .into_owned()
}

fn fence(code: &str, lang: &str) -> String {
    let max = code
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let ticks = "`".repeat(3.max(max + 1));
    let newline = if code.ends_with('\n') { "" } else { "\n" };
    format!("{ticks}{lang}\n{code}{newline}{ticks}")
}

fn guide(html: &str, base: &Url) -> Result<String> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)<!--.*?-->|<![^>]*>|<(/?)([a-z][\w:-]*)\b([^>]*)>|[^<]+|<").unwrap()
    });
    static HREF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(?:^|\s)href\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#).unwrap()
    });
    let mut out = String::new();
    let mut active = false;
    let mut skip = 0usize;
    let mut pre: Option<String> = None;
    let mut link = None;
    for token in TOKEN.captures_iter(html) {
        if token[0].starts_with("<!") {
            continue;
        }
        let Some(tag) = token.get(2) else {
            if active && skip == 0 {
                pre.as_mut()
                    .unwrap_or(&mut out)
                    .push_str(&decode(&token[0]))
            }
            continue;
        };
        let name = tag.as_str().to_ascii_lowercase();
        let closing = &token[1] == "/";
        if matches!(name.as_str(), "aside" | "script" | "style" | "nav") {
            skip = if closing {
                skip.saturating_sub(1)
            } else {
                skip + 1
            };
            continue;
        }
        if skip > 0 {
            continue;
        }
        if name == "main" {
            active = !closing;
            continue;
        }
        if !active {
            continue;
        }
        if closing {
            if name == "pre"
                && let Some(code) = pre.take()
            {
                out.push_str(&format!("\n\n{}\n", fence(&code, "")))
            }
            if name == "a"
                && let Some(url) = link.take()
            {
                out.push_str(&format!(" ({url})"))
            }
            continue;
        }
        if name == "pre" {
            pre = Some(String::new());
            continue;
        }
        if let Some(code) = pre.as_mut() {
            if name == "br" {
                code.push('\n')
            }
            continue;
        }
        match name.as_str() {
            "h1" | "h2" | "h3" | "h4" => out.push_str(&format!(
                "\n\n{} ",
                "#".repeat((name.as_bytes()[1] - b'0') as usize)
            )),
            "p" | "dd" | "dt" | "tr" | "li" | "br" => out.push('\n'),
            "th" | "td" => out.push_str(" | "),
            "a" => {
                let href = HREF
                    .captures(&token[3])
                    .and_then(|a| {
                        a.iter()
                            .skip(1)
                            .flatten()
                            .next()
                            .map(|v| decode(v.as_str()))
                    })
                    .unwrap_or_default();
                link = Some(base.join(&href)?)
            }
            _ => {}
        }
    }
    Ok(out.trim().to_string())
}

fn examples() -> Result<Vec<String>> {
    let entries: Vec<(String, HashMap<String, String>)> =
        serde_json::from_str(include_str!("../../../guide-samples.json"))?;
    if entries.len() != 7 {
        return Err("Expected seven language examples".into());
    }
    let mut result = vec![];
    for (name, example) in entries {
        let file = example.get("file").ok_or("Missing example filename")?;
        let lang = match file.rsplit('.').next().unwrap() {
            "rs" => "rust",
            "py" => "python",
            "cpp" => "cpp",
            "ts" => "typescript",
            "sh" => "bash",
            "go" => "go",
            _ => "",
        };
        let parts = [
            ("setup", "Setup", ""),
            ("code", file.as_str(), lang),
            ("build", "CMakeLists.txt", "cmake"),
            ("run", "Run", ""),
        ]
        .into_iter()
        .filter_map(|(key, label, syntax)| {
            example
                .get(key)
                .filter(|v| !v.is_empty())
                .map(|v| format!("{label}\n{}", fence(v, syntax)))
        })
        .collect::<Vec<_>>();
        result.push(format!("## {name}\n{}", parts.join("\n\n")))
    }
    Ok(result)
}

fn build(dir: &Path) -> Result<(String, String)> {
    let old = fs::read_to_string(dir.join("llms.txt"))?;
    let curated = old.split(MARKER).next().unwrap().trim_end();
    let mut extra = Vec::new();
    for entry in fs::read_dir(dir)? {
        let p = entry?.path();
        if p.is_file() && p.extension().is_some_and(|e| e == "html") {
            let stem = p.file_stem().unwrap().to_str().ok_or("Invalid page name")?;
            if !GUIDES.contains(&stem) {
                extra.push(stem.to_owned())
            }
        }
    }
    extra.sort();
    let mut pages = GUIDES.to_vec();
    pages.extend(extra.iter().map(String::as_str));
    let mut sections = vec![];
    let mut anchors = HashSet::new();
    let mut groups = HashMap::new();
    let anchor = Regex::new(r#"\bid="([^"]+)""#)?;
    let heading =
        Regex::new(r#"(?is)(?:<section\b[^>]*\bid="([^"]+)"[^>]*>\s*)?<h2\b([^>]*)>(.*?)</h2>"#)?;
    let tags = Regex::new("<[^>]+>")?;
    for &page in &pages {
        let html = fs::read_to_string(dir.join(format!("{page}.html")))?;
        let url = Url::parse(BASE)?.join(page)?;
        sections.push(format!("{url}\n{}", guide(&html, &url)?));
        if page == "quickstart" {
            sections.extend(examples()?)
        }
        if page == "agents" {
            sections.push(format!(
                "## Runnable stock lookup\nstock-lookup.rs\n{}",
                fence(
                    &fs::read_to_string(dir.join("stock-lookup.rs"))?.replace("\r\n", "\n"),
                    "rust"
                )
            ))
        }
        for a in anchor.captures_iter(&html) {
            anchors.insert(format!("{page}#{}", &a[1]));
        }
        let mut links = vec![];
        for h in heading.captures_iter(&html) {
            let id = anchor
                .captures(&h[2])
                .and_then(|a| a.get(1))
                .or_else(|| h.get(1))
                .ok_or_else(|| format!("{page} needs an anchor for {}", &h[3]))?
                .as_str();
            let dest = format!("{url}#{id}");
            if curated.contains(&format!("({dest})")) {
                continue;
            }
            let label = tags
                .replace_all(&h[3], "")
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">");
            links.push(format!("- [{label}]({dest})"));
        }
        if !links.is_empty() {
            groups.insert(page, format!("### {page}\n\n{}", links.join("\n")));
        }
    }
    pages.swap(2, 3);
    let groups = pages
        .into_iter()
        .filter_map(|p| groups.remove(p))
        .collect::<Vec<_>>();
    let index = format!("{curated}\n\n{MARKER}\n\n{}\n", groups.join("\n\n"));
    for link in Regex::new(r"\(https://example\.com/docs/([\w-]+#[\w-]+)\)")?.captures_iter(&index)
    {
        if !anchors.contains(&link[1]) {
            return Err(format!("Missing section {}", &link[1]).into());
        }
    }
    Ok((sections.join("\n\n") + "\n", index))
}
fn main() -> Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cloudflare-public/docs");
    let (full, index) = build(&dir)?;
    let check = std::env::args().any(|s| s == "--check");
    channel_tools::downloads(&dir, check)?;
    for (name, data) in [("llms-full.txt", full), ("llms.txt", index)] {
        let path = dir.join(name);
        if !path.exists() || fs::read_to_string(&path)? != data {
            if check {
                return Err(format!("Outdated {name}").into());
            }
            fs::write(path, &data)?;
        }
        println!("{name} {} bytes", data.len());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn entities_and_code() {
        assert_eq!(decode("&lt;&#65;&#x1f600;&unknown;"), "<A😀&unknown;");
        assert_eq!(fence("```", "rs"), "````rs\n```\n````");
    }
    #[test]
    fn main_content() {
        let html = "<main><nav>hidden</nav><h2>Hello</h2><p><a href='../test'>go</a><pre>x<br>y</pre></main>";
        assert_eq!(
            guide(html, &Url::parse(BASE).unwrap()).unwrap(),
            "## Hello\ngo (https://example.com/test)\n\n```\nx\ny\n```"
        );
    }
}
