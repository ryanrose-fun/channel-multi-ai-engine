use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::{env, process, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = env::var("CHANNEL_API_KEY").map_err(|_| "Set CHANNEL_API_KEY to a Channel client key")?;
    let client = Client::builder().timeout(Duration::from_secs(90)).build()?;
    let response = client.post("https://app.example.com/v1/chat/completions")
        .bearer_auth(key).json(&json!({"model":"gpt-5.4-mini","messages":[{"role":"user","content":"Reply with OK."}],"max_tokens":16})).send()?;
    let status = response.status();
    let body: Value = response.json()?;
    if !status.is_success() { eprintln!("{}", body); process::exit(1); }
    println!("{}", body["choices"][0]["message"]["content"]);
    println!("{}", serde_json::to_string_pretty(&body["channel"])?);
    Ok(())
}

