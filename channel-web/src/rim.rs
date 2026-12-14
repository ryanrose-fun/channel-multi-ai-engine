use super::home::{motion, observe};
use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use web_sys::{
    HtmlCanvasElement, HtmlImageElement, MediaQueryList, PointerEvent,
    WebGl2RenderingContext as Gl, WebGlProgram, WebGlUniformLocation,
};

fn program(gl: &Gl) -> Result<WebGlProgram, JsValue> {
    let p = gl.create_program().ok_or("Could not create rim program")?;
    for (kind, src) in [
        (Gl::VERTEX_SHADER, include_str!("rim.vert")),
        (Gl::FRAGMENT_SHADER, include_str!("rim.frag")),
    ] {
        let shader = gl.create_shader(kind).ok_or("Could not create shader")?;
        gl.shader_source(&shader, src);
        gl.compile_shader(&shader);
        if gl
            .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
            .as_bool()
            != Some(true)
        {
            return Err(gl.get_shader_info_log(&shader).unwrap_or_default().into());
        }
        gl.attach_shader(&p, &shader);
        gl.delete_shader(Some(&shader));
    }
    gl.link_program(&p);
    if gl.get_program_parameter(&p, Gl::LINK_STATUS).as_bool() != Some(true) {
        return Err(gl.get_program_info_log(&p).unwrap_or_default().into());
    }
    gl.use_program(Some(&p));
    Ok(p)
}
async fn image(name: &str) -> Result<HtmlImageElement, JsValue> {
    let img = HtmlImageElement::new()?;
    img.set_src(name);
    JsFuture::from(img.decode()).await?;
    Ok(img)
}
fn size(w: f64, h: f64, scale: f64) -> (u32, u32) {
    let ratio = scale.min(2.).min((3200000. / (w * h).max(1.)).sqrt());
    ((w * ratio).round() as u32, (h * ratio).round() as u32)
}
struct Rim {
    gl: Gl,
    host: Element,
    hero: Element,
    canvas: HtmlCanvasElement,
    dot: HtmlElement,
    clock: Option<WebGlUniformLocation>,
    ratio: Option<WebGlUniformLocation>,
    pointer: Option<WebGlUniformLocation>,
    hover: Cell<Option<(f64, f64)>>,
    visible: Cell<bool>,
    frame: Cell<i32>,
    last: Cell<f64>,
    time: Cell<f64>,
    motion: MediaQueryList,
    small: MediaQueryList,
    draw: RefCell<Option<Closure<dyn FnMut(f64)>>>,
}
impl Rim {
    fn leave(&self) {
        self.hover.set(None);
        let _ = self.hero.class_list().remove_1("rim-pointer-active");
    }
    fn moved(&self, e: PointerEvent) {
        if e.pointer_type() != "mouse"
            || self.canvas.hidden()
            || self.motion.matches()
            || e.target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|t| t.closest("a,button,input,select,textarea").ok().flatten())
                .is_some()
        {
            self.leave();
            return;
        }
        let rect = self.hero.get_bounding_client_rect();
        let x = e.client_x() as f64;
        let y = e.client_y() as f64;
        self.hover.set(Some((x, y)));
        let _ = self.dot.style().set_property(
            "transform",
            &format!("translate({}px,{}px)", x - rect.left(), y - rect.top()),
        );
        let _ = self.hero.class_list().add_1("rim-pointer-active");
    }
    fn refresh(&self) {
        let _ = win().cancel_animation_frame(self.frame.get());
        self.last.set(0.);
        let run = self.visible.get()
            && !self.motion.matches()
            && !doc().hidden()
            && !self.gl.is_context_lost();
        let _ = self.host.class_list().toggle_with_force("grain-ready", run);
        self.canvas.set_hidden(!run);
        if run { self.schedule() } else { self.leave() }
    }
    fn schedule(&self) {
        let cb = self.draw.borrow();
        self.frame.set(
            win()
                .request_animation_frame(cb.as_ref().unwrap().as_ref().unchecked_ref())
                .unwrap(),
        )
    }
    fn tick(&self, now: f64) {
        let previous = self.last.replace(now);
        if previous > 0. {
            self.time
                .set(self.time.get() + (now - previous).min(100.) / 1000.)
        }
        let w = self.host.client_width() as f64;
        let h = self.host.client_height() as f64;
        if w <= 0. || h <= 0. {
            self.schedule();
            return;
        }
        let (width, height) = size(w, h, win().device_pixel_ratio());
        let gl = &self.gl;
        if (self.canvas.width(), self.canvas.height()) != (width, height) {
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            gl.viewport(0, 0, width as i32, height as i32)
        }
        let narrow = self.small.matches();
        gl.uniform1f(
            self.ratio.as_ref(),
            if narrow {
                (w / h * 941. / 1672.) as f32
            } else {
                1.
            },
        );
        if let Some((x, y)) = self.hover.get() {
            let b = self.host.get_bounding_client_rect();
            let sx = if narrow { h / 941. } else { w / 1672. };
            gl.uniform3f(
                self.pointer.as_ref(),
                ((x - b.left() - w / 2.) / sx) as f32,
                ((y - b.top()) * 941. / h - 1090.) as f32,
                1.,
            );
        } else {
            gl.uniform3f(self.pointer.as_ref(), 0., 0., 0.)
        }
        gl.uniform1f(self.clock.as_ref(), self.time.get() as f32);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        self.schedule()
    }
}
async fn init(host: Element) -> Result<(), JsValue> {
    let canvas = el("canvas", "").unchecked_into::<HtmlCanvasElement>();
    canvas.set_class_name("rim-grain");
    attr(&canvas, "aria-hidden", "true");
    let opts = js_sys::JSON::parse(r#"{"alpha":false,"antialias":false,"depth":false}"#)?;
    let Some(context) = canvas.get_context_with_context_options("webgl2", &opts)? else {
        return Ok(());
    };
    let gl = context.dyn_into::<Gl>()?;
    let p = program(&gl)?;
    let uniform = |k: &str| gl.get_uniform_location(&p, k);
    let (base, sweep) = futures_util::try_join!(
        image("filament-native-4k.png"),
        image("filament-softlight-4k.png")
    )?;
    for (unit, key, img) in [(0, "base", base), (1, "sweep", sweep)] {
        gl.active_texture(Gl::TEXTURE0 + unit);
        let texture = gl.create_texture().ok_or("Missing texture")?;
        gl.bind_texture(Gl::TEXTURE_2D, Some(&texture));
        gl.tex_image_2d_with_u32_and_u32_and_html_image_element(
            Gl::TEXTURE_2D,
            0,
            Gl::RGB as i32,
            Gl::RGB,
            Gl::UNSIGNED_BYTE,
            &img,
        )?;
        for k in [Gl::TEXTURE_MIN_FILTER, Gl::TEXTURE_MAG_FILTER] {
            gl.tex_parameteri(Gl::TEXTURE_2D, k, Gl::LINEAR as i32)
        }
        gl.uniform1i(uniform(key).as_ref(), unit as i32);
    }
    gl.uniform1f(uniform("backlight").as_ref(), 1.);
    let hero = host.closest(".rim")?.ok_or("Missing rim")?;
    let dot = el("span", "").unchecked_into::<HtmlElement>();
    dot.set_class_name("rim-pointer");
    attr(&dot, "aria-hidden", "true");
    host.prepend_with_node_1(&canvas)?;
    append(&hero, &[&dot]);
    let state = Rc::new(Rim {
        clock: uniform("time"),
        ratio: uniform("widthRatio"),
        pointer: uniform("pointer"),
        gl,
        host,
        hero,
        canvas,
        dot,
        hover: Cell::new(None),
        visible: Cell::new(false),
        frame: Cell::new(0),
        last: Cell::new(0.),
        time: Cell::new(0.),
        motion: motion(),
        small: win().match_media("(max-width:650px)")?.unwrap(),
        draw: RefCell::new(None),
    });
    let weak = Rc::downgrade(&state);
    *state.draw.borrow_mut() = Some(Closure::new(move |now: f64| {
        if let Some(s) = weak.upgrade() {
            s.tick(now)
        }
    }));
    let s = state.clone();
    on(&state.hero, "pointermove", move |e| {
        s.moved(e.unchecked_into())
    });
    let leave = |target: &EventTarget, name: &str| {
        let s = state.clone();
        on(target, name, move |_| s.leave())
    };
    leave(&state.hero, "pointerleave");
    leave(&win(), "blur");
    let refresh = |target: &EventTarget, name: &str| {
        let s = state.clone();
        on(target, name, move |_| s.refresh())
    };
    refresh(&state.canvas, "webglcontextlost");
    refresh(&doc(), "visibilitychange");
    refresh(&state.motion, "change");
    let s = state.clone();
    observe(&state.host, move |visible| {
        s.visible.set(visible);
        s.refresh()
    });
    Ok(())
}
pub fn start() {
    if let Some(host) = doc().query_selector(".rim .fibres").unwrap() {
        spawn_local(async move {
            if let Err(e) = init(host).await {
                web_sys::console::warn_1(&e)
            }
        })
    }
}
#[test]
fn resolution_limit() {
    assert_eq!(size(800., 400., 4.), (1600, 800));
    assert_eq!(size(4000., 2000., 2.), (2530, 1265));
}
