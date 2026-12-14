use super::geometry::*;
use crate::el;
use std::f64::consts::TAU;
use wasm_bindgen::{Clamped, JsCast, JsValue};
use web_sys::{
    CanvasRenderingContext2d as Context, HtmlCanvasElement as Canvas, ImageData, Path2d,
};
type Result<T> = std::result::Result<T, JsValue>;

fn ctx(canvas: &Canvas) -> Result<Context> {
    Ok(canvas
        .get_context("2d")?
        .ok_or("2d canvas unavailable")?
        .dyn_into()?)
}
fn surface(w: u32, h: u32) -> Canvas {
    let canvas = el("canvas", "").unchecked_into::<Canvas>();
    canvas.set_width(w);
    canvas.set_height(h);
    canvas
}
fn image(c: &Context, canvas: &Canvas, x: f64, y: f64, scale: f64) -> Result<()> {
    c.draw_image_with_html_canvas_element_and_dw_and_dh(
        canvas,
        x,
        y,
        canvas.width() as f64 / scale,
        canvas.height() as f64 / scale,
    )
}
fn pulse(color: &str) -> Result<Canvas> {
    let canvas = surface(48, 48);
    let c = ctx(&canvas)?;
    let glow = c.create_radial_gradient(24., 24., 0., 24., 24., 24.)?;
    glow.add_color_stop(0., "#fff")?;
    glow.add_color_stop(0.14, color)?;
    glow.add_color_stop(0.42, &format!("{color}ef"))?;
    glow.add_color_stop(1., &format!("{color}00"))?;
    c.set_fill_style_canvas_gradient(&glow);
    c.fill_rect(0., 0., 48., 48.);
    Ok(canvas)
}
fn stamps(size: i32, radius: f64) -> Vec<Vec<(i32, u8)>> {
    let reach = (radius + 1.).ceil() as i32;
    (0..64)
        .map(|i| {
            let mut stamps = vec![];
            for y in -reach..=reach {
                for x in -reach..=reach {
                    let dx = x as f64 + 0.5 - ((i % 8) as f64 + 0.5) / 8.;
                    let dy = y as f64 + 0.5 - ((i / 8) as f64 + 0.5) / 8.;
                    let coverage = (radius + 0.5 - dx.hypot(dy)).min(1.);
                    if coverage > 0. {
                        stamps.push((y * size + x, (coverage * 255.).round() as u8))
                    }
                }
            }
            stamps
        })
        .collect()
}
struct Layers {
    halo: Canvas,
    sphere: Canvas,
    land: Canvas,
    pixels: Vec<u8>,
    stamps: Vec<Vec<(i32, u8)>>,
}
impl Layers {
    fn new(l: &Layout, dpr: f64) -> Result<Self> {
        let r = l.r;
        let center = r + 24.;
        let dim = (center * 2. * dpr).ceil() as u32;
        let sphere = surface(dim, dim);
        let c = ctx(&sphere)?;
        c.scale(dpr, dpr)?;
        let shade = c.create_radial_gradient(
            center - r * 0.18,
            center - r * 0.35,
            r * 0.02,
            center,
            center,
            r,
        )?;
        for (t, col) in [(0., "#1d1d1d"), (0.88, "#060606"), (1., "#3b3b3b")] {
            shade.add_color_stop(t, col)?
        }
        c.begin_path();
        c.arc(center, center, r, 0., TAU)?;
        c.set_fill_style_canvas_gradient(&shade);
        c.set_shadow_color("#cccccc");
        c.set_shadow_blur(18.);
        c.fill();
        c.set_shadow_blur(0.);
        c.set_line_width(1.6);
        c.set_stroke_style_str("#ffffff");
        c.stroke();
        let radius = (r * 0.0029).max(0.5) * dpr;
        let size = 2 * ((r * dpr).ceil() + radius.ceil() + 2.) as u32;
        Ok(Self {
            halo: surface((l.w * 0.25).ceil() as u32, (l.h * 0.25).ceil() as u32),
            sphere,
            land: surface(size, size),
            pixels: vec![0; size as usize * size as usize * 4],
            stamps: stamps(size as i32, radius),
        })
    }
    fn dots(&mut self, l: &Layout, f: &Frame, points: &[[f32; 3]]) -> Result<()> {
        let size = self.land.width();
        let half = size as f64 / 2.;
        let scale = l.r * f.dpr;
        let [sy, co, sp, cp] = f.rotation();
        self.pixels.fill(0);
        for p in points {
            let [x, y, z] = p.map(f64::from);
            let depth = z * co - x * sy;
            if depth * cp + y * sp <= 0. {
                continue;
            }
            let px = half + scale * (x * co + z * sy);
            let py = half - scale * (y * cp - depth * sp);
            let i = (py.fract() * 8.) as usize * 8 + (px.fract() * 8.) as usize;
            let base = py as i32 * size as i32 + px as i32;
            for &(offset, alpha) in &self.stamps[i] {
                let k = (base + offset) as usize * 4;
                self.pixels[k..k + 3].fill(255);
                self.pixels[k + 3] = self.pixels[k + 3].max(alpha);
            }
        }
        let data = ImageData::new_with_u8_clamped_array_and_sh(
            Clamped(self.pixels.as_slice()),
            size,
            size,
        )?;
        ctx(&self.land)?.put_image_data(&data, 0., 0.)
    }
    fn ribbons(&self, c: &Context, l: &Layout, f: &Frame, rear: bool) -> Result<()> {
        let halo = &self.halo;
        let glow = ctx(halo)?;
        glow.set_transform(0.25, 0., 0., 0.25, 0., 0.)?;
        glow.clear_rect(0., 0., halo.width() as f64 * 4., halo.height() as f64 * 4.);
        let mut bands = vec![];
        let k = rear as usize;
        let offsets = l.phases[k]
            .iter()
            .map(|phase| l.amplitude * (f.wave - phase).sin())
            .collect::<Vec<_>>();
        for (i, lane) in l.lanes.iter().enumerate() {
            let top = &lane.upper[k];
            let bottom = &lane.lower[k];
            let upper = Path2d::new()?;
            upper.move_to(
                top[0][0],
                top[0][1] + offsets[0] + if rear { 2. } else { 0. },
            );
            for (j, &[x, y]) in top.iter().enumerate().skip(usize::from(!rear)) {
                upper.line_to(x, y + offsets[j])
            }
            let band = Path2d::new_with_other(&upper)?;
            for (j, &[x, y]) in bottom.iter().enumerate().rev() {
                band.line_to(x, y + offsets[j])
            }
            if rear {
                band.line_to(bottom[0][0], bottom[0][1] + offsets[0] + 2.)
            }
            band.close_path();
            let color = COLORS[i];
            let light = c.create_linear_gradient(l.cx + l.r * 0.80, 0., lane.tip, 0.);
            for (t, alpha) in [(0., "28"), (0.7, "70"), (1., "ff")] {
                light.add_color_stop(t, &format!("{color}{}", if rear { alpha } else { "ff" }))?
            }
            glow.set_fill_style_canvas_gradient(&light);
            glow.set_shadow_color(color);
            glow.set_shadow_blur((l.r * 0.075 * 0.25).max(2.));
            glow.save();
            let shift = halo.width() as f64 + 64.;
            glow.translate(-shift * 4., 0.)?;
            glow.set_shadow_offset_x(shift);
            glow.fill_with_path_2d(&band);
            glow.restore();
            bands.push((band, upper, light, color))
        }
        image(c, halo, 0., 0., 0.25)?;
        for (band, upper, light, color) in bands {
            c.set_fill_style_canvas_gradient(&light);
            c.fill_with_path_2d(&band);
            c.set_stroke_style_str(&if rear {
                format!("{color}80")
            } else {
                "#ffffffaa".into()
            });
            c.set_line_width((l.r * 0.0028).max(0.65));
            c.stroke_with_path(&upper)
        }
        Ok(())
    }
}
pub struct Flat {
    c: Context,
    layers: Option<Layers>,
    palette: Vec<Canvas>,
}
impl Flat {
    pub fn new(canvas: &Canvas) -> Result<Self> {
        Ok(Self {
            c: ctx(canvas)?,
            layers: None,
            palette: COLORS.into_iter().map(pulse).collect::<Result<_>>()?,
        })
    }
    pub fn resize(&mut self, l: &Layout, dpr: f64) -> Result<()> {
        self.layers = Some(Layers::new(l, dpr)?);
        Ok(())
    }
    pub fn draw(
        &mut self,
        l: &Layout,
        f: &Frame,
        points: &[[f32; 3]],
        routes: &[Route],
    ) -> Result<()> {
        let c = &self.c;
        let dpr = f.dpr;
        c.set_transform(dpr, 0., 0., dpr, 0., 0.)?;
        c.clear_rect(0., 0., l.w, l.h);
        let layers = self.layers.as_mut().unwrap();
        layers.ribbons(c, l, f, true)?;
        let center = l.r + 24.;
        image(c, &layers.sphere, l.cx - center, l.cy - center, dpr)?;
        layers.dots(l, f, points)?;
        let half = layers.land.width() as f64 / 2. / dpr;
        image(c, &layers.land, l.cx - half, l.cy - half, dpr)?;
        if f.connections {
            c.save();
            c.set_line_cap("round");
            let [sy, co, sp, cp] = f.rotation();
            let project = |[x, y, z]: Point| {
                let u = x * co + z * sy;
                let depth = z * co - x * sy;
                let v = y * cp - depth * sp;
                (
                    l.cx + l.r * u,
                    l.cy - l.r * v,
                    depth * cp + y * sp >= 0. || u * u + v * v > 1.,
                )
            };
            for (index, route) in routes.iter().enumerate() {
                let phase = (f.time / 4800. + index as f64 * 0.382).fract();
                if phase >= 0.86 {
                    continue;
                }
                let head = (phase / 0.66 * 80.).min(80.);
                let first = (head as usize).saturating_sub(44);
                let arrival = ((phase - 0.66) / 0.20).max(0.);
                let mut prev = project(route[first]);
                let color = f.colors[index];
                c.set_stroke_style_str(COLORS[color]);
                c.set_line_width((l.r * 0.004).max(1.5));
                for i in first + 1..=head.ceil() as usize {
                    let t = (head - i as f64 + 1.).min(1.);
                    let point = project(std::array::from_fn(|j| {
                        route[i - 1][j] + t * (route[i][j] - route[i - 1][j])
                    }));
                    if prev.2 && point.2 {
                        c.set_global_alpha(
                            (1. - (head - i as f64) / 44.).min(1.).sqrt() * (1. - arrival),
                        );
                        c.begin_path();
                        c.move_to(prev.0, prev.1);
                        c.line_to(point.0, point.1);
                        c.stroke()
                    }
                    prev = point
                }
                if prev.2 {
                    c.set_global_alpha(1. - arrival);
                    let size = (l.r * 0.006).max(1.9) * 4.;
                    c.draw_image_with_html_canvas_element_and_dw_and_dh(
                        &self.palette[color],
                        prev.0 - size,
                        prev.1 - size,
                        size * 2.,
                        size * 2.,
                    )?;
                    if arrival > 0. {
                        c.begin_path();
                        c.arc(prev.0, prev.1, 2. + arrival * l.r * 0.025, 0., TAU)?;
                        c.stroke()
                    }
                }
            }
            c.restore();
        }
        layers.ribbons(c, l, f, false)
    }
}
