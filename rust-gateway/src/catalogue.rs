use crate::{
    embeddings,
    provider::{Rates, Route},
};
use chrono::{DateTime, Utc};
use serde_json::{Value as V, json};
type Result<T> = std::result::Result<T, String>;
type Params = Vec<(String, String)>;

fn entry(r: Route, when: DateTime<Utc>) -> Option<V> {
    let qualified = format!("{}/{}", r.provider, r.model);
    if r.model == embeddings::MODEL {
        return Some(
            json!({"id":r.model,"qualified_id":qualified,"object":"model","owned_by":"openai","name":"Text Embedding 3 Small",
            "limits":{"max_inputs":64,"max_input_bytes":32768,"max_dimensions":1536},
            "pricing":{"prompt":"0.000000020","completion":"0","request":"0"},
            "architecture":{"input_modalities":["text"],"output_modalities":["embeddings"]},
            "input_modalities":["text"],"output_modalities":["embeddings"],"supported_parameters":["dimensions","encoding_format"],"endpoints":["/v1/embeddings"]}),
        );
    }
    let rate = Rates::lookup(r.rate(when)?)?;
    let price = |v: u64| format!("{:.9}", v as f64 / 1e9);
    let inputs = if r.supports_stream() {
        vec!["text", "image"]
    } else {
        vec!["text"]
    };
    let parameters = r.parameters();
    let tools = parameters.contains(&"tools");
    let mut v = json!({"id":r.model,"qualified_id":qualified,"object":"model","owned_by":r.provider,
        "input_modalities":inputs,"output_modalities":["text"],
        "architecture":{"modality":format!("{}->text",inputs.join("+")),"input_modalities":inputs,"output_modalities":["text"]},
        "pricing":{"request":"0","prompt":price(rate.prompt),"completion":price(rate.completion)},
        "anthropic_version":"2023-06-01","supported_hosted_tools":if tools{vec!["openrouter:datetime"]}else{vec![]},
        "limits":{"max_completion_tokens":256,"max_content_bytes":4096,"max_turns":31,"compression_max_content_bytes":262144,"compression_max_turns":1023},
        "endpoints":["/v1/chat/completions","/v1/responses","/v1/messages"],"supported_parameters":parameters});
    if tools {
        v["tool_limits"] = json!({"max_definition_bytes":4096,"max_history_bytes":4096,"max_history_messages":31,"compression_max_history_messages":1023,"compression_max_history_bytes":262144})
    }
    if r.provider == "anthropic" {
        v["mutually_exclusive_parameters"] = json!([["temperature", "top_p"]])
    } else {
        v["pricing"]["input_cache_read"] = json!(price(rate.cached))
    }
    Some(v)
}

fn providers(routes: &[Route]) -> V {
    let mut data = Vec::<V>::new();
    for r in routes {
        let name = match r.provider {
            "openai" => "OpenAI",
            "anthropic" => "Anthropic",
            "google" => "Google",
            "mistral" => "Mistral AI",
            "amazon" => "Amazon Bedrock",
            "deepseek" => "DeepSeek",
            "kimi" => "Kimi",
            "qwen" => "Qwen",
            s => s,
        };
        let index = data
            .iter()
            .position(|v| v["slug"] == r.provider)
            .unwrap_or_else(|| {
                data.push(json!({"slug":r.provider,"name":name,"models":[],"embedding_models":[]}));
                data.len() - 1
            });
        let key = if r.model == embeddings::MODEL {
            "embedding_models"
        } else {
            "models"
        };
        data[index][key]
            .as_array_mut()
            .unwrap()
            .push(json!(r.model));
    }
    json!({"data":data})
}

fn price(v: &V, key: &str) -> Option<f64> {
    let raw = v["pricing"][key].as_str()?;
    // Compare in USD per million without rounding a boundary twice.
    let nano = raw.strip_prefix("0.").unwrap_or(raw).parse::<u64>().ok()?;
    Some(nano as f64 / 1000.)
}

