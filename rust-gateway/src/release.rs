//! Contract shared by the public release probe and the offline Worker fixture.
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Check {
    Routing,
    Quickstart,
    Claude,
    Guide,
    Authentication,
    Privacy,
    Index,
    LowCost,
}
pub const CHECKS: [Check; 8] = [
    Check::Routing,
    Check::Quickstart,
    Check::Claude,
    Check::Guide,
    Check::Authentication,
    Check::Privacy,
    Check::Index,
    Check::LowCost,
];

impl Check {
    pub fn path(self) -> &'static str {
        match self {
            Self::Routing => "/docs/routing",
            Self::Quickstart => "/docs/quickstart",
            Self::Claude => "/v1/models?provider=anthropic",
            Self::Guide => "/docs/llms-full.txt",
            Self::Authentication => "/v1/embeddings/preview",
            Self::Privacy => "/v1/embeddings/models?data_collection=invalid",
            Self::Index => "/docs/llms.txt",
            Self::LowCost => "/v1/routing/preview",
        }
    }
    pub fn body(self) -> Option<Value> {
        match self {
            Self::Authentication => Some(json!({})),
            Self::LowCost => Some(
                json!({"model":"channel/auto","plugins":[{"id":"auto-router","cost_tier":"low"}],"max_tokens":64,"messages":[{"role":"user","content":"Summarise the order in one sentence."}]}),
            ),
            _ => None,
        }
    }
    pub fn verify(self, status: u16, text: &str, quickstart: &str) -> bool {
        let ok = (200..300).contains(&status);
        let data = || serde_json::from_str::<Value>(text).unwrap_or_default();
        match self {
            Self::Routing => ok && text.contains("routing_decision.can_try_another_provider"),
            Self::Quickstart => {
                ok && ["migrate-openai-client", "first-claude-message"]
                    .iter()
                    .all(|id| text.contains(&format!("id=\"{id}\"")))
            }
            Self::Claude => ok && catalogue(&data(), quickstart) == Some(true),
            Self::Guide => ok && guide(text),
            Self::Authentication => {
                status == 401
                    && data()["error"]
                        .as_str()
                        .is_some_and(|s| s.to_ascii_lowercase().contains("key"))
            }
            Self::Privacy => {
                status == 400
                    && data()["error"]
                        .as_str()
                        .is_some_and(|s| s.contains("data_collection"))
            }
            Self::Index => ok && text.contains("api-reference#preview-an-embedding-batch"),
            Self::LowCost => ok && reconciles(&data(), &self.body().unwrap()) == Some(true),
        }
    }
}
fn catalogue(data: &Value, html: &str) -> Option<bool> {
    let code = html
        .split_once("id=\"first-claude-message\"")?
        .1
        .split("<h2")
        .next()?
        .split_once("<pre><code>")?
        .1
        .split_once("</code>")?
        .0;
    let field = |key: &str| {
        code.lines().find_map(|line| {
            let (name, v) = line.split_once('=')?;
            (name.trim() == key).then_some(v.trim())
        })
    };
    let quoted = |key: &str| {
        field(key)?
            .strip_prefix('\'')?
            .strip_suffix('\'')
            .filter(|s| !s.is_empty())
    };
    let model = quoted("model")?;
    let version = quoted("'anthropic-version'")?;
    let limit = field("max_tokens")?.parse::<u64>().ok()?;
    Some(
        limit > 0
            && data["data"].as_array()?.iter().any(|m| {
                m["id"] == model
                    && m["anthropic_version"] == version
                    && m["endpoints"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == "/v1/messages"))
                    && m["limits"]["max_completion_tokens"]
                        .as_u64()
                        .is_some_and(|n| n >= limit)
            }),
    )
}
fn guide(text: &str) -> bool {
    let mut lines = text
        .lines()
        .skip_while(|line| *line != "## Send a Claude Messages request from PowerShell")
        .skip(1)
        .take_while(|line| !line.starts_with("## "));
    [
        "$base = 'https://app.example.com/v1/messages'",
        "Invoke-RestMethod @params -Uri \"$base/preview\"",
        "$answer = Invoke-RestMethod @params -Uri $base",
    ]
    .iter()
    .all(|expected| lines.any(|line| line.contains(expected)))
}
fn reconciles(v: &Value, body: &Value) -> Option<bool> {
    let routes = v["routes"].as_array()?;
    let d = &v["routing_decision"];
    let prices = d["price_comparison"].as_array()?;
    let input = serde_json::to_vec(&body["messages"])
        .ok()?
        .len()
        .div_ceil(4) as u64;
    let output = body["max_tokens"].as_u64()?;
    if routes.is_empty()
        || routes.len() != prices.len()
        || d["cost_tier"] != "low"
        || d["estimated_input_tokens"] != input
        || d["output_token_budget"] != output
    {
        return Some(false);
    }
    let mut providers = HashSet::new();
    for (route, row) in routes.iter().zip(prices) {
        providers.insert(route["provider"].as_str()?);
        let price = input
            .checked_mul(row["input_usd_nano_per_token"].as_u64()?)?
            .checked_add(output.checked_mul(row["output_usd_nano_per_token"].as_u64()?)?)?;
        if !route["model"].is_string()
            || row["model"] != route["model"]
            || row["provider"] != route["provider"]
            || row["estimated_cost_usd_nano"] != price
        {
            return Some(false);
        }
    }
    Some(d["can_try_another_provider"] == (providers.len() > 1))
}
