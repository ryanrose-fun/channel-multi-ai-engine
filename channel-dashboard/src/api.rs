use super::*;
use web_sys::{Headers, RequestCache, RequestCredentials, RequestInit, Response};

pub struct Failure {
    pub message: String,
    pub detail: V,
    pub http: u16,
    pub blocked: bool,
}
pub type Result<T> = std::result::Result<T, Failure>;
impl Failure {
    pub fn new(message: &str) -> Self {
        Self {
            message: message.into(),
            detail: V::Null,
            http: 0,
            blocked: false,
        }
    }
}
impl From<JsValue> for Failure {
    fn from(e: JsValue) -> Self {
        Self::new(
            &Reflect::get(&e, &"message".into())
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or("Network request failed".into()),
        )
    }
}
pub async fn send(
    path: &str,
    method: &str,
    key: &str,
    body: Option<JsValue>,
    headers: &[(&str, &str)],
    omit: bool,
) -> Result<V> {
    let init = RequestInit::new();
    init.set_method(method);
    init.set_cache(RequestCache::NoStore);
    if omit {
        init.set_credentials(RequestCredentials::Omit)
    }
    let h = Headers::new()?;
    if !key.is_empty() {
        h.set("Authorization", &format!("Bearer {key}"))?
    }
    for &(k, v) in headers {
        h.set(k, v)?
    }
    init.set_headers(&h);
    if let Some(b) = body {
        init.set_body(&b)
    }
    let res: Response = JsFuture::from(win().fetch_with_str_and_init(path, &init))
        .await?
        .dyn_into()
        .map_err(|_| Failure::new("Invalid response"))?;
    let body = JsFuture::from(res.text()?)
        .await?
        .as_string()
        .unwrap_or_default();
    let data: V =
        serde_json::from_str(&body).map_err(|_| Failure::new("Could not read the response."))?;
    if res.ok() {
        return Ok(data);
    }
    Err(Failure {
        message: data["error"].as_str().unwrap_or("Request failed").into(),
        detail: data,
        http: res.status(),
        blocked: res.headers().get("x-should-retry")?.as_deref() == Some("false"),
    })
}
pub async fn api(path: &str, key: &str, body: Option<V>) -> Result<V> {
    send(
        path,
        if body.is_some() { "POST" } else { "GET" },
        key,
        body.map(|v| v.to_string().into()),
        &[("Content-Type", "application/json")],
        false,
    )
    .await
}
pub async fn read(path: &str) -> Result<V> {
    api(path, &val("agencyKey"), None).await
}
pub async fn post(path: &str, data: V) -> Result<V> {
    api(path, &val("agencyKey"), Some(data)).await
}
