mod canvas;
mod geometry;
mod gpu;
use super::*;
use canvas::Flat;
use geometry::*;
use gpu::Gpu;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use web_sys::{HtmlCanvasElement, MediaQueryList, PointerEvent, ResizeObserver};

enum Renderer {
    Gpu(Gpu),
    Flat(Flat),
}
fn fallback(element: &HtmlCanvasElement) -> Result<(HtmlCanvasElement, Renderer), JsValue> {
    let canvas = element.clone_node()?.dyn_into::<HtmlCanvasElement>()?;
    element.replace_with_with_node_1(&canvas)?;
    let renderer = Renderer::Flat(Flat::new(&canvas)?);
    Ok((canvas, renderer))
}
struct Globe {
    canvas: HtmlCanvasElement,
    hero: Element,
    renderer: Renderer,
    frame: Frame,
    layout: Option<Layout>,
    motion: MediaQueryList,
    visible: bool,
    touches: HashMap<i32, Pair>,
    previous: f64,
    deadline: f64,
    pending: bool,
    points: Vec<[f32; 3]>,
    routes: Vec<Route>,
    cycles: [i32; 12],
    callback: Option<Closure<dyn FnMut(f64)>>,
}
impl Globe {
    fn schedule(&mut self) {
        if !self.pending {
            let cb = self.callback.as_ref().unwrap();
            self.pending = win()
                .request_animation_frame(cb.as_ref().unchecked_ref())
                .is_ok();
        }
    }
    fn refresh(&mut self) {
        self.previous = 0.;
        if self.visible && !doc().hidden() {
            self.schedule()
        }
    }
    fn draw(&mut self, now: f64) -> Result<(), JsValue> {
        self.pending = false;
        let f = &mut self.frame;
        f.connections = !self.motion.matches();
        if self.visible && !doc().hidden() && f.connections {
            let period = 1000. / 60.;
            if self.previous > 0. && now + 0.6 < self.deadline {
                self.schedule();
                return Ok(());
            }
            if self.previous == 0. || now - self.deadline >= period {
                self.deadline = now
            }
            self.deadline += period;
            if self.previous > 0. {
                f.advance(now - self.previous, !self.touches.is_empty())
            }
            self.previous = now;
            self.schedule()
        }
        let w = self.canvas.client_width() as f64;
        let h = self.canvas.client_height() as f64;
        if w == 0. || h == 0. {
            return Ok(());
        }
        let dpr = win().device_pixel_ratio().min(2.);
        let width = (w * dpr).round() as u32;
        let height = (h * dpr).round() as u32;
        if self.canvas.width() != width || self.canvas.height() != height {
            self.canvas.set_width(width);
            self.canvas.set_height(height)
        }
        let f = &mut self.frame;
        if self
            .layout
            .as_ref()
            .is_none_or(|l| l.w != w || l.h != h || dpr != f.dpr)
        {
            let bottom = self
                .hero
                .query_selector(".hero-actions")?
                .map(|a| {
                    a.get_bounding_client_rect().bottom()
                        - self.canvas.get_bounding_client_rect().top()
                })
                .unwrap_or_default();
            let l = Layout::new(w, h, bottom, !f.connections);
            match &mut self.renderer {
                Renderer::Gpu(g) => g.resize(&l)?,
                Renderer::Flat(c) => c.resize(&l, dpr)?,
            }
            self.layout = Some(l);
            f.dpr = dpr;
        }
        for (i, cycle) in self.cycles.iter_mut().enumerate() {
            let next = (f.time / 4800. + i as f64 * 0.382).floor() as i32;
            if next != *cycle {
                *cycle = next;
                f.colors[i] = (js_sys::Math::random() * 4.) as usize
            }
        }
        let layout = self.layout.as_ref().unwrap();
        match &mut self.renderer {
            Renderer::Gpu(g) => g.draw(layout, f),
            Renderer::Flat(c) => c.draw(layout, f, &self.points, &self.routes)?,
        }
        self.hero.class_list().add_1("earth-ready")
    }
    fn key(&mut self, key: &str) -> bool {
        match key {
            "ArrowLeft" => self.frame.turn(-0.12, 0.),
            "ArrowRight" => self.frame.turn(0.12, 0.),
            "ArrowUp" => self.frame.turn(0., 0.12),
            "ArrowDown" => self.frame.turn(0., -0.12),
            "Home" => {
                let initial = Frame::default();
                self.frame.yaw = initial.yaw;
                self.frame.pitch = initial.pitch
            }
            _ => return false,
        }
        self.schedule();
        true
    }
    fn pointer(&mut self, event: PointerEvent) {
        let id = event.pointer_id();
        let xy = [event.client_x() as f64, event.client_y() as f64];
        match event.type_().as_str() {
            "pointerdown" => {
                let _ = get("#orbit").set_pointer_capture(id);
                self.touches.insert(id, xy);
                self.refresh()
            }
            "pointermove" => {
                let single = self.touches.len() == 1;
                if let Some(old) = self.touches.get_mut(&id) {
                    if single {
                        self.frame
                            .turn((xy[0] - old[0]) * 0.008, (xy[1] - old[1]) * 0.008);
                        self.schedule()
                    }
                    self.touches.insert(id, xy);
                }
            }
            _ => {
                if self.touches.remove(&id).is_some() {
                    self.refresh()
                }
            }
        }
    }
}
pub fn start() {
    if let Err(e) = init() {
        web_sys::console::warn_1(&e)
    }
}
fn init() -> Result<(), JsValue> {
    let canvas = get("#earth").dyn_into::<HtmlCanvasElement>()?;
    let hero = canvas.parent_element().ok_or("Missing globe container")?;
    let orbit = doc()
        .get_element_by_id("orbit")
        .ok_or("Missing globe controls")?;
    let points = land();
    let routes = routes();
    let (canvas, renderer) = match Gpu::new(&canvas, &points, &routes) {
        Ok(g) => (canvas, Renderer::Gpu(g)),
        Err(_) => fallback(&canvas)?,
    };
    let motion = home::motion();
    let state = Rc::new(RefCell::new(Globe {
        canvas: canvas.clone(),
        hero: hero.clone(),
        renderer,
        frame: Frame::default(),
        layout: None,
        motion: motion.clone(),
        visible: false,
        touches: HashMap::new(),
        previous: 0.,
        deadline: 0.,
        pending: false,
        points,
        routes,
        cycles: [-1; 12],
        callback: None,
    }));
    let weak = Rc::downgrade(&state);
    state.borrow_mut().callback = Some(Closure::new(move |time: f64| {
        if let Some(s) = weak.upgrade()
            && let Err(e) = s.borrow_mut().draw(time)
        {
            web_sys::console::warn_1(&e)
        }
    }));
    let st = state.clone();
    on(&canvas, "webglcontextlost", move |_| {
        let mut g = st.borrow_mut();
        if matches!(g.renderer, Renderer::Gpu(_))
            && let Ok((next, flat)) = fallback(&g.canvas)
        {
            g.canvas = next;
            g.renderer = flat;
            g.layout = None;
            g.schedule()
        }
    });
    let st = state.clone();
    home::observe(&hero, move |visible| {
        let mut g = st.borrow_mut();
        g.visible = visible;
        g.refresh()
    });
    let st = state.clone();
    on(&motion, "change", move |_| {
        let mut g = st.borrow_mut();
        g.layout = None;
        g.refresh()
    });
    let st = state.clone();
    on(&doc(), "visibilitychange", move |_| {
        st.borrow_mut().refresh()
    });
    for name in [
        "pointerdown",
        "pointermove",
        "lostpointercapture",
        "pointercancel",
        "pointerup",
    ] {
        let st = state.clone();
        on(&orbit, name, move |e| {
            st.borrow_mut().pointer(e.unchecked_into())
        })
    }
    let st = state.clone();
    on(&orbit, "keydown", move |e| {
        if st
            .borrow_mut()
            .key(&e.unchecked_ref::<KeyboardEvent>().key())
        {
            e.prevent_default()
        }
    });
    let st = state.clone();
    let resized = Closure::<dyn FnMut()>::new(move || {
        let mut g = st.borrow_mut();
        g.layout = None;
        g.schedule()
    });
    let observer = ResizeObserver::new(resized.as_ref().unchecked_ref())?;
    observer.observe(&hero);
    if let Some(intro) = hero.query_selector(".intro")? {
        observer.observe(&intro)
    }
    resized.forget();
    state.borrow_mut().schedule();
    Ok(())
}
