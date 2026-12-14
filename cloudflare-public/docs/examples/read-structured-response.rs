//! Pipe a Responses envelope into stdin. Requires serde_json 1.
use serde_json::Value;
use std::{io, process::ExitCode};

pub fn read_answer(response: &Value) -> Result<Value, String> {
    if response["status"] != "completed" {
        let reason = response["incomplete_details"]["reason"]
            .as_str()
            .unwrap_or("unknown");
        return Err(format!("Incomplete response ({reason})"));
    }
    let mut text = String::new();
    for item in response["output"].as_array().ok_or("Missing output")? {
        if item["type"] != "message" || item["status"] != "completed" {
            return Err("Expected a completed message containing JSON".into());
        }
        for part in item["content"]
            .as_array()
            .ok_or("Missing message content")?
        {
            if part["type"] != "output_text" {
                return Err("Expected JSON text".into());
            }
            text.push_str(part["text"].as_str().ok_or("Missing text")?);
        }
    }
    serde_json::from_str(&text).map_err(|e| e.to_string())
}
fn main() -> ExitCode {
    match serde_json::from_reader(io::stdin().lock())
        .map_err(|e| e.to_string())
        .and_then(|v| read_answer(&v))
    {
        Ok(answer) => {
            println!("{answer}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
