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
        .timeout(Duration::from_secs(90))
        .redirect(Policy::none())
        .build()?;
    run(&client, "https://app.example.com/v1", &key).await
}

pub async fn run(client: &Client, base: &str, key: &str) -> Result<()> {
    let response=client.post(format!("{base}/chat/completions")).bearer_auth(key).json(&json!({
 "model":"gpt-5.4-mini","messages":[{"role":"user","content":"Reply with OK."}],"max_tokens":16
 })).send().await.map_err(|error|format!("Check the statement before retrying an uncertain request. {error}"))?;
    let status = response.status();
    let body: Value = response.json().await?;
    if !status.is_success() {
        return Err(format!("HTTP {status} {body}").into());
    }
    println!(
        "{}",
        body["choices"][0]["message"]["content"]
            .as_str()
            .ok_or("Missing answer")?
    );
    println!(
        "{}",
        serde_json::to_string_pretty(body.get("channel").ok_or("Missing receipt")?)?
    );
    Ok(())
}
