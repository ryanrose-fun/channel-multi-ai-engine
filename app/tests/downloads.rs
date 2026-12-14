//! Compile and exercise the same sources that visitors download.
#[allow(dead_code)]
#[path = "../../cloudflare-public/docs/examples/channel-chat.rs"]
mod chat;
#[allow(dead_code)]
#[path = "../../cloudflare-public/docs/examples/check-agency-document.rs"]
mod document;
#[allow(dead_code)]
#[path = "../../cloudflare-public/docs/examples/read-structured-response.rs"]
mod reader;
#[allow(dead_code)]
#[path = "../../cloudflare-public/docs/stock-lookup.rs"]
mod stock;

use axum::{Json, Router, body::to_bytes, extract::Request};
use reqwest::Client;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

type Calls = Arc<Mutex<Vec<(String, Value)>>>;
async fn fixture(responses: Vec<Value>) -> (String, Calls) {
    let replies = Arc::new(Mutex::new(VecDeque::from(responses)));
    let calls: Calls = Default::default();
    let history = calls.clone();
    let router = Router::new().fallback(move |r: Request| {
        let replies = replies.clone();
        let history = history.clone();
        async move {
            assert_eq!(r.headers()["authorization"], "Bearer synthetic");
            let path = format!("{} {}", r.method(), r.uri());
            let body = to_bytes(r.into_body(), 16000).await.unwrap();
            let payload = if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&body).unwrap()
            };
            history.lock().unwrap().push((path, payload));
            let answer = replies
                .lock()
                .unwrap()
                .pop_front()
                .expect("Unexpected request");
            Json(answer)
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, calls)
}
fn client() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .unwrap()
}
#[tokio::test]
async fn chat_sends_one_capped_request() {
    let (url,calls)=fixture(vec![json!({"choices":[{"message":{"content":"OK"}}],"channel":{"request":"demo","micro_gbp":3}})]).await;
    chat::run(&client(), &url, "synthetic").await.unwrap();
    let history = calls.lock().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].0, "POST /v1/chat/completions");
    assert_eq!(
        history[0].1,
        json!({"model":"gpt-5.4-mini","messages":[{"role":"user","content":"Reply with OK."}],"max_tokens":16})
    );
}

#[test]
fn structured_answer_requires_completed_text() {
    let mut envelope = json!({"status":"completed","output":[{"type":"message","status":"completed","content":[{"type":"output_text","text":"{\"x\":"},{"type":"output_text","text":"1}"}]}]});
    assert_eq!(reader::read_answer(&envelope).unwrap(), json!({"x":1}));
    for (ptr, value) in [
        ("/status", "incomplete"),
        ("/output/0/status", "incomplete"),
        ("/output/0/type", "function_call"),
        ("/output/0/content/1/type", "refusal"),
        ("/output/0/content/0/text", "invalid"),
    ] {
        let mut bad = envelope.clone();
        *bad.pointer_mut(ptr).unwrap() = json!(value);
        assert!(reader::read_answer(&bad).is_err());
    }
    envelope["status"] = json!("incomplete");
    envelope["incomplete_details"] = json!({"reason":"max_output_tokens"});
    assert!(
        reader::read_answer(&envelope)
            .unwrap_err()
            .contains("max_output_tokens")
    );
}
#[tokio::test]
async fn stock_lookup_validates_before_replying() {
    for valid in [true, false] {
        let args = if valid {
            json!({"sku":"A17"})
        } else {
            json!({"sku":"B99"})
        };
        let assistant = json!({"role":"assistant","content":null,"tool_calls":[{"id":"call-7","type":"function","function":{"name":"stock","arguments":args.to_string()}}]});
        let (url,calls)=fixture(vec![json!({"channel":{"request":"one","micro_gbp":1},"choices":[{"finish_reason":"tool_calls","message":assistant}]}),json!({"channel":{"request":"two","micro_gbp":2},"choices":[{"finish_reason":"stop","message":{"content":"37"}}]})]).await;
        let result = stock::run(&client(), &url, "synthetic").await;
        let history = calls.lock().unwrap();
        assert_eq!(history.len(), if valid { 2 } else { 1 });
        assert!(
            history
                .iter()
                .all(|(p, b)| p == "POST /v1/chat/completions" && b["model"] == "channel/auto")
        );
        assert_eq!(history[0].1["tool_choice"], "required");
        assert_eq!(history[0].1["parallel_tool_calls"], false);
        if valid {
            result.unwrap();
            assert_eq!(history[1].1["messages"][1], assistant);
            assert_eq!(
                history[1].1["messages"][2],
                json!({"role":"tool","tool_call_id":"call-7","content":"37"})
            );
        } else {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("Unexpected stock code")
            )
        }
    }
}
#[tokio::test]
async fn document_requires_one_matching_settlement() {
    for invalid in ["", "duplicate", "amount", "order"] {
        let attempts = json!([{"provider":"openai","outcome":"served"}]);
        let row =
            json!({"request":"abc","held_micro_gbp":0,"micro_gbp":53,"routing_attempts":attempts});
        let mut rows = vec![row.clone()];
        if invalid == "duplicate" {
            rows.push(row)
        }
        if invalid == "amount" {
            rows[0]["micro_gbp"] = json!(52)
        }
        let extracted = json!({"order_id":"PO-204","net_pence":if invalid=="order"{55500}else{44400},"delivery_date":"2027-03-14"});
        let (url,calls)=fixture(vec![
 json!({"data":{"client":"demo","scope":"client"}}),
 json!({"channel":{"request":"abc","micro_gbp":53},"choices":[{"finish_reason":"stop","message":{"content":extracted.to_string()}}]}),
 json!({"data":{"status":"settled","settled_at":"2027-03-14","micro_gbp":53,"attempts":attempts}}),
 json!({"client":"demo","requests":rows})
 ]).await;
        let result = document::run(&client(), &url, "synthetic").await;
        assert_eq!(result.is_ok(), invalid.is_empty(), "{invalid} {result:?}");
        let history = calls.lock().unwrap();
        assert_eq!(
            history.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
            [
                "GET /v1/key",
                "POST /v1/chat/completions",
                "GET /v1/generation?id=abc",
                "GET /v1/statement?month=2027-03"
            ]
        );
        assert!(
            history[1].1["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("24 cartons")
        );
    }
}
