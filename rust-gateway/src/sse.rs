use crate::{
    compat,
    provider::{Completion, Events, Route},
    stream::Decoder,
};
use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt;
use serde_json::{Value as V, json};
use worker::*;
pub struct Output {
    tx: UnboundedSender<Result<Vec<u8>>>,
    responses: bool,
    started: std::cell::Cell<bool>,
    usage: bool,
    id: String,
    limit: Option<u64>,
}
impl Output {
    pub fn new(path: &str, body: &V, id: &str) -> Result<(Self, Response)> {
        let (tx, rx) = unbounded();
        let mut out = Response::from_stream(rx)?;
        out.headers_mut().set("Content-Type", "text/event-stream")?;
        out.headers_mut().set("Cache-Control", "no-store")?;
        out.headers_mut().set("X-Channel-Request-Id", id)?;
        let this = Self {
            tx,
            started: Default::default(),
            responses: path == "/v1/responses",
            usage: body["stream_options"]["include_usage"] != false,
            id: id.to_owned(),
            limit: body["max_tokens"].as_u64(),
        };
        if this.responses {
            let v = json!({"id":id,"object":"response","created_at":Date::now().as_millis()/1000,"status":"in_progress","error":null,"incomplete_details":null,"output":[],"model":body["model"],"store":false});
            this.response_event("response.created", &v);
            this.response_event("response.in_progress", &v);
        }
        Ok((this, out))
    }
    fn send(&self, s: String) {
        // A client may have gone away. Continue consuming usage and settling the reservation.
        let _ = self.tx.unbounded_send(Ok(s.into_bytes()));
    }
    fn event(&self, kind: &str, mut v: V) {
        v["type"] = json!(kind);
        self.send(format!("event: {kind}\ndata: {v}\n\n"))
    }
    fn response_event(&self, kind: &str, v: &V) {
        self.event(kind, json!({"response":v}))
    }
    fn start_message(&self, refusal: bool) {
        if self.started.replace(true) {
            return;
        }
        let id = format!("msg_{}", self.id);
        self.event("response.output_item.added",json!({"output_index":0,"item":{"id":id,"type":"message","status":"in_progress","role":"assistant","content":[]}}));
        let part = if refusal {
            json!({"type":"refusal","refusal":""})
        } else {
            json!({"type":"output_text","text":"","annotations":[]})
        };
        self.event(
            "response.content_part.added",
            json!({"output_index":0,"content_index":0,"item_id":id,"part":part}),
        );
    }
    pub fn started(&self) -> bool {
        self.started.get()
    }
    fn chunk(&self, v: V) {
        if !self.responses {
            self.started.set(true);
        }
        if self.responses {
            for (key, kind) in [
                ("content", "response.output_text.delta"),
                ("refusal", "response.refusal.delta"),
            ] {
                if let Some(delta) = v["choices"][0]["delta"][key]
                    .as_str()
                    .filter(|d| !d.is_empty())
                {
                    self.start_message(key == "refusal");
                    self.event(kind,json!({"item_id":format!("msg_{}",self.id),"output_index":0,"content_index":0,"delta":delta}))
                }
            }
        } else {
            self.send(format!("data: {v}\n\n"))
        }
    }
    pub async fn consume(&self, res: &mut Response, r: Route, rate: &str) -> Option<Completion> {
        let mut stream = res.stream().ok()?;
        let mut parser = Events::default();
        let mut decoder = Decoder::default();
        let mut bytes = 0usize;
        while let Some(item) = stream.next().await {
            let b = item.ok()?;
            bytes = bytes.checked_add(b.len())?;
            if bytes > 8 * 1024 * 1024 {
                return None;
            }
            for line in parser.feed(&b).ok()? {
                if let Some(v) = decoder.event(r, &line).ok()? {
                    self.chunk(v)
                }
            }
        }
        parser.finish().ok()?;
        decoder.finish(r, rate).ok()
    }
    pub async fn finish(self, result: Result<Response>) {
        let (status, value) = match result {
            Ok(mut res) => (res.status_code(), res.json::<V>().await.ok()),
            Err(_) => (502, None),
        };
        let data=value.unwrap_or_else(||json!({"error":"Stream interrupted. Check your statement.","request":self.id,"billing_status":"pending"}));
        if !self.responses {
            let mut last = if status == 200 && data["error"].is_null() {
                let mut v = json!({"id":data["id"],"object":"chat.completion.chunk","model":data["model"],"choices":[],"usage":data["usage"],"channel":data["channel"]});
                if let Some(t) = data.get("created") {
                    v["created"] = t.clone()
                }
                v
            } else {
                data
            };
            if !self.usage
                && let Some(o) = last.as_object_mut()
            {
                o.remove("usage");
            }
            self.send(format!("data: {last}\n\ndata: [DONE]\n\n"));
            return;
        }
        if status != 200 || !data["error"].is_null() {
            self.response_event("response.failed",&json!({"id":self.id,"status":"failed","error":data["error"],"billing_status":data["billing_status"]}));
            return;
        }
        let final_data = compat::reply(
            "/v1/responses",
            status,
            data,
            self.limit,
            Date::now().as_millis() / 1000,
        );
        for (index, item) in final_data["output"].as_array().unwrap().iter().enumerate() {
            if item["type"] == "function_call" {
                let mut pending = item.clone();
                pending["status"] = json!("in_progress");
                pending["arguments"] = json!("");
                self.event(
                    "response.output_item.added",
                    json!({"output_index":index,"item":pending}),
                );
                self.event(
                    "response.function_call_arguments.delta",
                    json!({"item_id":item["id"],"output_index":index,"delta":item["arguments"]}),
                );
                self.event("response.function_call_arguments.done",json!({"item_id":item["id"],"output_index":index,"arguments":item["arguments"]}));
            } else {
                let part = &item["content"][0];
                let refusal = part["type"] == "refusal";
                self.start_message(refusal);
                let mut done = json!({"item_id":item["id"],"output_index":index,"content_index":0});
                let key = if refusal { "refusal" } else { "text" };
                done[key] = part[key].clone();
                self.event(
                    if refusal {
                        "response.refusal.done"
                    } else {
                        "response.output_text.done"
                    },
                    done,
                );
                self.event("response.content_part.done",json!({"item_id":item["id"],"output_index":index,"content_index":0,"part":part}));
            }
            self.event(
                "response.output_item.done",
                json!({"item":item,"output_index":index}),
            );
        }
        self.response_event(
            if final_data["status"] == "completed" {
                "response.completed"
            } else {
                "response.incomplete"
            },
            &final_data,
        );
    }
}
