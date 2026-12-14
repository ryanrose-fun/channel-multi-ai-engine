//! Build the downloadable SDK snippets from their visible code blocks.
use std::{fs, path::Path};

const LANGUAGES: [&str; 5] = ["ts", "py", "go", "cpp", "sh"];

pub fn downloads(dir: &Path, check: bool) -> Result<(), Box<dyn std::error::Error>> {
    let html = fs::read_to_string(dir.join("client-sdks.html"))?;
    for ext in LANGUAGES {
        let name = format!("channel-chat.{ext}");
        let marker = format!("<pre data-download=\"{name}\"><code>");
        let mut matches = html.split(&marker);
        matches.next();
        let source = matches
            .next()
            .and_then(|tail| tail.split_once("</code></pre>"))
            .map(|(s, _)| s)
            .ok_or_else(|| format!("Missing example {name}"))?;
        if matches.next().is_some()
            || !html.contains(&format!("href=\"/docs/examples/{name}\" download"))
            || source.contains('<')
            || !source.contains("CHANNEL_API_KEY")
            || !source.contains("/v1/chat/completions")
        {
            return Err(format!("Invalid example or link for {name}").into());
        }
        let text = source
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
            .replace("\r\n", "\n");
        let path = dir.join("examples").join(&name);
        if fs::read_to_string(&path).ok().as_deref() != Some(&text) {
            if check {
                return Err(format!("Missing or stale example {name}").into());
            }
            fs::write(path, text)?;
        }
    }
    Ok(())
}

#[test]
fn downloadable_snippets_match_the_guide() {
    let dir = std::env::temp_dir().join(format!(
        "channel-guide-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let examples = dir.join("examples");
    fs::create_dir(&examples).unwrap();
    let page = dir.join("client-sdks.html");
    fs::write(
        &page,
        include_str!("../../cloudflare-public/docs/client-sdks.html"),
    )
    .unwrap();
    assert!(downloads(&dir, true).is_err());
    downloads(&dir, false).unwrap();
    downloads(&dir, true).unwrap();
    let cpp = examples.join("channel-chat.cpp");
    assert!(
        fs::read_to_string(&cpp)
            .unwrap()
            .contains("#include <curl/curl.h>")
    );
    fs::write(&cpp, "out of date").unwrap();
    assert!(downloads(&dir, true).is_err());
    assert_eq!(fs::read_to_string(&cpp).unwrap(), "out of date");
    for ext in LANGUAGES {
        fs::remove_file(examples.join(format!("channel-chat.{ext}"))).unwrap();
    }
    fs::remove_file(page).unwrap();
    fs::remove_dir(examples).unwrap();
    fs::remove_dir(dir).unwrap();
}
