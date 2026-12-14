//! Read public docs and catalogue data, with optional routing preview only.
use channel_gateway::release::{CHECKS, Check};
use reqwest::{Client, Url, redirect::Policy};
use std::{env, process::ExitCode, time::Duration};

fn origin(name: &str, default: &str) -> Result<Url, String> {
    let url = Url::parse(&env::var(name).unwrap_or_else(|_| default.into()))
        .map_err(|_| format!("Invalid {name}"))?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(format!("{name} must be an HTTPS origin"));
    }
    Ok(url)
}
#[tokio::main]
async fn main() -> Result<ExitCode, String> {
    let site = origin("CHANNEL_SITE_ORIGIN", "https://example.com")?;
    let api = origin("CHANNEL_APP_ORIGIN", "https://app.example.com")?;
    let key = env::var("CHANNEL_API_KEY").ok().filter(|s| !s.is_empty());
    if key.is_some() && api.host_str() == Some("app.example.com") {
        return Err("Set CHANNEL_APP_ORIGIN before using CHANNEL_API_KEY".into());
    }
    let http = Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut passed = true;
    let mut quickstart = String::new();
    for check in CHECKS {
        let origin = if check.path().starts_with("/docs/") {
            &site
        } else {
            &api
        };
        let url = origin.join(check.path()).map_err(|e| e.to_string())?;
        let mut req = match check.body() {
            Some(body) => http.post(url).json(&body),
            None => http.get(url),
        };
        if check == Check::LowCost {
            let Some(secret) = &key else {
                println!("SKIP authenticated routing preview (CHANNEL_API_KEY unavailable)");
                continue;
            };
            req = req.bearer_auth(secret);
        }
        let response = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("FAIL {check:?} {e}");
                passed = false;
                continue;
            }
        };
        let status = response.status().as_u16();
        let text = match response.text().await {
            Ok(text) => text,
            Err(e) => {
                eprintln!("FAIL {check:?} {e}");
                passed = false;
                continue;
            }
        };
        if check.verify(status, &text, &quickstart) {
            println!("PASS {check:?}");
        } else {
            eprintln!("FAIL {check:?} (HTTP {status})");
            passed = false;
        }
        if check == Check::Quickstart && (200..300).contains(&status) {
            quickstart = text;
        }
    }
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
