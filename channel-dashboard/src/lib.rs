use js_sys::{Date, Reflect};
use serde_json::{Value as V, json};
use std::{cell::Cell, future::Future};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Document, Element, Event, EventTarget, HtmlElement, HtmlInputElement, Window};
mod account;
mod activity;
mod api;
mod demo;
mod hosting;
mod keys;
mod payments;
mod playground;
mod preview;
mod routing;
mod search;
mod workspace;
use api::*;
fn win() -> Window {
    web_sys::window().unwrap()
}
fn doc() -> Document {
    win().document().unwrap()
}
fn get(id: &str) -> Element {
    doc()
        .get_element_by_id(id)
        .unwrap_or_else(|| panic!("missing #{id}"))
}
fn el(tag: &str, t: &str) -> Element {
    let e = doc().create_element(tag).unwrap();
    e.set_text_content(Some(t));
    e
}
fn append(e: &Element, items: &[&Element]) {
    for item in items {
        e.append_child(item).unwrap();
    }
}
fn children(e: &Element, sel: &str) -> Vec<Element> {
    let a = e.query_selector_all(sel).unwrap();
    (0..a.length())
        .map(|i| a.item(i).unwrap().unchecked_into())
        .collect()
}
fn all(sel: &str) -> Vec<Element> {
    children(&get_body(), sel)
}
fn get_body() -> Element {
    doc().body().unwrap().into()
}
fn attr(e: &Element, k: &str, v: &str) {
    e.set_attribute(k, v).unwrap()
}
fn flag(e: &Element, k: &str, on: bool) {
    if on {
        attr(e, k, "")
    } else {
        e.remove_attribute(k).unwrap()
    }
}
fn hidden(id: &str, on: bool) {
    flag(&get(id), "hidden", on)
}
fn set(id: &str, t: &str) {
    get(id).set_text_content(Some(t))
}
fn text(e: &Element) -> String {
    e.text_content().unwrap_or_default()
}
fn prop(e: &Element, key: &str) -> String {
    Reflect::get(e, &key.into())
        .unwrap()
        .as_string()
        .unwrap_or_default()
}
fn val(id: &str) -> String {
    prop(&get(id), "value")
}
fn put(id: &str, v: &str) {
    Reflect::set(&get(id), &"value".into(), &v.into()).unwrap();
}
fn checked(id: &str) -> bool {
    get(id).unchecked_into::<HtmlInputElement>().checked()
}
fn option(id: &str, value: &str, name: &str) {
    let o = el("option", name);
    attr(&o, "value", value);
    append(&get(id), &[&o])
}
fn enc(s: &str) -> String {
    js_sys::encode_uri_component(s).into()
}
fn query(k: &str) -> Option<String> {
    web_sys::UrlSearchParams::new_with_str(&win().location().search().unwrap())
        .unwrap()
        .get(k)
}
fn hash() -> String {
    win().location().hash().unwrap_or_default()
}
fn on(target: &EventTarget, name: &str, f: impl FnMut(Event) + 'static) {
    let cb = Closure::<dyn FnMut(Event)>::new(f);
    target
        .add_event_listener_with_callback(name, cb.into_js_value().unchecked_ref())
        .unwrap()
}
fn listen(id: &str, name: &str, f: impl FnMut(Event) + 'static) {
    on(&get(id), name, f)
}
fn report(f: impl Future<Output = Result<()>> + 'static) {
    spawn_local(async move {
        if let Err(e) = f.await {
            set("status", &e.message)
        }
    })
}
fn action<F: Future<Output = Result<()>> + 'static>(
    id: &'static str,
    event: &str,
    run: impl Fn() -> F + 'static,
) {
    listen(id, event, move |e| {
        e.prevent_default();
        let target = get(id);
        let b = target.query_selector("button").unwrap().unwrap_or(target);
        flag(&b, "disabled", true);
        set("status", "");
        let f = run();
        spawn_local(async move {
            if let Err(e) = f.await {
                set("status", &e.message)
            }
            flag(&b, "disabled", false)
        })
    })
}
fn s(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn label(v: &V) -> String {
    match v {
        V::String(t) => t.clone(),
        V::Null => "—".into(),
        _ => v.to_string(),
    }
}
fn rows(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn n(v: &V) -> i64 {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .unwrap_or_default()
}
fn gbp(amount: i64) -> String {
    let abs = amount.unsigned_abs();
    format!(
        "£{}{}.{:06}",
        if amount < 0 { "-" } else { "" },
        abs / 1000000,
        abs % 1000000
    )
}
fn row(id: &str, values: &[String]) -> Element {
    let r = el("tr", "");
    for v in values {
        append(&r, &[&el("td", v)])
    }
    append(&get(id), &[&r]);
    r
}
#[wasm_bindgen(start)]
pub fn start() {
    if doc().get_element_by_id("steps").is_some() {
        demo::start()
    } else if doc().get_element_by_id("workspace").is_some() {
        workspace::start()
    } else if doc().get_element_by_id("fund").is_some() {
        preview::start()
    }
}
#[test]
fn exact_credits() {
    assert_eq!(gbp(19999932), "£19.999932");
    assert_eq!(gbp(-68), "£-0.000068");
}
