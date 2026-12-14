use std::f64::consts::{PI, TAU};

pub type Point = [f64; 3];
pub type Pair = [f64; 2];
pub type Route = [Point; 81];
pub const COLORS: [&str; 4] = ["#02eff1", "#42f518", "#ffca09", "#ff2446"];
pub const RGB: [[f32; 3]; 4] = [
    [2. / 255., 239. / 255., 241. / 255.],
    [66. / 255., 245. / 255., 24. / 255.],
    [1., 202. / 255., 9. / 255.],
    [1., 36. / 255., 70. / 255.],
];
fn surface(lon: f64, lat: f64) -> Point {
    let (sx, cx) = lon.to_radians().sin_cos();
    let (sy, cy) = lat.to_radians().sin_cos();
    [cy * sx, sy, cy * cx]
}
// Public domain Natural Earth land samples, in hundredths of a degree.
pub fn land() -> Vec<[f32; 3]> {
    include_str!("land.csv")
        .lines()
        .map(|line| {
            let (x, y) = line.split_once(',').unwrap();
            surface(
                x.parse::<f64>().unwrap() / 100.,
                y.parse::<f64>().unwrap() / 100.,
            )
            .map(|v| v as f32)
        })
        .collect()
}
pub fn routes() -> Vec<Route> {
    [
        [-74, 41, 0, 52],
        [-122, 38, -99, 19],
        [2, 49, 31, 30],
        [-46, -24, -74, 4],
        [104, 1, 139, 36],
        [151, -34, 174, -37],
        [73, 19, 55, 25],
        [18, -34, 37, -1],
        [127, 38, -123, 49],
        [-79, 44, -22, 64],
        [-3, 40, -43, -23],
        [121, 31, 101, 14],
    ]
    .into_iter()
    .map(|[x, y, u, v]| {
        let a = surface(x as f64, y as f64);
        let b = surface(u as f64, v as f64);
        let angle = (0..3).map(|i| a[i] * b[i]).sum::<f64>().acos();
        std::array::from_fn(|i| {
            let t = i as f64 / 80.;
            let lift = (1. + 0.14 * (PI * t).sin()) / angle.sin();
            std::array::from_fn(|j| {
                lift * (((1. - t) * angle).sin() * a[j] + (t * angle).sin() * b[j])
            })
        })
    })
    .collect()
}
fn curve([a, b, c, d]: [Pair; 4], steps: usize) -> Vec<Pair> {
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let u = 1. - t;
            std::array::from_fn(|j| {
                u * u * u * a[j] + 3. * u * u * t * b[j] + 3. * u * t * t * c[j] + t * t * t * d[j]
            })
        })
        .collect()
}
pub struct Lane {
    pub upper: [Vec<Pair>; 2],
    pub lower: [Vec<Pair>; 2],
    pub tip: f64,
}
pub struct Layout {
    pub w: f64,
    pub h: f64,
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub amplitude: f64,
    pub lanes: [Lane; 4],
    pub phases: [Vec<f64>; 2],
}
impl Layout {
    pub fn new(w: f64, h: f64, bottom: f64, reduced: bool) -> Self {
        let (cx, cy, r, floor) = if w <= 760. {
            (w * 0.53, h * 0.58, (w * 0.42).min(h * 0.29), 0.)
        } else {
            (w * 0.708, h * 0.51, (w * 0.245).min(h * 0.44), 0.15)
        };
        let amplitude = if reduced { 0. } else { r * 0.055 };
        let lift = (floor * r).max(bottom + 44. + amplitude - (cy - r * 0.20));
        let lanes = std::array::from_fn(|i| {
            let i = i as f64;
            let y = cy + r * (-0.06 + i * 0.17);
            let x = cx + r * (1.065 + i * 0.008);
            let tip = cy + r * (-0.34 + i * 0.12);
            let edges = |lower: bool| {
                let (width, limb, a, b, c) = if lower {
                    (r * 0.07, x + r * 0.008, 0.16, 0.27, 0.285)
                } else {
                    (0., x - r * 0.008, 0.14, 0.25, 0.27)
                };
                [
                    curve(
                        [
                            [-20., y - r * 0.125 + lift + width],
                            [cx * 0.62, y + r * 0.30 + lift + width],
                            [limb, y + r * 0.27 + width],
                            [limb, tip],
                        ],
                        160,
                    ),
                    curve(
                        [
                            [limb, tip],
                            [limb, tip - r * a],
                            [cx + r * 0.87, tip - r * b],
                            [cx + r * 0.55, tip - r * c],
                        ],
                        64,
                    ),
                ]
            };
            Lane {
                upper: edges(false),
                lower: edges(true),
                tip: x,
            }
        });
        let mut length = 0.;
        let mut previous = lanes[0].upper[0][0];
        let phases = std::array::from_fn(|k| {
            lanes[0].upper[k]
                .iter()
                .map(|&[x, y]| {
                    length += (x - previous[0]).hypot(y - previous[1]);
                    previous = [x, y];
                    length * TAU / (w * 0.82)
                })
                .collect()
        });
        Self {
            w,
            h,
            cx,
            cy,
            r,
            amplitude,
            lanes,
            phases,
        }
    }
}
pub struct Frame {
    pub yaw: f64,
    pub pitch: f64,
    pub time: f64,
    pub wave: f64,
    pub colors: [usize; 12],
    pub dpr: f64,
    pub connections: bool,
}
impl Default for Frame {
    fn default() -> Self {
        Self {
            yaw: 30_f64.to_radians(),
            pitch: 16_f64.to_radians(),
            time: 0.,
            wave: 0.,
            colors: [0; 12],
            dpr: 1.,
            connections: true,
        }
    }
}
impl Frame {
    pub fn turn(&mut self, x: f64, y: f64) {
        self.yaw += x;
        self.pitch = (self.pitch + y).clamp(-1.5, 1.5)
    }
    pub fn advance(&mut self, elapsed: f64, dragging: bool) {
        let elapsed = elapsed.min(150.);
        self.time += elapsed;
        if !dragging {
            self.yaw += elapsed * TAU / 120000.
        }
        self.wave += elapsed * TAU / 8500.;
    }
    pub fn rotation(&self) -> [f64; 4] {
        [
            self.yaw.sin(),
            self.yaw.cos(),
            self.pitch.sin(),
            self.pitch.cos(),
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn geometry() {
        let points = land();
        assert_eq!(points.len(), 13120);
        assert!(
            points
                .iter()
                .all(|p| (p.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 1e-6)
        );
        let routes = routes();
        assert_eq!(routes.len(), 12);
        for path in routes {
            for (i, r) in [(0, 1.), (40, 1.14), (80, 1.)] {
                assert!((path[i].iter().map(|v| v * v).sum::<f64>().sqrt() - r).abs() < 1e-10)
            }
        }
    }
    #[test]
    fn layout_and_rotation() {
        for w in [360., 1280.] {
            let l = Layout::new(w, 700., 220., true);
            assert_eq!(l.amplitude, 0.);
            assert_eq!(l.phases[0][160], l.phases[1][0]);
            for lane in l.lanes {
                for edge in [lane.upper, lane.lower] {
                    assert_eq!(edge[0][160], edge[1][0])
                }
            }
        }
        let mut f = Frame::default();
        let yaw = f.yaw;
        f.advance(500., true);
        assert_eq!(f.time, 150.);
        assert_eq!(f.yaw, yaw);
        f.turn(1., 8.);
        assert_eq!(f.pitch, 1.5);
    }
}
