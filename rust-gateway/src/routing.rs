use crate::{
    embeddings,
    provider::{ROUTES, Rates, Route},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

fn matches_pattern(pattern: &str, slug: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap();
    let Some(last) = parts.next_back() else {
        return pattern == slug;
    };
    let Some(mut inner) = slug.strip_prefix(first).and_then(|s| s.strip_suffix(last)) else {
        return false;
    };
    for part in parts {
        let Some((_, tail)) = inner.split_once(part) else {
            return false;
        };
        inner = tail;
    }
    true
}

fn patterns(rule: &Value, key: &str) -> Result<Vec<String>, &'static str> {
    let Some(v) = rule.get(key) else {
        return Ok(vec![]);
    };
    v.as_array()
        .filter(|a| a.len() <= 100)
        .ok_or("Invalid model pattern list")?
        .iter()
        .map(|p| {
            let s = p.as_str().ok_or("Expected a provider/model pattern")?;
            let component = |c: &str| {
                !c.is_empty()
                    && c.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".*_-".contains(&b))
            };
            if s.len() > 160
                || !s
                    .split_once('/')
                    .is_some_and(|(a, b)| component(a) && component(b))
            {
                return Err("Invalid provider/model pattern");
            }
            Ok(s.to_owned())
        })
        .collect()
}

fn providers<'a>(policy: &'a Value, k: &str) -> Result<Vec<&'a str>, &'static str> {
    let Some(list) = policy.get(k) else {
        return Ok(vec![]);
    };
    let mut result = vec![];
    for v in list
        .as_array()
        .filter(|a| k == "ignore" || !a.is_empty())
        .ok_or("Invalid provider list")?
    {
        let name = v.as_str().ok_or("Invalid provider name")?;
        if result.contains(&name) || !ROUTES.iter().any(|r| r.provider == name) {
            return Err("Unknown or duplicate provider");
        }
        result.push(name)
    }
    Ok(result)
}
pub fn canonical(model: &str) -> Option<Route> {
    let id = model
        .strip_suffix(":floor")
        .or_else(|| model.strip_suffix(":nitro"))
        .unwrap_or(model);
    ROUTES.iter().copied().find(|r| {
        r.model != embeddings::MODEL
            && (r.model == id || id == format!("{}/{}", r.provider, r.model))
    })
}

