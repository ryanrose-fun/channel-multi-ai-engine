use super::*;
use tokio::{net::TcpListener, task::JoinHandle};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct Instance {
    base: String,
    task: JoinHandle<std::io::Result<()>>,
    client: reqwest::Client,
}
impl Instance {
    async fn start(mut p: Preview) -> Result<Self> {
        let socket = TcpListener::bind("127.0.0.1:0").await?;
        p.host = socket.local_addr()?.to_string();
        let base = format!("http://{}", p.host);
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let task = tokio::spawn(async move { axum::serve(socket, router(p)).await });
        Ok(Self { base, task, client })
    }
    async fn api(&self, path: &str, key: &str, data: Option<V>) -> Result<V> {
        let url = format!("{}{path}", self.base);
        let req = if let Some(body) = data {
            self.client.post(url).json(&body)
        } else {
            self.client.get(url)
        };
        let res = req.bearer_auth(key).send().await?;
        let status = res.status();
        let data = res.json::<V>().await?;
        if !status.is_success() {
            return Err(format!("{status} {data}").into());
        }
        Ok(data)
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        self.task.abort()
    }
}
pub async fn run(path: &Path) -> Result<()> {
    let mut token = String::new();
    eprintln!("Waiting for provider credential on standard input");
    std::io::stdin().read_line(&mut token)?;
    if token.trim().is_empty() {
        return Err("Empty credential".into());
    }
    let first = Instance::start(Preview::new(db::open(path)?, 0)?).await?;
    let session = first.api("/session", "", Some(json!({}))).await?;
    let admin = session["key"].as_str().ok_or("Missing session")?;
    let created = first
        .api(
            "/clients",
            admin,
            Some(json!({"name":"Channel provider pilot"})),
        )
        .await?;
    let key = created["key"].as_str().ok_or("Missing client key")?;
    first
        .api("/demo/topup", admin, Some(json!({"id":"pilot-funding"})))
        .await?;
    let d = first.api("/statement", admin, None).await?;
    let agency = d["receipts"][0]["payment"]
        .as_str()
        .and_then(|s| s.strip_suffix("-pilot-funding"))
        .ok_or("Missing receipt")?;
    drop(first);
    let mut state = Preview::new(db::open(path)?, 0)?;
    let fx = state
        .http
        .get("https://api.frankfurter.dev/v1/latest?base=USD&symbols=GBP")
        .send()
        .await?
        .error_for_status()?
        .json::<V>()
        .await?;
    state.token = token.trim().to_string();
    state.agency = agency.to_owned();
    state.fx = fx["rates"]["GBP"].as_f64().ok_or("Missing exchange rate")?;
    state.date = fx["date"]
        .as_str()
        .ok_or("Missing exchange date")?
        .to_string();
    let instance = Instance::start(state).await?;
    let question = "What instrument measures atmospheric pressure? Answer in one short sentence.";
    let answer = instance
        .api(
            "/v1/chat/completions",
            key,
            Some(json!({"model":"gpt-5.4-mini","messages":[{"role":"user","content":question}]})),
        )
        .await?;
    let statement = instance.api("/statement", admin, None).await?;
    let record = json!({"question":question,"answer":answer["choices"][0]["message"]["content"],"statement":statement});
    fs::write(
        "openai-pilot-statement.json",
        serde_json::to_vec_pretty(&record)?,
    )?;
    println!("{record}");
    Ok(())
}
