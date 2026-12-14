use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use web_sys::{FocusEvent, IntersectionObserver, IntersectionObserverEntry, MediaQueryList};

pub fn observe(target: &Element, mut change: impl FnMut(bool) + 'static) {
    let cb = Closure::<dyn FnMut(js_sys::Array)>::new(move |entries: js_sys::Array| {
        if let Ok(entry) = entries.get(0).dyn_into::<IntersectionObserverEntry>() {
            change(entry.is_intersecting())
        }
    });
    if let Ok(observer) = IntersectionObserver::new(cb.as_ref().unchecked_ref()) {
        observer.observe(target);
        cb.forget();
    }
}
pub fn motion() -> MediaQueryList {
    win()
        .match_media("(prefers-reduced-motion: reduce)")
        .unwrap()
        .unwrap()
}
struct Phrase {
    phrases: Vec<String>,
    index: usize,
    len: usize,
    deleting: bool,
}
impl Phrase {
    fn new(initial: String) -> Self {
        let len = initial.chars().count();
        Self {
            phrases: vec![
                initial,
                "Multi-model jobs. One API.".into(),
                "Automatic failover. One API.".into(),
                "Faster & cheaper. One API.".into(),
                "Your policies, enforced. One API.".into(),
                "Built-in security controls. One API.".into(),
            ],
            index: 0,
            len,
            deleting: true,
        }
    }
    fn full(&self) -> bool {
        self.len == self.phrases[self.index].chars().count()
    }
    fn step(&mut self) -> (String, i32) {
        if self.deleting {
            self.len = self.len.saturating_sub(1)
        } else {
            self.len += 1
        }
        let value = self.phrases[self.index].chars().take(self.len).collect();
        let delay = if self.len == 0 {
            self.index = (self.index + 1) % self.phrases.len();
            self.deleting = false;
            150
        } else if self.full() {
            self.deleting = true;
            2400
        } else if self.deleting {
            25
        } else {
            55
        };
        (value, delay)
    }
}
struct Heading {
    text: RefCell<Phrase>,
    visible: Cell<bool>,
    timer: Cell<i32>,
    advance: RefCell<Option<Closure<dyn FnMut()>>>,
    reduce: MediaQueryList,
}
impl Heading {
    fn schedule(&self, ms: i32) {
        let cb = self.advance.borrow();
        self.timer.set(
            win()
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.as_ref().unwrap().as_ref().unchecked_ref(),
                    ms,
                )
                .unwrap(),
        );
    }
    fn refresh(&self) {
        win().clear_timeout_with_handle(self.timer.get());
        if self.reduce.matches() {
            let mut t = self.text.borrow_mut();
            let first = t.phrases[0].clone();
            get("#hero-phrase").set_text_content(Some(&first));
            *t = Phrase::new(first);
        } else if self.visible.get() && !doc().hidden() {
            let t = self.text.borrow();
            self.schedule(if t.deleting && t.full() { 2400 } else { 55 })
        }
    }
}
fn heading() {
    let h = get("#hero-phrase");
    let state = Rc::new(Heading {
        text: RefCell::new(Phrase::new(text(&h))),
        visible: Cell::new(false),
        timer: Cell::new(0),
        advance: RefCell::new(None),
        reduce: motion(),
    });
    let weak = Rc::downgrade(&state);
    *state.advance.borrow_mut() = Some(Closure::new(move || {
        if let Some(st) = weak.upgrade() {
            let (value, ms) = st.text.borrow_mut().step();
            get("#hero-phrase").set_text_content(Some(&value));
            st.schedule(ms)
        }
    }));
    for target in [
        doc().unchecked_into::<EventTarget>(),
        state.reduce.clone().unchecked_into::<EventTarget>(),
    ] {
        let st = state.clone();
        on(
            &target,
            if target.is_instance_of::<Document>() {
                "visibilitychange"
            } else {
                "change"
            },
            move |_| st.refresh(),
        )
    }
    observe(&h.parent_element().unwrap(), move |visible| {
        state.visible.set(visible);
        state.refresh()
    });
}

