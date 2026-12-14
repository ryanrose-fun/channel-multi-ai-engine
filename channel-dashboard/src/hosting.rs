use super::*;
const PATH: &str = "/v1/hosting";
pub fn load() {
    spawn_local(async {
        if let Err(e) = list().await {
            set("host-status", &e.message)
        }
    })
}
async fn list() -> Result<()> {
    let result = read(PATH).await?;
    set("host-list", "");
    for model in rows(&result["models"]) {
        let name = s(&model["filename"]);
        let state = if model["state"] == "stored" {
            "Stored privately"
        } else {
            "Incomplete upload"
        };
        let line = el("p", &format!("{name} · {state} "));
        let button = el("button", "Remove");
        let msg = format!("Remove {name} from your workspace?");
        let path = format!("{PATH}/{}", enc(s(&model["id"])));
        on(&button, "click", move |e| {
            if !win().confirm_with_message(&msg).unwrap_or(false) {
                return;
            }
            let b: Element = e.current_target().unwrap().unchecked_into();
            flag(&b, "disabled", true);
            let path = path.clone();
            spawn_local(async move {
                match send(&path, "DELETE", &val("agencyKey"), None, &[], false).await {
                    Ok(_) => load(),
                    Err(e) => {
                        flag(&b, "disabled", false);
                        set("host-status", &e.message)
                    }
                }
            })
        });
        append(&line, &[&button]);
        append(&get("host-list"), &[&line])
    }
    Ok(())
}
async fn upload(file: web_sys::File) -> Result<()> {
    if JsFuture::from(file.slice_with_f64_and_f64(0., 4.)?.text())
        .await?
        .as_string()
        .as_deref()
        != Some("GGUF")
    {
        return Err(Failure::new("Choose a GGUF model file."));
    }
    let bytes = file.size() as u64;
    let key = val("agencyKey");
    let d = api(
        PATH,
        &key,
        Some(json!({"filename":file.name(),"bytes":bytes})),
    )
    .await?;
    let size = d["partSize"]
        .as_u64()
        .filter(|v| *v > 0)
        .ok_or_else(|| Failure::new("Invalid upload part size."))?;
    let base = format!("{PATH}/{}", enc(s(&d["id"])));
    let mut offset = 0;
    let mut parts = vec![];
    while offset < bytes {
        set(
            "host-status",
            &format!("Uploading {}%", offset * 100 / bytes),
        );
        let end = offset.saturating_add(size).min(bytes);
        let blob = file.slice_with_f64_and_f64(offset as f64, end as f64)?;
        parts.push(
            send(
                &format!("{base}/parts/{}", parts.len() + 1),
                "PUT",
                &key,
                Some(blob.into()),
                &[],
                false,
            )
            .await?,
        );
        offset = end;
    }
    api(
        &format!("{base}/complete"),
        &key,
        Some(json!({"parts":parts})),
    )
    .await?;
    set("host-status", "Model stored privately.");
    put("host-file", "");
    Ok(())
}
pub fn start() {
    listen("host-form", "submit", |e| {
        e.prevent_default();
        let input = get("host-file");
        let Some(file) = input
            .unchecked_ref::<HtmlInputElement>()
            .files()
            .and_then(|files| files.get(0))
        else {
            return;
        };
        let button = get("host-form").query_selector("button").unwrap().unwrap();
        flag(&button, "disabled", true);
        flag(&input, "disabled", true);
        spawn_local(async move {
            if let Err(e) = upload(file).await {
                set("host-status", &e.message)
            }
            flag(&button, "disabled", false);
            flag(&input, "disabled", false);
            let _ = list().await;
        })
    })
}
