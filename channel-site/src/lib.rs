use serde_json::{Value, json};
use std::collections::HashSet;
#[cfg(target_arch = "wasm32")]
mod edge;

pub const UPSERT: &str = include_str!("upsert.sql");
pub const PRUNE: &str = "DELETE FROM openrouter_model_metrics WHERE observed_at < ?";

fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v[key].as_str().filter(|s| !s.is_empty())
}

pub fn snapshot(
    ids: &HashSet<String>,
    data: &Value,
    at: &str,
    scheduled: bool,
) -> Result<Vec<Value>, &'static str> {
    let models = data["models"].as_array().ok_or("Missing models")?;
    if ids.is_empty()
        || models.is_empty()
        || ["endpoint_perf", "analytics"]
            .iter()
            .any(|k| data[*k].as_object().is_none_or(|v| v.is_empty()))
    {
        return Err("Incomplete snapshot");
    }
    let mut seen = HashSet::new();
    let mut rows = vec![];
    for m in models {
        let ep = &m["endpoint"];
        let Some(id) = field(ep, "model_variant_slug").or_else(|| field(m, "slug")) else {
            continue;
        };
        if !ids.contains(id) || !seen.insert(id) {
            continue;
        }
        let usage = &data["analytics"][field(ep, "model_variant_permaslug")
            .or_else(|| field(m, "permaslug"))
            .unwrap_or("")];
        let key = ep["id"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| ep["id"].to_string());
        let perf = &data["endpoint_perf"][key];
        let has = |k: &str| {
            m["output_modalities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == k))
        };
        let (total, unit) = if let Some(s) = usage["video_output_seconds"]
            .as_f64()
            .filter(|_| has("video"))
        {
            (Some(s / 3600.), "hours")
        } else if let Some(n) = usage["stt_transcript_characters"]
            .as_f64()
            .filter(|_| has("transcription"))
        {
            (Some(n), "characters")
        } else {
            (
                usage["total_prompt_tokens"].as_f64().map(|n| {
                    n + usage["total_completion_tokens"]
                        .as_f64()
                        .unwrap_or_default()
                }),
                "tokens",
            )
        };
        let metric = |k: &str| perf[k].as_f64().filter(|v| *v >= 0.);
        rows.push(json!([
            id,
            total.filter(|n| *n > 0.),
            unit,
            metric("p50_latency"),
            metric("p50_throughput"),
            at
        ]));
    }
    if rows.len() * 10 < ids.len() * 9
        || scheduled
            && [1, 3, 4]
                .iter()
                .any(|&i: &usize| rows.iter().all(|r| r[i].is_null()))
    {
        return Err("Insufficient metrics coverage");
    }
    Ok(rows)
}

#[cfg(any(test, target_arch = "wasm32"))]
mod detail;

#[cfg(test)]
mod tests;
