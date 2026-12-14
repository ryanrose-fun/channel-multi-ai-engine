use super::*;
use std::rc::Rc;
fn screens() -> V {
    serde_json::from_str(include_str!("demo.json")).unwrap()
}
fn render(i: usize) {
    let data = screens();
    let pages = rows(&data);
    let index = if i < pages.len() { i } else { 0 };
    let screen = &pages[index];
    set(
        "steps",
        &format!(
            "Step {} of {} · {}",
            index + 1,
            pages.len(),
            s(&screen["label"])
        ),
    );
    for id in ["title", "copy", "next"] {
        set(id, s(&screen[id]))
    }
    set("details", "");
    for item in rows(&screen["rows"]) {
        let line = el("div", "");
        append(&line, &[&el("dt", s(&item[0])), &el("dd", s(&item[1]))]);
        append(&get("details"), &[&line])
    }
    if let Ok(Some(storage)) = win().session_storage() {
        let _ = storage.set_item("channelDemoStep", &index.to_string());
    }
}
pub fn start() {
    if query("order").is_some() {
        let _ = win()
            .location()
            .replace(&format!("/workspace{}", win().location().search().unwrap()));
        return;
    }
    let count = rows(&screens()).len();
    let step = win()
        .session_storage()
        .ok()
        .flatten()
        .and_then(|storage| storage.get_item("channelDemoStep").ok().flatten())
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&i| i < count)
        .unwrap_or_default();
    render(step);
    let state = Rc::new(Cell::new(step));
    for id in ["next", "restart"] {
        let state = state.clone();
        listen(id, "click", move |_| {
            let i = if id == "restart" {
                0
            } else {
                (state.get() + 1) % count
            };
            state.set(i);
            render(i)
        })
    }
}
#[test]
fn eight_steps() {
    let data = screens();
    assert_eq!(rows(&data).len(), 8);
    assert_eq!(data[7]["rows"][2][1], gbp(20_000_000 - 68));
}