pub struct Plan {
    pub routes: Vec<Route>,
    pub decision: Value,
    pub payload: Value,
}
pub fn select(body: &Value, defaults: &Value, when: DateTime<Utc>) -> Result<Plan, &'static str> {
    let model = body.get("model").or_else(|| {
        if body.get("models").is_none() {
            defaults.get("model")
        } else {
            None
        }
    });
    let auto = model.is_some_and(|m| m == "channel/auto");
    let mut routes = vec![];
    if auto {
        if body.get("models").is_some() {
            return Err("Use channel/auto or a list");
        }
        routes.extend(
            ROUTES
                .iter()
                .copied()
                .filter(|r| r.model != embeddings::MODEL),
        );
    } else if let Some(models) = body.get("models") {
        for m in models
            .as_array()
            .filter(|a| !a.is_empty() && a.len() < ROUTES.len())
            .ok_or("Supply a model list")?
        {
            let r = m.as_str().and_then(canonical).ok_or("Unknown model")?;
            if routes.iter().any(|x| x.model == r.model) {
                return Err("Duplicate model");
            }
            routes.push(r);
        }
        if model.is_some()
            && model
                .and_then(Value::as_str)
                .and_then(canonical)
                .is_none_or(|r| r.model != routes[0].model)
        {
            return Err("Model must match first preference");
        }
    } else {
        routes.push(
            model
                .and_then(Value::as_str)
                .and_then(canonical)
                .ok_or("Choose a supported model")?,
        )
    }
    let empty = json!({});
    let policy = body.get("provider").unwrap_or(&empty);
    if policy.as_object().is_none_or(|o| {
        o.keys().any(|k| {
            !matches!(
                k.as_str(),
                "only"
                    | "ignore"
                    | "order"
                    | "allow_fallbacks"
                    | "max_price"
                    | "sort"
                    | "require_parameters"
                    | "zdr"
                    | "region"
                    | "data_collection"
                    | "enforce_distillable_text"
                    | "quantizations"
            )
        })
    }) {
        return Err("Unsupported provider policy");
    }
    for k in [
        "zdr",
        "require_parameters",
        "enforce_distillable_text",
        "allow_fallbacks",
    ] {
        if policy.get(k).is_some_and(|v| !v.is_boolean()) {
            return Err("Expected boolean provider option");
        }
    }
    let only = providers(policy, "only")?;
    let ignore = providers(policy, "ignore")?;
    let order = providers(policy, "order")?;
    let fallback = policy["allow_fallbacks"] != false;
    let sort = policy.get("sort");
    if sort.is_some_and(|s| {
        s != "price"
            && !(s["by"] == "price"
                && s.as_object()
                    .is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "by" | "partition")))
                && s.get("partition")
                    .is_none_or(|p| p == "none" || p == "model"))
    }) {
        return Err("Unsupported sort");
    }
    let by_price = auto || sort.is_some() || defaults["sort"] == "price";
    let grouped = !auto && sort.is_some_and(|s| s["partition"] != "none");
    let limits = policy.get("max_price");
    if limits.is_some_and(|l| {
        l.as_object().is_none_or(|o| {
            o.is_empty()
                || o.iter().any(|(k, v)| {
                    !matches!(
                        k.as_str(),
                        "prompt" | "completion" | "input_cache_read" | "request"
                    ) || v.as_f64().is_none_or(|p| p < 0.)
                })
        })
    }) {
        return Err("Invalid price ceiling");
    }
    if policy.get("region").is_some()
        || policy["zdr"] == true
        || policy["enforce_distillable_text"] == true
        || policy.get("data_collection").is_some_and(|p| p != "allow")
    {
        return Err("No eligible provider");
    }
    if let Some(q) = policy.get("quantizations") {
        let list = q.as_array().ok_or("Invalid quantizations")?;
        if list.iter().any(|v| {
            !matches!(
                v.as_str(),
                Some(
                    "int4"
                        | "int8"
                        | "fp4"
                        | "mxfp4"
                        | "nvfp4"
                        | "fp6"
                        | "fp8"
                        | "mxfp8"
                        | "fp16"
                        | "bf16"
                        | "fp32"
                        | "unknown"
                )
            )
        }) {
            return Err("Invalid precision");
        }
        if !list.iter().any(|q| q == "unknown") {
            return Err("No eligible provider");
        }
    }
    let rule = if let Some(plugins) = body.get("plugins") {
        let items = plugins.as_array().ok_or("Invalid plugins")?;
        if !auto
            || defaults["locked"] == true
            || items.len() != 1
            || items[0]["id"] != "auto-router"
        {
            return Err("Unsupported or locked routing plugin");
        }
        &items[0]
    } else if auto {
        defaults.get("rule").unwrap_or(&empty)
    } else {
        &empty
    };
    if rule.as_object().is_none_or(|o| {
        o.keys().any(|k| {
            !matches!(
                k.as_str(),
                "id" | "cost_tier" | "allowed_models" | "excluded_models"
            )
        })
    }) || rule.get("cost_tier").is_some_and(|t| t != "low")
    {
        return Err("Invalid router rule");
    }
    let allow = patterns(rule, "allowed_models")?;
    let exclude = patterns(rule, "excluded_models")?;
    let low = rule["cost_tier"] == "low";
    let input = (body["messages"].to_string().len() as u64)
        .div_ceil(4)
        .max(1);
    let output = body
        .get("max_completion_tokens")
        .or_else(|| body.get("max_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(256);
    if !(1..=256).contains(&output) {
        return Err("Invalid token limit");
    }
    let mut ranked = vec![];
    for (index, r) in routes.into_iter().enumerate() {
        if (!only.is_empty() && !only.contains(&r.provider))
            || ignore.contains(&r.provider)
            || (!fallback && !order.is_empty() && !order.contains(&r.provider))
        {
            continue;
        }
        let slug = format!("{}/{}", r.provider, r.model);
        if (rule.get("allowed_models").is_some()
            && !allow.iter().any(|p| matches_pattern(p, &slug)))
            || exclude.iter().any(|p| matches_pattern(p, &slug))
        {
            continue;
        }
        let Some(rate) = r.rate(when).and_then(Rates::lookup) else {
            continue;
        };
        if let Some(l) = limits {
            if l.get("input_cache_read").is_some() && r.provider == "anthropic" {
                continue;
            }
            if [
                ("prompt", rate.prompt),
                ("completion", rate.completion),
                ("input_cache_read", rate.cached),
            ]
            .iter()
            .any(|(k, n)| l[*k].as_f64().is_some_and(|v| (*n as f64) / 1000. > v))
            {
                continue;
            }
        }
        let rank = order
            .iter()
            .position(|p| *p == r.provider)
            .unwrap_or(usize::MAX);
        let estimate = if low {
            input * rate.prompt + output * rate.completion
        } else {
            0
        };
        ranked.push((
            (
                if grouped { index } else { 0 },
                rank,
                estimate,
                if by_price {
                    rate.prompt + rate.completion
                } else {
                    0
                },
            ),
            r,
        ));
    }
    if ranked.is_empty() {
        return Err("No eligible provider");
    }
    ranked.sort_by_key(|(k, _)| *k);
    let mut payload = body.clone();
    for k in ["provider", "models", "plugins"] {
        payload.as_object_mut().ok_or("Expected object")?.remove(k);
    }
    let mut decision = json!({"fallbacks_allowed":fallback,"ordering":[]});
    if grouped {
        decision["ordering"]
            .as_array_mut()
            .unwrap()
            .push(json!("model_order"))
    }
    if !order.is_empty() {
        decision["ordering"]
            .as_array_mut()
            .unwrap()
            .push(json!("provider_preference"))
    }
    decision["ordering"]
        .as_array_mut()
        .unwrap()
        .push(json!(if by_price { "price" } else { "request_order" }));
    if auto {
        decision["router"] = json!("channel/auto")
    }
    if low {
        decision["cost_tier"] = json!("low");
        decision["estimated_input_tokens"] = json!(input);
        decision["output_token_budget"] = json!(output)
    }
    Ok(Plan {
        routes: ranked.into_iter().map(|(_, r)| r).collect(),
        decision,
        payload,
    })
}
#[test]
fn ordering() {
    let now = DateTime::from_timestamp(1797206400, 0).unwrap();
    let pick = |b: Value| {
        select(&b, &json!({}), now)
            .map(|p| p.routes.into_iter().map(|r| r.provider).collect::<Vec<_>>())
    };
    let b = json!({"models":["openai/gpt-5.4-mini:floor","gemini-3.1-flash-lite"],"provider":{"sort":{"by":"price","partition":"none"}}});
    assert_eq!(pick(b).unwrap(), ["google", "openai"]);
    for policy in [
        json!({"only":["openai","openai"]}),
        json!({"region":"uk"}),
        json!({"max_price":{"prompt":0}}),
        json!({"zdr":true}),
    ] {
        assert!(pick(json!({"model":"channel/auto","provider":policy})).is_err())
    }
    assert_eq!(pick(json!({"model":"channel/auto","plugins":[{"id":"auto-router","allowed_models":["open*/gpt*mini"]}]})).unwrap(),["openai"]);
    assert!(pick(json!({"models":["gpt-5.4-mini","openai/gpt-5.4-mini"]})).is_err());
}
