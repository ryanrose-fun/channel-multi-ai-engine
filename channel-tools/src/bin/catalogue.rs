use channel_site::{PRUNE, UPSERT, snapshot};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use std::{collections::HashSet, error::Error, fs};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn generate(data: &Value, metrics: Option<&Value>, at: &str) -> Result<String> {
    let mut ids = HashSet::new();
    let mut sql = String::new();
    if metrics.is_none() {
        sql.push_str(include_str!(
            "../../../migrations/0004_openrouter_models.sql"
        ));
    }
    let stamp = quote(at);
    for model in data.as_array().ok_or("Expected catalogue array")? {
        let id = model["id"]
            .as_str()
            .filter(|s| !s.is_empty() && !s.contains('\0'))
            .ok_or("Invalid model id")?;
        if !ids.insert(id.to_string()) {
            return Err("Duplicate model id".into());
        }
        if metrics.is_some() {
            continue;
        }
        let name = model["name"]
            .as_str()
            .filter(|s| !s.is_empty() && !s.contains('\0'))
            .ok_or("Invalid model name")?;
        let context = model["context_length"]
            .as_f64()
            .filter(|n| n.fract() == 0. && n.abs() <= 9007199254740991.)
            .map(|n| (n as i64).to_string())
            .unwrap_or("NULL".into());
        sql.push_str(&format!("\nINSERT OR REPLACE INTO openrouter_models (id,name,context_length,metadata,fetched_at) VALUES ({},{},{context},{},{stamp});",quote(id),quote(name),quote(&model.to_string())));
    }
    if ids.is_empty() {
        return Err("Empty catalogue".into());
    }
    if let Some(d) = metrics {
        let rows = snapshot(&ids, d, at, false)?;
        sql.push_str(include_str!(
            "../../../migrations/0005_openrouter_model_metrics.sql"
        ));
        for chunk in rows.chunks(100) {
            sql.push_str(&format!(
                "\n{};",
                UPSERT.replace('?', &quote(&serde_json::to_string(chunk)?))
            ))
        }
        sql.push_str(&format!("\n{};", PRUNE.replace('?', &stamp)));
    } else {
        sql.push_str(&format!(
            "\nDELETE FROM openrouter_models WHERE fetched_at < {stamp};"
        ))
    }
    Ok(sql)
}
fn read(path: &str) -> Result<Value> {
    Ok(serde_json::from_slice::<Value>(&fs::read(path)?)?["data"].take())
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let (models, metrics, dest) = match args.as_slice() {
        [m, d] => (read(m)?, None, d),
        [m, s, d] => (read(m)?, Some(read(s)?), d),
        _ => return Err("Usage: catalogue models.json [metrics.json] output.sql".into()),
    };
    let at = DateTime::<Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(SecondsFormat::Millis, true);
    fs::write(dest, generate(&models, metrics.as_ref(), &at)?)?;
    println!("Prepared {dest}");
    Ok(())
}
#[test]
fn validate() {
    use serde_json::json;
    let row = json!({"id":"x","name":"L'eau","context_length":3.2});
    assert!(
        generate(&json!([row]), None, "date")
            .unwrap()
            .contains("'L''eau',NULL")
    );
    assert!(generate(&json!([row, row]), None, "date").is_err());
    assert!(generate(&json!([]), None, "date").is_err());
}
