//! One billable request. Change the example origin to your gateway.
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

async fn request(req: reqwest::RequestBuilder, key: &str) -> Result<Value> {
    let response = req.bearer_auth(key).send().await?;
    let status = response.status();
    let data: Value = response.json().await?;
    if !status.is_success() {
        return Err(format!(
            "HTTP {status} {} request {}",
            data["error"], data["request"]
        )
        .into());
    }
    Ok(data)
}

pub async fn run(client: &Client, base: &str, key: &str) -> Result<()> {
    let identity = &request(client.get(format!("{base}/key")), key).await?["data"];
    if identity["scope"] != "client" || !identity["client"].is_string() {
        return Err("Use a client key".into());
    }
    let document=[
 "Purchase order PO-204. Revision A requested 30 cartons of A4 at £18.50 per carton.",
 "Signed amendment B replaces line 1 with 24 cartons at the same unit price.",
 "Delivery to the central print room is due on 14 March 2027. Freight is included. VAT is excluded.",
 "Return a JSON object with order_id, net_pence (integer, excluding VAT), and delivery_date (YYYY-MM-DD)."
 ].join("\n");
    let body = json!({"models":["gpt-5.4-mini","gemini-3.1-flash-lite"],
 "messages":[{"role":"user","content":document}],"max_tokens":128,"response_format":{"type":"json_object"}});
    let answer = request(
        client.post(format!("{base}/chat/completions")).json(&body),
        key,
    )
    .await?;
    let id = answer["channel"]["request"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing request ID")?;
    println!("Channel request {id}");
    let receipt = &request(
        client
            .get(format!("{base}/generation"))
            .query(&[("id", id)]),
        key,
    )
    .await?["data"];
    if receipt["status"] != "settled" {
        return Err("Receipt is not settled".into());
    }
    let month = receipt["settled_at"]
        .as_str()
        .and_then(|v| v.get(..7))
        .ok_or("Missing settlement month")?;
    let statement = request(
        client
            .get(format!("{base}/statement"))
            .query(&[("month", month)]),
        key,
    )
    .await?;
    let mut rows = statement["requests"]
        .as_array()
        .ok_or("Missing requests")?
        .iter()
        .filter(|row| row["request"] == id);
    let row = rows.next().ok_or("No matching charge")?;
    let amount = receipt["micro_gbp"]
        .as_u64()
        .filter(|n| *n <= 9_007_199_254_740_991)
        .ok_or("Invalid charge")?;
    if rows.next().is_some()
        || statement["client"] != identity["client"]
        || row["held_micro_gbp"] != 0
        || row["micro_gbp"] != amount
        || answer["channel"]["micro_gbp"] != amount
        || !receipt["attempts"].is_array()
        || row["routing_attempts"] != receipt["attempts"]
    {
        return Err("Statement and receipt do not reconcile".into());
    }
    println!(
        "Client {} charge GBP {}.{:06} attempts {}",
        identity["client"],
        amount / 1_000_000,
        amount % 1_000_000,
        receipt["attempts"]
    );
    let choice = &answer["choices"][0];
    if choice["finish_reason"] != "stop" {
        return Err("Incomplete answer".into());
    }
    let extracted: Value =
        serde_json::from_str(choice["message"]["content"].as_str().ok_or("No answer")?)?;
    if extracted != json!({"order_id":"PO-204","net_pence":44400,"delivery_date":"2027-03-14"}) {
        return Err("Incorrect document answer".into());
    }
    println!("Verified document answer and one settled statement charge. {extracted}");
    Ok(())
}