fn list(path: &str, mut data: Vec<V>, params: Params) -> Result<V> {
    let embeddings = path == "/v1/embeddings/models";
    let all = |k: &str| {
        params
            .iter()
            .filter(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
            .collect::<Vec<_>>()
    };
    let first = |k: &str| all(k).first().copied();
    let values = |k: &str| {
        all(k)
            .into_iter()
            .flat_map(|s| s.split(',').map(str::trim))
            .collect::<Vec<_>>()
    };
    for (k, options) in [
        ("strict", &["true", "false"][..]),
        ("zdr", &["true"]),
        ("region", &["uk", "eu", "us"]),
        ("data_collection", &["allow", "deny"]),
        ("enforce_distillable_text", &["true", "false"]),
    ] {
        if all(k).len() > 1 || first(k).is_some_and(|s| !options.contains(&s)) {
            return Err(format!("Invalid or duplicate {k}"));
        }
    }
    if first("strict") == Some("true") {
        for (k, _) in &params {
            if !matches!(
                k.as_str(),
                "strict"
                    | "min_content_bytes"
                    | "min_completion_tokens"
                    | "output_modalities"
                    | "provider"
                    | "providers"
                    | "model_authors"
                    | "q"
                    | "zdr"
                    | "enforce_distillable_text"
                    | "data_collection"
                    | "region"
                    | "min_price"
                    | "max_price"
                    | "min_output_price"
                    | "max_cached_input_price"
                    | "max_output_price"
                    | "input_modalities"
                    | "endpoints"
                    | "supported_parameters"
                    | "supported_hosted_tools"
                    | "response_format"
                    | "sort"
                    | "limit"
                    | "offset"
            ) {
                return Err(format!("Unknown model filter: {k}"));
            }
            if matches!(k.as_str(), "q" | "sort") && all(k).len() > 1 {
                return Err(format!("Supply only one {k} value in strict mode"));
            }
        }
    }
    let integer = |k: &str| -> Result<Option<u64>> {
        let Some(s) = first(k) else { return Ok(None) };
        s.parse::<u64>()
            .ok()
            .filter(|n| {
                *n <= 9_007_199_254_740_991
                    && s.bytes().all(|c| c.is_ascii_digit())
                    && all(k).len() == 1
            })
            .map(Some)
            .ok_or_else(|| format!("Use one non-negative integer for {k}"))
    };
    let offset = integer("offset")?.unwrap_or(0);
    let limit = integer("limit")?.unwrap_or(500);
    if !(1..=1000).contains(&limit) {
        return Err("Use a limit from 1 to 1000".into());
    }
    for (k, field) in [
        ("min_content_bytes", "max_content_bytes"),
        ("min_completion_tokens", "max_completion_tokens"),
    ] {
        if let Some(n) = integer(k)? {
            data.retain(|v| v["limits"][field].as_u64().is_some_and(|max| max >= n))
        }
    }
    let bound = |k: &str| -> Result<Option<f64>> {
        let Some(s) = first(k).map(str::trim) else {
            return Ok(None);
        };
        s.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && !s.starts_with(['+', '-']) && all(k).len() == 1)
            .map(Some)
            .ok_or_else(|| format!("{k} requires one non-negative price in USD per million tokens"))
    };
    for (field, low, high) in [
        ("prompt", "min_price", "max_price"),
        ("completion", "min_output_price", "max_output_price"),
    ] {
        let min = bound(low)?.unwrap_or(0.);
        let max = bound(high)?.unwrap_or(f64::INFINITY);
        if min > max {
            return Err(format!("{low} exceeds {high}"));
        }
        data.retain(|v| price(v, field).is_some_and(|p| (min..=max).contains(&p)))
    }
    if let Some(max) = bound("max_cached_input_price")? {
        data.retain(|v| price(v, "input_cache_read").is_some_and(|p| p <= max))
    }
    // No configured direct endpoint currently advertises these guarantees.
    if first("region").is_some()
        || first("zdr").is_some()
        || first("enforce_distillable_text") == Some("true")
        || first("data_collection") == Some("deny")
    {
        data.clear()
    }
    let endpoints = values("endpoints");
    let mut outputs = values("output_modalities");
    if outputs.is_empty() {
        outputs.push(if embeddings {
            "embeddings"
        } else if endpoints.is_empty() {
            "text"
        } else {
            "all"
        })
    }
    let inputs = values("input_modalities");
    let mut providers = values("provider");
    providers.extend(values("providers"));
    let authors = values("model_authors");
    let search = first("q").unwrap_or_default().trim().to_lowercase();
    let hosted = values("supported_hosted_tools");
    let mut args = values("supported_parameters");
    for arg in &mut args {
        if endpoints == ["/v1/messages"] && *arg == "stop_sequences" {
            *arg = "stop"
        }
        if endpoints == ["/v1/responses"] && *arg == "max_output_tokens" {
            *arg = "max_tokens"
        }
    }
    let formats = values("response_format");
    if formats
        .iter()
        .any(|f| !matches!(*f, "text" | "json_object" | "json_schema"))
    {
        return Err("Unsupported response format".into());
    }
    if (!hosted.is_empty()
        && args
            .iter()
            .any(|k| matches!(*k, "stream" | "stream_options")))
        || (endpoints.contains(&"/v1/responses")
            && args
                .iter()
                .any(|k| matches!(*k, "stream" | "stream_options" | "stop")))
        || (endpoints.contains(&"/v1/messages")
            && (formats.iter().any(|f| *f != "text")
                || args.iter().any(|k| {
                    !matches!(
                        *k,
                        "max_tokens"
                            | "temperature"
                            | "top_p"
                            | "stop"
                            | "tools"
                            | "tool_choice"
                            | "parallel_tool_calls"
                    )
                })))
    {
        data.clear()
    }
    data.retain(|v| {
        let has = |key: &str, s: &str| v[key].as_array().is_some_and(|a| a.iter().any(|x| x == s));
        let matches = |names: &[&str]| {
            names.is_empty()
                || names
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(v["owned_by"].as_str().unwrap()))
        };
        (!embeddings || v["id"] == embeddings::MODEL)
            && matches(&providers)
            && matches(&authors)
            && v["qualified_id"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains(&search)
            && inputs
                .iter()
                .all(|s| *s == "all" || has("input_modalities", s))
            && outputs
                .iter()
                .any(|s| *s == "all" || has("output_modalities", s))
            && endpoints.iter().all(|s| has("endpoints", s))
            && hosted.iter().all(|s| has("supported_hosted_tools", s))
            && args.iter().all(|s| has("supported_parameters", s))
            && !(v["owned_by"] == "anthropic"
                && args.contains(&"temperature")
                && args.contains(&"top_p"))
            && formats.iter().all(|s| match *s {
                "text" => has("output_modalities", "text"),
                "json_object" => has("supported_parameters", "response_format"),
                _ => has("supported_parameters", "structured_outputs"),
            })
    });
    if let Some(sort) = first("sort") {
        if !matches!(sort, "pricing-low-to-high" | "pricing-high-to-low") {
            return Err("Unsupported model sort".into());
        }
        let total = |v: &V| price(v, "prompt").unwrap() + price(v, "completion").unwrap();
        data.sort_by(|a, b| {
            let order = total(a).total_cmp(&total(b));
            (if sort == "pricing-low-to-high" {
                order
            } else {
                order.reverse()
            })
            .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
        });
    }
    if path == "/v1/models/count" {
        return Ok(json!({"data":{"count":data.len()}}));
    }
    let mut rows = data
        .into_iter()
        .skip(offset.min(usize::MAX as u64) as usize)
        .take(limit as usize)
        .collect::<Vec<_>>();
    if embeddings {
        for v in &mut rows {
            v["id"] = v["qualified_id"].clone();
            for k in [
                "qualified_id",
                "object",
                "input_modalities",
                "output_modalities",
            ] {
                v.as_object_mut().unwrap().remove(k);
            }
        }
        Ok(json!({"data":rows}))
    } else {
        Ok(json!({"object":"list","data":rows}))
    }
}

