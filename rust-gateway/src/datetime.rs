use crate::exports::reply;
use serde_json::{Value, json};
use worker::{
    js_sys::{Array, Function, Reflect},
    wasm_bindgen::{JsCast, JsValue},
    *,
};

const TOOL: &str = "openrouter:datetime";
const BAD_ZONE: &str = "Supply an IANA timezone name";

// Use the Worker's IANA database for the offset and wall time at the same instant.
fn clock(zone: &str) -> std::result::Result<Value, JsValue> {
    let intl = Reflect::get(&js_sys::global(), &"Intl".into())?;
    let ctor = Reflect::get(&intl, &"DateTimeFormat".into())?.dyn_into::<Function>()?;
    let options = js_sys::JSON::parse(
        &json!({
            "timeZone":zone,"year":"numeric","month":"2-digit","day":"2-digit",
            "hour":"2-digit","minute":"2-digit","second":"2-digit","fractionalSecondDigits":3,
            "hourCycle":"h23","timeZoneName":"longOffset"
        })
        .to_string(),
    )?;
    let formatter = Reflect::construct(&ctor, &Array::of2(&"en-GB".into(), &options))?;
    let format = Reflect::get(&formatter, &"formatToParts".into())?.dyn_into::<Function>()?;
    let parts = format
        .call1(&formatter, &js_sys::Date::new_0())?
        .dyn_into::<Array>()?;
    let mut fields = std::collections::HashMap::new();
    for part in parts.iter() {
        let get = |k: &str| {
            Reflect::get(&part, &k.into())?
                .as_string()
                .ok_or(JsValue::NULL)
        };
        fields.insert(get("type")?, get("value")?);
    }
    let field = |k: &str| fields.get(k).map(String::as_str).ok_or(JsValue::NULL);
    let offset = match field("timeZoneName")? {
        "GMT" => "+00:00",
        other => other.strip_prefix("GMT").ok_or(JsValue::NULL)?,
    };
    let value = format!(
        "{}-{}-{}T{}:{}:{}.{}{}",
        field("year")?,
        field("month")?,
        field("day")?,
        field("hour")?,
        field("minute")?,
        field("second")?,
        field("fractionalSecond")?,
        offset
    );
    Ok(json!({"datetime":value,"timezone":zone}))
}

pub fn prepare(body: &mut Value) -> std::result::Result<Option<String>, &'static str> {
    let Some(tools) = body["tools"]
        .as_array()
        .filter(|a| a.iter().any(|t| t["type"] == TOOL))
    else {
        return Ok(None);
    };
    if tools.len() != 1 || body["stream"] == true || !body["messages"].is_array() {
        return Err("Use datetime alone with non-streaming chat messages");
    }
    let tool = &tools[0];
    if tool
        .as_object()
        .unwrap()
        .keys()
        .any(|k| !matches!(k.as_str(), "type" | "parameters"))
    {
        return Err("Unknown datetime tool option");
    }
    if tool.get("parameters").is_some_and(|p| {
        p.as_object()
            .is_none_or(|o| o.keys().any(|k| k != "timezone"))
    }) {
        return Err("Supply datetime parameters with an optional timezone");
    }
    let zone = match tool["parameters"].get("timezone") {
        None => "UTC",
        Some(v) => v
            .as_str()
            .filter(|s| !s.is_empty() && !s.starts_with(['+', '-']))
            .ok_or(BAD_ZONE)?,
    }
    .to_owned();
    clock(&zone).map_err(|_| BAD_ZONE)?;
    body["tools"] = json!([{"type":"function","function":{"name":"channel_datetime","description":"Read the current date and time.","parameters":{"type":"object","properties":{},"additionalProperties":false}}}]);
    Ok(Some(zone))
}

fn settled(status: u16, data: Value, original: &Response) -> Result<Response> {
    let mut out = reply(status, data)?;
    if let Some(id) = original.headers().get("x-channel-request-id")? {
        out.headers_mut().set("x-channel-request-id", &id)?;
    }
    out.headers_mut().set("x-should-retry", "false")?;
    Ok(out)
}

pub async fn finish(
    ctx: &Context,
    req: &Request,
    env: &Env,
    path: &str,
    zone: String,
    mut body: Value,
    mut first: Response,
) -> Result<Response> {
    if first.status_code() >= 400 {
        return Ok(first);
    }
    let mut initial: Value = first.json().await?;
    let disabled = body["tool_choice"] == "none";
    if path.ends_with("/preview") {
        initial["hosted_tool"] = json!({"type":TOOL,"timezone":zone,"max_billable_model_calls":if disabled{1}else{2},"reservation_scope":"per_model_call"});
        return reply(200, initial);
    }
    let choice = &initial["choices"][0];
    let answer = &choice["message"];
    let Some(calls) = answer["tool_calls"]
        .as_array()
        .filter(|a| !a.is_empty() && choice["finish_reason"] == "tool_calls")
    else {
        return settled(first.status_code(), initial, &first);
    };
    let mut ids = std::collections::HashSet::new();
    let messages = body["messages"].as_array_mut().unwrap();
    messages.push(answer.clone());
    for call in calls {
        let f = &call["function"];
        if disabled
            || f["name"] != "channel_datetime"
            || call["id"]
                .as_str()
                .is_none_or(|id| id.is_empty() || !ids.insert(id))
            || f["arguments"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                != Some(json!({}))
        {
            return settled(
                502,
                json!({"error":if disabled{"Provider requested a disabled datetime tool"}else{"Invalid datetime call from provider"},"channel":initial["channel"]}),
                &first,
            );
        }
        let Ok(value) = clock(&zone) else {
            return settled(
                502,
                json!({"error":"Clock unavailable","channel":initial["channel"]}),
                &first,
            );
        };
        messages.push(json!({"role":"tool","tool_call_id":call["id"],"content":value.to_string()}));
    }
    for key in ["tools", "tool_choice", "parallel_tool_calls"] {
        body.as_object_mut().unwrap().remove(key);
    }
    // Recheck credentials, policy and remaining credit before reserving the follow-up.
    let mut second = match crate::dispatch(ctx, req, env, path, body, false).await {
        Ok(Some(r)) => r,
        _ => reply(
            502,
            json!({"error":"Datetime follow-up failed","billing_status":"pending"}),
        )?,
    };
    let mut result: Value = second.json().await?;
    let mut receipts = vec![initial["channel"].clone()];
    if !result["channel"].is_null() {
        receipts.push(result["channel"].clone())
    }
    result["tool_receipts"] = json!(receipts);
    if second.status_code() >= 400 {
        result["failed_stage"] = json!("datetime_followup");
        let detail = match result["billing_status"].as_str() {
            Some("released") => "The follow-up hold was released with no additional charge.",
            Some("pending") => "The follow-up hold is pending reconciliation.",
            _ => "Check the follow-up error before taking further action.",
        };
        result["message"] = json!(format!(
            "The initial model call completed and has a receipt in tool_receipts. {detail}"
        ));
    }
    settled(second.status_code(), result, &second)
}
