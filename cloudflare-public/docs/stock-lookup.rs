//! Two billable requests. Change the example origin to your gateway.
//! Use reqwest 0.12 with json and rustls-tls, serde_json 1 and tokio 1 with macros and rt-multi-thread.
use reqwest::{Client, redirect::Policy};
use serde_json::{Value, json};
use std::{env, time::Duration};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[tokio::main]
async fn main() -> Result<()> {
    let key = env::var("CHANNEL_API_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or("Set CHANNEL_API_KEY to a Channel client key")?;
    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .redirect(Policy::none())
        .build()?;
    run(&client, "https://app.example.com/v1", &key).await
}

async fn chat(client: &Client, base: &str, key: &str, mut body: Value) -> Result<Value> {
    body["model"] = json!("channel/auto");
    let response = client
        .post(format!("{base}/chat/completions"))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await?;
    let status = response.status();
    let reply: Value = response.json().await?;
    if !status.is_success() {
        return Err(format!("HTTP {status} {reply}").into());
    }
    println!(
        "Receipt {} micro-GBP {}",
        reply["channel"]["request"], reply["channel"]["micro_gbp"]
    );
    Ok(reply["choices"][0].clone())
}

pub async fn run(client: &Client, base: &str, key: &str) -> Result<()> {
    let question =
        json!({"role":"user","content":"Look up stock for A17. Reply with the quantity only."});
    let first=chat(client,base,key,json!({
 "messages":[question],
 "tools":[{"type":"function","function":{
 "name":"stock","description":"Look up units available for a stock code.",
 "parameters":{"type":"object","properties":{"sku":{"type":"string"}},"required":["sku"],"additionalProperties":false}
 }}],
 "tool_choice":"required","parallel_tool_calls":false
 })).await?;
    if first["finish_reason"] != "tool_calls" {
        return Err("Expected a completed tool call".into());
    }
    let assistant = &first["message"];
    let [call] = assistant["tool_calls"]
        .as_array()
        .ok_or("Missing tool calls")?
        .as_slice()
    else {
        return Err("Expected one call".into());
    };
    if call["type"] != "function" || call["function"]["name"] != "stock" {
        return Err("Unexpected tool call".into());
    }
    let id = call["id"]
        .as_str()
        .filter(|id| !id.trim().is_empty())
        .ok_or("Missing call ID")?;
    let args: Value = serde_json::from_str(
        call["function"]["arguments"]
            .as_str()
            .ok_or("Missing arguments")?,
    )?;
    if args != json!({"sku":"A17"}) {
        return Err("Unexpected stock code".into());
    }
    let inventory = std::collections::HashMap::from([("A17", 37)]);
    let quantity = inventory
        .get(args["sku"].as_str().ok_or("Missing SKU")?)
        .ok_or("Unknown item")?;
    let result = json!({"role":"tool","tool_call_id":id,"content":quantity.to_string()});
    let answer = chat(
        client,
        base,
        key,
        json!({"messages":[question,assistant,result]}),
    )
    .await?;
    if answer["finish_reason"] != "stop" {
        return Err("Incomplete answer".into());
    }
    println!(
        "{}",
        answer["message"]["content"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Expected a complete text answer")?
    );
    Ok(())
}
