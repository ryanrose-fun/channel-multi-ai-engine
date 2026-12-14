use super::*;
use url::Url;
pub fn stats(section: &str, id: &str, model: &Value, range: &str) -> Option<Url> {
    let dataset = match section {
        "throughput" => "throughput-comparison",
        "e2e" => "latency-e2e-comparison",
        "toolErrors" => "tool-call-error-rate",
        "structuredErrors" => "structured-output-error-rate",
        "providers" => "endpoint",
        "providerUptime" => "uptime-recent",
        "pricing" => "effective-pricing",
        "listed" => "listed-pricing",
        "uptime" => "model-uptime-recent",
        "benchmarks" => "benchmark-scores",
        "apps" => "top-apps-for-model",
        "activity" => "model-activity",
        _ => return None,
    };
    let mut u = Url::parse("https://openrouter.ai/api/frontend/v1/public/stats/")
        .ok()?
        .join(dataset)
        .ok()?;
    let mut parts = field(model, "canonical_slug").unwrap_or(id).split(':');
    let mut q = u.query_pairs_mut();
    q.append_pair("permaslug", parts.next()?);
    if !section.ends_with("Errors") {
        q.append_pair(
            "variant",
            id.rsplit_once(':')
                .map(|p| p.1)
                .or_else(|| parts.next())
                .unwrap_or("standard"),
        );
    }
    if history(section) {
        q.append_pair("timeRange", if range == "3d" { "3d" } else { "1w" });
    }
    if matches!(section, "pricing" | "listed") {
        q.append_pair("shape", "chart").append_pair(
            "range",
            match range {
                "3d" | "1w" | "1m" | "3m" | "1y" | "all" => range,
                _ => "3m",
            },
        );
    }
    drop(q);
    Some(u)
}
fn history(s: &str) -> bool {
    matches!(s, "throughput" | "e2e" | "toolErrors" | "structuredErrors")
}
pub fn project(section: &str, data: &Value) -> Option<Value> {
    if history(section) && !data.is_array() {
        return None;
    }
    let (list, fields): (&Value, &[(&str, &str)]) = match section {
        "providers" => (
            data,
            &[
                ("id", "id"),
                ("quantization", "quantization"),
                ("prices", "display_pricing"),
                ("stats", "stats"),
            ],
        ),
        "apps" => (
            &data["top_apps"],
            &[("requests", "total_requests"), ("tokens", "total_tokens")],
        ),
        _ => return Some(data.clone()),
    };
    if list.is_null() {
        return Some(json!([]));
    }
    Some(Value::Array(
        list.as_array()?
            .iter()
            .map(|e| {
                let mut row = json!({});
                for &(out, k) in fields {
                    if let Some(v) = e.get(k) {
                        row[out] = v.clone()
                    }
                }
                if section == "providers" {
                    for (out, a, b) in [
                        ("name", "provider_display_name", "provider_name"),
                        ("region", "declared_region", "provider_region"),
                    ] {
                        if let Some(v) = e
                            .get(a)
                            .filter(|v| !v.is_null() && *v != "")
                            .or_else(|| e.get(b))
                        {
                            row[out] = v.clone()
                        }
                    }
                } else if let Some(v) = e["app"].get("title") {
                    row["name"] = v.clone()
                }
                row
            })
            .collect(),
    ))
}
