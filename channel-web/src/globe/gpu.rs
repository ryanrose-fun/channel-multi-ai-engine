use super::geometry::*;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    HtmlCanvasElement, WebGlBuffer as Buffer, WebGlProgram as Program, WebGlRenderingContext as Gl,
};

fn program(gl: &Gl, rotate: bool, vs: &str, fs: &str) -> Result<Program, JsValue> {
    let p = gl.create_program().ok_or("No WebGL program")?;
    let rot = if rotate {
        include_str!("rotate.glsl")
    } else {
        ""
    };
    let vertex = format!("{}\n{rot}\n{vs}", include_str!("screen.glsl"));
    for (kind, src) in [
        (Gl::VERTEX_SHADER, vertex.as_str()),
        (Gl::FRAGMENT_SHADER, fs),
    ] {
        let shader = gl.create_shader(kind).ok_or("No WebGL shader")?;
        gl.shader_source(&shader, &format!("precision highp float;\n{src}"));
        gl.compile_shader(&shader);
        if gl
            .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
            .as_bool()
            != Some(true)
        {
            return Err(gl.get_shader_info_log(&shader).unwrap_or_default().into());
        }
        gl.attach_shader(&p, &shader);
        gl.delete_shader(Some(&shader))
    }
    gl.link_program(&p);
    if gl.get_program_parameter(&p, Gl::LINK_STATUS).as_bool() != Some(true) {
        return Err(gl.get_program_info_log(&p).unwrap_or_default().into());
    }
    Ok(p)
}
fn mesh(gl: &Gl, data: &[f32]) -> Result<Buffer, JsValue> {
    let b = gl.create_buffer().ok_or("No WebGL buffer")?;
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&b));
    gl.buffer_data_with_array_buffer_view(
        Gl::ARRAY_BUFFER,
        &js_sys::Float32Array::from(data),
        Gl::STATIC_DRAW,
    );
    Ok(b)
}
fn ribbon(l: &Layout, section: usize) -> (Vec<f32>, Vec<u16>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (index, lane) in l.lanes.iter().enumerate() {
        let color = [
            [0.008, 0.937, 0.945],
            [0.259, 0.961, 0.094],
            [1., 0.792, 0.035],
            [1., 0.141, 0.275],
        ][index];
        let upper = &lane.upper[section];
        let lower = &lane.lower[section];
        for (i, (&a, &b)) in upper.iter().zip(lower).enumerate() {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let width = dx.hypot(dy).max(0.01);
            let nx = dx / width;
            let ny = dy / width;
            let glow = l.r * 0.063;
            let strength = if section == 1 {
                (1. - i as f64 / (upper.len() - 1) as f64).max(0.16)
            } else {
                1.
            };
            let start = (vertices.len() / 8) as u16;
            let mut add = |p: Pair, offset: f64, c: [f64; 3], alpha: f64| {
                vertices.extend(
                    [
                        p[0] + nx * offset,
                        p[1] + ny * offset,
                        l.phases[section][i],
                        0.,
                        c[0],
                        c[1],
                        c[2],
                        alpha * strength,
                    ]
                    .map(|v| v as f32),
                )
            };
            for (offset, alpha) in [
                (1., 0.),
                (0.68, 0.035),
                (0.39, 0.12),
                (0.16, 0.26),
                (0., 0.48),
            ] {
                add(a, -glow * offset, color, alpha)
            }
            add(a, 0., color.map(|v| v + (1. - v) * 0.48), 1.);
            add(a, 0.95, color, 1.);
            add(b, 0., color, 1.);
            for (offset, alpha) in [
                (0., 0.46),
                (0.16, 0.26),
                (0.39, 0.12),
                (0.68, 0.035),
                (1., 0.),
            ] {
                add(b, glow * offset, color, alpha)
            }
            if i > 0 {
                for j in 0..12 {
                    let b = start + j;
                    let a = b - 13;
                    indices.extend([a, b, a + 1, a + 1, b, b + 1])
                }
            }
        }
    }
    (vertices, indices)
}
struct Band {
    buffer: Buffer,
    indices: Buffer,
    count: i32,
}
pub struct Gpu {
    gl: Gl,
    sphere: Program,
    dots: Program,
    band: Program,
    path: Program,
    markers: Program,
    quad: Buffer,
    land: Buffer,
    samples: Buffer,
    bands: Vec<Band>,
    count: i32,
}
impl Gpu {
    pub fn new(
        canvas: &HtmlCanvasElement,
        points: &[[f32; 3]],
        routes: &[Route],
    ) -> Result<Self, JsValue> {
        let options = js_sys::JSON::parse(
            r#"{"alpha":true,"antialias":true,"depth":false,"premultipliedAlpha":true}"#,
        )?;
        let gl = canvas
            .get_context_with_context_options("webgl", &options)?
            .ok_or("WebGL unavailable")?
            .dyn_into::<Gl>()?;
        let mut data = vec![];
        for (i, route) in routes.iter().enumerate() {
            for (j, p) in route.iter().enumerate() {
                data.extend(p.map(|v| v as f32));
                data.extend([j as f32 / 80., (i as f64 * 0.382) as f32, 0.]);
                data.extend(route[(j + 1).min(80)].map(|v| v as f32))
            }
        }
        gl.enable(Gl::BLEND);
        gl.blend_func_separate(
            Gl::SRC_ALPHA,
            Gl::ONE_MINUS_SRC_ALPHA,
            Gl::ONE,
            Gl::ONE_MINUS_SRC_ALPHA,
        );
        Ok(Self {
            sphere: program(
                &gl,
                false,
                include_str!("sphere.vert"),
                include_str!("sphere.frag"),
            )?,
            dots: program(
                &gl,
                true,
                include_str!("dots.vert"),
                include_str!("dots.frag"),
            )?,
            band: program(
                &gl,
                false,
                include_str!("band.vert"),
                include_str!("band.frag"),
            )?,
            path: program(
                &gl,
                true,
                include_str!("path.vert"),
                include_str!("path.frag"),
            )?,
            markers: program(
                &gl,
                true,
                include_str!("markers.vert"),
                include_str!("markers.frag"),
            )?,
            quad: mesh(&gl, &[-1., -1., 1., -1., -1., 1., 1., 1.])?,
            land: mesh(&gl, points.as_flattened())?,
            samples: mesh(&gl, &data)?,
            count: points.len() as i32,
            bands: vec![],
            gl,
        })
    }
    pub fn resize(&mut self, l: &Layout) -> Result<(), JsValue> {
        let gl = &self.gl;
        for band in self.bands.drain(..) {
            gl.delete_buffer(Some(&band.buffer));
            gl.delete_buffer(Some(&band.indices))
        }
        for section in 0..2 {
            let (vertices, idx) = ribbon(l, section);
            let indices = gl.create_buffer().ok_or("No index buffer")?;
            gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&indices));
            gl.buffer_data_with_array_buffer_view(
                Gl::ELEMENT_ARRAY_BUFFER,
                &js_sys::Uint16Array::from(idx.as_slice()),
                Gl::STATIC_DRAW,
            );
            self.bands.push(Band {
                buffer: mesh(gl, &vertices)?,
                indices,
                count: idx.len() as i32,
            })
        }
        Ok(())
    }
    pub fn draw(&self, l: &Layout, f: &Frame) {
        let gl = &self.gl;
        gl.viewport(0, 0, gl.drawing_buffer_width(), gl.drawing_buffer_height());
        gl.clear(Gl::COLOR_BUFFER_BIT);
        let bind = |p: &Program, b: &Buffer, attrs: &[(&str, i32, i32, i32)]| {
            for i in 0..3 {
                gl.disable_vertex_attrib_array(i)
            }
            gl.use_program(Some(p));
            gl.bind_buffer(Gl::ARRAY_BUFFER, Some(b));
            let u = |k: &str| gl.get_uniform_location(p, k);
            gl.uniform2f(u("viewport").as_ref(), l.w as f32, l.h as f32);
            gl.uniform2f(u("center").as_ref(), l.cx as f32, l.cy as f32);
            gl.uniform1f(u("radius").as_ref(), l.r as f32);
            gl.uniform1f(u("dpr").as_ref(), f.dpr as f32);
            gl.uniform4fv_with_f32_array(u("rotation").as_ref(), &f.rotation().map(|n| n as f32));
            for &(name, size, stride, offset) in attrs {
                let index = gl.get_attrib_location(p, name);
                if index < 0 {
                    continue;
                }
                gl.enable_vertex_attrib_array(index as u32);
                gl.vertex_attrib_pointer_with_i32(
                    index as u32,
                    size,
                    Gl::FLOAT,
                    false,
                    stride,
                    offset,
                )
            }
        };
        let paint = |b: &Band| {
            let p = &self.band;
            bind(p, &b.buffer, &[("edge", 4, 32, 0), ("tint", 4, 32, 16)]);
            gl.uniform1f(gl.get_uniform_location(p, "phase").as_ref(), f.wave as f32);
            gl.uniform1f(
                gl.get_uniform_location(p, "amplitude").as_ref(),
                l.amplitude as f32,
            );
            gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&b.indices));
            gl.draw_elements_with_i32(Gl::TRIANGLES, b.count, Gl::UNSIGNED_SHORT, 0)
        };
        paint(&self.bands[1]);
        bind(&self.sphere, &self.quad, &[("pos", 2, 0, 0)]);
        gl.draw_arrays(Gl::TRIANGLE_STRIP, 0, 4);
        bind(&self.dots, &self.land, &[("pos", 3, 0, 0)]);
        gl.draw_arrays(Gl::POINTS, 0, self.count);
        if f.connections {
            for (p, marker) in [(&self.path, false), (&self.markers, true)] {
                bind(
                    p,
                    &self.samples,
                    &[
                        ("node", 4, 36, 0),
                        ("timing", 2, 36, 16),
                        ("nextNode", 3, 36, 24),
                    ],
                );
                gl.uniform1f(
                    gl.get_uniform_location(p, "clock").as_ref(),
                    (f.time / 4800.).fract() as f32,
                );
                let color = gl.get_uniform_location(p, "flightColor");
                for (i, &id) in f.colors.iter().enumerate() {
                    gl.uniform3fv_with_f32_array(color.as_ref(), &RGB[id]);
                    let t = (f.time / 4800. + i as f64 * 0.382).fract();
                    let start = i as i32 * 81;
                    if !marker {
                        gl.draw_arrays(Gl::LINE_STRIP, start, 81)
                    } else if t < 0.86 {
                        gl.draw_arrays(Gl::POINTS, start + ((t / 0.66 * 80.) as i32).min(80), 1)
                    }
                }
            }
        }
        paint(&self.bands[0]);
    }
}
#[test]
fn ribbon_mesh_indices() {
    let l = Layout::new(1280., 720., 240., false);
    for (k, n) in [(0, 161), (1, 65)] {
        let (v, i) = ribbon(&l, k);
        assert_eq!(v.len(), 4 * n * 13 * 8);
        assert_eq!(i.len(), 4 * (n - 1) * 12 * 6);
        assert!(i.iter().all(|&idx| (idx as usize) < v.len() / 8));
    }
}