pub fn discover(path: &str, routes: &[Route], params: Params, when: DateTime<Utc>) -> (u16, V) {
    match path {
        "/v1/providers" | "/v1/providers/user" => return (200, providers(routes)),
        "/v1/endpoints/zdr" => return (200, json!({"data":[]})),
        "/v1/routers" | "/v1/routers/user" => {
            let models = crate::routing::select(&json!({"model":"channel/auto"}), &json!({}), when)
                .map(|plan| {
                    plan.routes
                        .into_iter()
                        .filter(|r| routes.iter().any(|a| a.model == r.model))
                        .map(|r| r.model)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            return (
                200,
                json!({"data":[{"id":"channel/auto","strategy":"price","supported_cost_tiers":["low"],"available":!models.is_empty(),"models":models}]}),
            );
        }
        _ => {}
    }
    let entries = routes
        .iter()
        .filter_map(|r| entry(*r, when))
        .collect::<Vec<_>>();
    if matches!(
        path,
        "/v1/models" | "/v1/models/count" | "/v1/models/user" | "/v1/embeddings/models"
    ) {
        return match list(path, entries, params) {
            Ok(v) => (200, v),
            Err(e) => (400, json!({"error":e})),
        };
    }
    let single = path.starts_with("/v1/model/");
    let slug = path
        .splitn(4, '/')
        .nth(3)
        .unwrap_or("")
        .replace("%2F", "/")
        .replace("%2f", "/");
    let endpoints = !single && slug.ends_with("/endpoints");
    let id = if endpoints {
        slug.strip_suffix("/endpoints").unwrap()
    } else {
        &slug
    };
    for mut v in entries {
        if v["qualified_id"] != id && (single || v["id"] != id) {
            continue;
        }
        if single {
            v["id"] = json!(id);
            v["links"] = json!({"details":format!("/v1/models/{id}/endpoints")});
            return (200, json!({"data":v}));
        }
        if endpoints {
            let mut endpoint = json!({"provider_name":v["owned_by"],"model_name":v["id"],"quantization":"unknown","limits":v["limits"],"supported_parameters":v["supported_parameters"],"pricing":v["pricing"]});
            if let Some(tools) = v.get("tool_limits") {
                endpoint["tool_limits"] = tools.clone()
            }
            return (200, json!({"data":{"id":v["id"],"endpoints":[endpoint]}}));
        }
        return (200, v);
    }
    (404, json!({"error":"Unknown model"}))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ROUTES;
    fn call(path: &str, pairs: &[(&str, &str)]) -> (u16, V) {
        discover(
            path,
            ROUTES,
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            DateTime::from_timestamp(1797206400, 0).unwrap(),
        )
    }
    fn models(params: &[(&str, &str)]) -> Vec<V> {
        let (code, body) = call("/v1/models", params);
        assert_eq!(code, 200, "{body}");
        body["data"].as_array().unwrap().clone()
    }
    #[test]
    fn prices_and_pages() {
        let rows = models(&[
            ("provider", "OPENAI"),
            ("max_price", ".75"),
            ("min_price", "75e-2"),
            ("max_output_price", "4.5"),
        ]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["pricing"]["input_cache_read"], "0.000000075");
        assert!(models(&[("provider", "anthropic"), ("max_cached_input_price", "10")]).is_empty());
        let filters = [
            ("output_modalities", "all"),
            ("limit", "1"),
            ("sort", "pricing-low-to-high"),
        ];
        assert_eq!(models(&filters)[0]["id"], embeddings::MODEL);
        assert_eq!(
            call("/v1/models/count", &filters).1["data"]["count"],
            ROUTES.len()
        );
        assert_eq!(
            models(&[("q", "gemini-3.5")])[0]["pricing"]["prompt"],
            "0.000000300"
        );
        assert!(models(&[("offset", "4294967296")]).is_empty());
    }
    #[test]
    fn reject_malformed_filters() {
        for params in [
            vec![("strict", "true"), ("typo", "1")],
            vec![("limit", "1"), ("limit", "2")],
            vec![("zdr", "false")],
            vec![("min_price", "1"), ("max_price", "0.99")],
            vec![("max_price", "-1")],
            vec![("min_content_bytes", "1.2")],
            vec![("region", "asia")],
            vec![("response_format", "unknown")],
        ] {
            assert_eq!(call("/v1/models", &params).0, 400);
        }
    }
    #[test]
    fn endpoint_capability_intersections() {
        assert_eq!(
            models(&[
                ("endpoints", "/v1/messages"),
                ("supported_parameters", "stop_sequences,tools")
            ])[0]["owned_by"],
            "anthropic"
        );
        assert!(
            models(&[
                ("supported_parameters", "temperature,top_p"),
                ("provider", "anthropic")
            ])
            .is_empty()
        );
        assert!(
            models(&[
                ("supported_hosted_tools", "openrouter:datetime"),
                ("supported_parameters", "stream")
            ])
            .is_empty()
        );
        assert!(models(&[("min_content_bytes", "4097")]).is_empty());
        assert!(models(&[("region", "uk")]).is_empty());
        assert_eq!(
            models(&[
                ("endpoints", "/v1/responses"),
                ("supported_parameters", "max_output_tokens"),
                ("response_format", "json_schema"),
                ("providers", "openai,anthropic")
            ])
            .len(),
            2
        );
    }
    #[test]
    fn qualified_slugs_and_providers() {
        assert_eq!(
            call("/v1/model/openai%2Fgpt-5.4-mini", &[]).1["data"]["links"]["details"],
            "/v1/models/openai/gpt-5.4-mini/endpoints"
        );
        assert_eq!(
            call("/v1/models/openai%2fgpt-5.4-mini/endpoints", &[]).1["data"]["endpoints"][0]["provider_name"],
            "openai"
        );
        assert_eq!(
            call("/v1/providers", &[]).1["data"][0]["embedding_models"],
            json!([embeddings::MODEL])
        );
        assert_eq!(
            call("/v1/embeddings/models", &[]).1["data"][0]["id"],
            "openai/text-embedding-3-small"
        );
        assert_eq!(call("/v1/model/gpt-5.4-mini", &[]).0, 404);
    }
}