fn preview(visible: bool) {
    get(".agent-preview")
        .unchecked_into::<HtmlElement>()
        .set_hidden(!visible)
}
fn in_wrap(target: Option<EventTarget>) -> bool {
    target
        .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
        .is_some_and(|node| get(".agent-wrap").contains(Some(&node)))
}
async fn copy(t: &str) -> Result<(), JsValue> {
    let clipboard = win().navigator().clipboard();
    if clipboard.is_undefined() {
        return Err(JsValue::UNDEFINED);
    }
    JsFuture::from(clipboard.write_text(t)).await.map(|_| ())
}
fn prompt() {
    const PROMPT: &str = include_str!("agent-prompt.txt");
    let button = get("#use-agent");
    let wrap = el("div", "");
    wrap.set_class_name("agent-wrap");
    button.before_with_node_1(&wrap).unwrap();
    let popup = el("div", "");
    popup.set_class_name("agent-preview");
    attr(&popup, "hidden", "");
    let caption = el("div", "Copies this prompt for your agent");
    caption.set_id("agent-preview-label");
    let pre = el("pre", PROMPT.trim_end());
    attr(&pre, "tabindex", "0");
    attr(&pre, "aria-labelledby", "agent-preview-label");
    append(&popup, &[&caption, &pre]);
    append(&wrap, &[&button, &popup]);
    for name in ["pointerenter", "focusin"] {
        on(&wrap, name, |_| preview(true))
    }
    on(&wrap, "pointerleave", |_| {
        if !in_wrap(doc().active_element().map(Into::into)) {
            preview(false)
        }
    });
    on(&wrap, "focusout", |e| {
        if !in_wrap(e.unchecked_into::<FocusEvent>().related_target()) {
            preview(false)
        }
    });
    on(&doc(), "pointerdown", |e| {
        if !in_wrap(e.target()) {
            preview(false)
        }
    });
    on(&doc(), "keydown", |e| {
        let p = get(".agent-preview");
        if e.unchecked_into::<KeyboardEvent>().key() == "Escape" && !p.has_attribute("hidden") {
            if p.contains(doc().active_element().as_deref()) {
                focus(&get("#use-agent"))
            }
            preview(false)
        }
    });
    let reset = Closure::<dyn FnMut()>::new(|| {
        get("#use-agent span").set_text_content(Some("Use your agent"))
    })
    .into_js_value();
    let timer = Rc::new(Cell::new(0));
    on(&button, "click", move |_| {
        preview(true);
        let timer = timer.clone();
        let reset = reset.clone();
        spawn_local(async move {
            if copy(PROMPT.trim_end()).await.is_ok() {
                get("#use-agent span").set_text_content(Some("Prompt copied"));
                win().clear_timeout_with_handle(timer.get());
                timer.set(
                    win()
                        .set_timeout_with_callback_and_timeout_and_arguments_0(
                            reset.unchecked_ref(),
                            2200,
                        )
                        .unwrap(),
                );
            } else {
                let _ = win().prompt_with_message_and_default(
                    "Copy this prompt into your AI agent",
                    PROMPT.trim_end(),
                );
            }
        })
    })
}
fn request(model: &str) -> String {
    format!(
        "{{\n  \"model\": {},\n  \"messages\": [\n    {{\n      \"role\": \"user\",\n      \"content\": \"Hello\"\n    }}\n  ]\n}}",
        serde_json::Value::from(model)
    )
}
pub fn start() {
    prompt();
    heading();
    if let Some(model) = web_sys::UrlSearchParams::new_with_str(&win().location().search().unwrap())
        .unwrap()
        .get("request")
        .filter(|v| !v.is_empty())
    {
        get("#preview-title").set_text_content(Some(&model));
        get("#code").set_text_content(Some(&request(&model)));
        on(&get("#copy"), "click", |_| {
            spawn_local(async {
                let _ = copy(&text(&get("#code"))).await;
            })
        });
        let _ = get("#request")
            .unchecked_into::<HtmlDialogElement>()
            .show_modal();
    }
}
#[test]
fn animation_cycles() {
    let mut p = Phrase::new("A🌍".into());
    assert_eq!(p.step(), ("A".into(), 25));
    assert_eq!(p.step(), ("".into(), 150));
    assert_eq!(p.step(), ("M".into(), 55));
    while !p.full() {
        p.step();
    }
    assert!(p.deleting);
    assert_eq!(p.index, 1);
}
#[test]
fn escaped_model() {
    let id = "a/b\"\n🦀";
    let v: serde_json::Value = serde_json::from_str(&request(id)).unwrap();
    assert_eq!(v["model"], id);
    assert_eq!(v["messages"][0]["role"], "user");
}
