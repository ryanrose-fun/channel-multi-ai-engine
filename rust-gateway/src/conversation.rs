use serde_json::{Value as V, json};
type Result<T> = std::result::Result<T, V>;
pub struct Prepared {
    pub body: V,
    pub info: V,
    pub tools: bool,
    pub images: bool,
}
fn error(msg: &str) -> V {
    json!({"error":msg})
}
fn instruction(turns: &[V]) -> usize {
    usize::from(
        turns
            .first()
            .is_some_and(|m| matches!(m["role"].as_str(), Some("system" | "developer"))),
    )
}
pub fn name(v: &V) -> bool {
    v.as_str().is_some_and(|s| {
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}
fn tools(body: &V) -> Result<bool> {
    if ["tools", "tool_choice", "parallel_tool_calls"]
        .iter()
        .all(|k| body[*k].is_null())
    {
        return Ok(false);
    }
    let list = body["tools"]
        .as_array()
        .filter(|v| !v.is_empty() && body["tools"].to_string().len() <= 4096)
        .ok_or_else(|| error("Supply function tools within 4096 UTF-8 bytes"))?;
    let mut names = std::collections::HashSet::new();
    for t in list {
        let f = &t["function"];
        if f.get("strict").is_some_and(|s| !s.is_boolean()) {
            return Err(error("Function strict must be a boolean"));
        }
        if t["type"] != "function"
            || !name(&f["name"])
            || !names.insert(&f["name"])
            || f.get("parameters").is_some_and(|p| p["type"] != "object")
        {
            return Err(error(
                "Supply distinct named function tools with object parameters",
            ));
        }
    }
    if let Some(c) = body.get("tool_choice") {
        let named = c["type"] == "function"
            && names.contains(&c["function"]["name"])
            && c.as_object().is_some_and(|o| o.len() == 2)
            && c["function"].as_object().is_some_and(|o| o.len() == 1);
        if !named && !matches!(c.as_str(), Some("auto" | "none" | "required")) {
            return Err(error("Invalid tool choice"));
        }
    }
    if body
        .get("parallel_tool_calls")
        .is_some_and(|p| !p.is_boolean())
    {
        return Err(error("parallel_tool_calls must be boolean"));
    }
    Ok(true)
}
fn history(turns: &[V], compress: bool) -> Result<Vec<usize>> {
    let (count, limit) = if compress { (1023, 262144) } else { (31, 4096) };
    let mut bytes = serde_json::to_vec(turns).unwrap().len();
    if turns.len() > count || bytes > limit {
        return Err(
            json!({"code":"tool_history_limit","error":format!("Tool history exceeds {count} messages or {limit} serialised UTF-8 bytes.")}),
        );
    }
    let first = instruction(turns);
    let mut pending: Vec<&str> = vec![];
    let missing = |ids: &[&str]| json!({"code":"missing_tool_results","error":"Supply a result for each outstanding tool call.","missing_tool_call_ids":ids});
    let bad = || {
        error(
            "Invalid tool history. Check the turn order and provide one matching result per assistant call.",
        )
    };
    let mut expected = "user";
    for (i, m) in turns.iter().enumerate() {
        if i < first && m["content"].is_string() {
            continue;
        }
        if !pending.is_empty() {
            if m["role"] != "tool" {
                return Err(missing(&pending));
            }
            let index = pending
                .iter()
                .position(|id| m["tool_call_id"] == *id)
                .ok_or_else(bad)?;
            if !m["content"].is_string() {
                return Err(bad());
            }
            pending.remove(index);
            continue;
        }
        if m["role"] != expected {
            return Err(bad());
        }
        if !m["tool_calls"].is_null() {
            if expected != "assistant" || !(m["content"].is_null() || m["content"].is_string()) {
                return Err(bad());
            }
            for c in m["tool_calls"]
                .as_array()
                .filter(|calls| !calls.is_empty())
                .ok_or_else(bad)?
            {
                let id = c["id"].as_str().filter(|s| !s.is_empty()).ok_or_else(bad)?;
                let f = &c["function"];
                if c["type"] != "function"
                    || pending.contains(&id)
                    || !name(&f["name"])
                    || !serde_json::from_str::<V>(f["arguments"].as_str().ok_or_else(bad)?)
                        .is_ok_and(|v| v.is_object())
                {
                    return Err(bad());
                }
                pending.push(id)
            }
        } else {
            if m["content"].as_str().is_none_or(|s| s.trim().is_empty()) {
                return Err(bad());
            }
            expected = if expected == "user" {
                "assistant"
            } else {
                "user"
            }
        }
    }
    if !pending.is_empty() {
        return Err(missing(&pending));
    }
    if expected != "assistant" {
        return Err(bad());
    }
    let mut start = first;
    while bytes > 4096 || first + turns.len() - start > 31 {
        loop {
            bytes -= turns[start].to_string().len() + 1;
            start += 1;
            if start == turns.len() {
                return Err(
                    json!({"code":"tool_turn_too_large","error":"Shorten the latest tool turn or the initial instruction so they fit the model’s tool history limits."}),
                );
            }
            if turns[start]["role"] == "user" {
                break;
            }
        }
    }
    Ok((0..first).chain(start..turns.len()).collect())
}
fn clean_content(content: &mut V, index: usize, last: bool) -> Result<usize> {
    let invalid = |s: &str| json!({"error":s,"message_index":index});
    let bad = || invalid("Expected non-empty text content");
    if let Some(s) = content.as_str() {
        return if s.trim().is_empty() {
            Err(bad())
        } else {
            Ok(s.len())
        };
    }
    let parts = content.as_array_mut().ok_or_else(bad)?;
    let mut text = String::new();
    let mut size = 0;
    let mut images = 0;
    for p in parts {
        match p["type"].as_str() {
            Some(kind @ ("input_audio" | "video_url" | "file")) => {
                return Err(invalid(&format!(
                    "Unsupported content type '{kind}'. Check the supported text and image input formats. Check /v1/models for callable input modalities."
                )));
            }
            Some("text") if p.as_object().unwrap().len() == 2 => {
                text.push_str(p["text"].as_str().ok_or_else(bad)?)
            }
            Some("image_url") => {
                images += 1;
                if !last {
                    return Err(invalid("Place images in the final user message."));
                }
                if images > 2 {
                    return Err(invalid("Send at most two images in one message."));
                }
                let image = &p["image_url"];
                let url = image["url"]
                    .as_str()
                    .ok_or_else(|| invalid("Supply a base64 image data URL."))?;
                size += url.len();
                if size > 1400000 {
                    return Err(invalid(
                        "Reduce the combined image data URLs to 1,400,000 characters or fewer.",
                    ));
                }
                let valid = url.split_once(";base64,").is_some_and(|(mime, data)| {
                    let b = data.trim_end_matches('=');
                    matches!(
                        mime,
                        "data:image/png" | "data:image/jpeg" | "data:image/webp"
                    ) && !b.is_empty()
                        && data.len() - b.len() <= 2
                        && b.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/'))
                });
                if !valid {
                    return Err(invalid(
                        "Supply inline base64 PNG, JPEG or WebP image data.",
                    ));
                }
                if image.get("detail").is_some_and(|d| d != "low") {
                    return Err(invalid("Use low image detail or omit detail."));
                }
                *p = json!({"type":"image_url","image_url":{"url":url,"detail":"low"}})
            }
            _ => {
                return Err(invalid(
                    "Unsupported content type. Use text or inline images.",
                ));
            }
        }
    }
    if text.trim().is_empty() {
        return Err(bad());
    }
    let len = text.len();
    if images == 0 {
        *content = V::String(text)
    }
    Ok(len)
}
fn text_turns(turns: &mut [V], compress: bool, info: &mut V) -> Result<Vec<usize>> {
    let offset = instruction(turns);
    let n = turns.len() - offset;
    if n == 0 || n % 2 == 0 || n > if compress { 1023 } else { 31 } {
        return Err(error(
            "Expected alternating turns ending with a user within the conversation limit",
        ));
    }
    let mut kept: Vec<_> = (0..turns.len()).collect();
    let mut sizes = vec![];
    let mut total = 0;
    for (i, m) in turns.iter_mut().enumerate() {
        let role = if i < offset {
            "system"
        } else if (i - offset) % 2 == 0 {
            "user"
        } else {
            "assistant"
        };
        if i >= offset && m["role"] != role {
            return Err(error("Invalid message role"));
        }
        let mut content = m
            .get_mut("content")
            .map(V::take)
            .ok_or_else(|| error("Missing content"))?;
        let bytes = clean_content(&mut content, i, i == offset + n - 1)?;
        total += bytes;
        sizes.push(bytes);
        *m = json!({"role":role,"content":content});
    }
    if total > if compress { 262144 } else { 4096 } {
        return Err(error("Conversation exceeds UTF-8 text byte limit"));
    }
    while total > 4096 || kept.len() - offset > 31 {
        let pairs = (kept.len() - offset - 1) / 2;
        if pairs == 0 {
            let last = *kept.last().unwrap();
            let s=turns[last]["content"].as_str().ok_or_else(||json!({"error":"Shorten the final image question or its instruction to fit within 4096 text bytes.","message_index":last}))?;
            let room = 4096usize.saturating_sub(if offset == 1 { sizes[0] } else { 0 });
            if room < 13 {
                return Err(error(
                    "Shorten the opening instruction to leave at least 13 UTF-8 bytes for the compressed user message.",
                ));
            }
            let space = room - 5;
            let left = s.floor_char_boundary(space / 2);
            let right = s.ceil_char_boundary(s.len() - (space - space / 2));
            let new = format!("{}[...]{}", &s[..left], &s[right..]);
            info["truncated_message_index"] = json!(last);
            info["original_message_bytes"] = json!(s.len());
            info["forwarded_message_bytes"] = json!(new.len());
            turns[last]["content"] = V::String(new);
            break;
        }
        let start = offset + 2 * (pairs / 2);
        for i in kept.drain(start..start + 2) {
            total -= sizes[i]
        }
    }
    Ok(kept)
}
pub fn prepare(body: &V) -> Result<Prepared> {
    if !body["functions"].is_null() || !body["function_call"].is_null() {
        return Err(error(
            "Use tools and tool_choice for client function calls.",
        ));
    }
    let settings = tools(body)?;
    let mut body = body.clone();
    let mut compress = false;
    if let Some(v) = body.get_mut("plugins") {
        let plugins = v.as_array_mut().ok_or_else(|| error("Invalid plugins"))?;
        if plugins.iter().any(|p| {
            !matches!(
                p["id"].as_str(),
                Some("context-compression" | "auto-router")
            )
        }) {
            return Err(error(
                "Unsupported plugin. Channel accepts context-compression and auto-router.",
            ));
        }
        let mut seen = false;
        for p in plugins.iter().filter(|p| p["id"] == "context-compression") {
            if seen
                || p.get("enabled").is_some_and(|v| !v.is_boolean())
                || p.as_object()
                    .unwrap()
                    .keys()
                    .any(|k| k != "id" && k != "enabled")
            {
                return Err(error(
                    "Supply context-compression once with an optional boolean enabled flag",
                ));
            }
            seen = true;
            compress = p["enabled"] != false;
        }
        plugins.retain(|p| p["id"] != "context-compression");
        if plugins.is_empty() {
            body.as_object_mut().unwrap().remove("plugins");
        }
    }
    let turns = body
        .get_mut("messages")
        .and_then(V::as_array_mut)
        .ok_or_else(|| error("Missing messages"))?;
    let history_present = turns
        .iter()
        .any(|m| m["role"] == "tool" || !m["tool_calls"].is_null());
    let mut info = json!({});
    let kept = if history_present {
        history(turns, compress)?
    } else {
        text_turns(turns, compress, &mut info)?
    };
    info["messages_removed"] = json!(turns.len() - kept.len());
    info["retained_message_indices"] = json!(kept);
    let messages = kept
        .into_iter()
        .map(|i| turns[i].take())
        .collect::<Vec<_>>();
    let images = messages.last().is_some_and(|m| m["content"].is_array());
    *turns = messages;
    Ok(Prepared {
        body,
        info,
        tools: settings || history_present,
        images,
    })
}
