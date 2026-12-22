//! Generate the perspective scene and encode its geometry. All coordinates
//! are in a 768 by 384 design space until the GS fixed-point conversion.
use std::{collections::BTreeMap, f64::consts::TAU};
type V = [f64; 3];
type P = [f64; 2];
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul(a: V, k: f64) -> V {
    a.map(|x| x * k)
}
fn lerp(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}
fn blend(a: V, b: V, k: f64) -> V {
    add(mul(a, 1. - k), mul(b, k))
}
fn ease(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn ramp(t: f64, a: f64, b: f64) -> f64 {
    ease((t - a) / (b - a))
}
fn pt(a: P, b: P, k: f64) -> P {
    [lerp(a[0], b[0], k), lerp(a[1], b[1], k)]
}
const ICE: V = [126., 209., 255.];
const WHITE: V = [230., 248., 255.];
const BLUE: V = [54., 120., 255.];
const VIOLET: V = [148., 91., 255.];
const BLACK: V = [0.; 3];
const O: P = [384., 192.];

struct Scene {
    vertices: Vec<[u32; 2]>,
    index: BTreeMap<[u32; 2], u16>,
    layers: [Vec<u16>; 2],
    fade: f64,
}
impl Scene {
    fn vertex(&mut self, [x, y]: P, c: V) -> u16 {
        let px = |v: f64| ((v + 1024.) * 16.).round().clamp(0., 65535.) as u32;
        let [r, g, b] = c.map(|v| (v * self.fade).round().clamp(0., 255.) as u32);
        let point = [
            px(x * 5. / 6.) | (px(y * 5. / 6. + 64.) << 16),
            r | (g << 8) | (b << 16) | 0x80000000,
        ];
        *self.index.entry(point).or_insert_with(|| {
            let i = u16::try_from(self.vertices.len()).unwrap();
            self.vertices.push(point);
            i
        })
    }
    fn tri(&mut self, layer: usize, p: [P; 3], c: [V; 3]) {
        if [768., 384.]
            .iter()
            .enumerate()
            .any(|(i, &max)| p.iter().all(|v| v[i] < 0.) || p.iter().all(|v| v[i] > max))
        {
            return;
        }
        let ids = [0, 1, 2].map(|i| self.vertex(p[i], c[i]));
        self.layers[layer].extend(ids);
    }
    fn quad(&mut self, l: usize, p: [P; 4], c: [V; 4]) {
        for a in [[0, 1, 2], [0, 2, 3]] {
            self.tri(l, a.map(|i| p[i]), a.map(|i| c[i]));
        }
    }
    fn beam(&mut self, l: usize, a: P, b: P, w: f64, c: V, d: V) {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let k = w * 0.5 / x.hypot(y).max(0.001);
        let shift = |p: P, s: f64| [p[0] - s * y * k, p[1] + s * x * k];
        self.quad(
            l,
            [shift(a, 1.), shift(b, 1.), shift(b, -1.), shift(a, -1.)],
            [c, d, d, c],
        );
    }
    fn halo(&mut self, a: P, w: f64, h: f64, color: V, n: usize) {
        let ring = |i: usize| {
            let p = TAU * (i % n) as f64 / n as f64;
            [a[0] + w * p.cos(), a[1] + h * p.sin()]
        };
        for i in 0..n {
            self.tri(1, [a, ring(i), ring(i + 1)], [color, BLACK, BLACK]);
        }
    }
    fn star(&mut self, a: P, r: f64, f: f64) {
        self.halo(a, 4. * r, 2.2 * r, mul(BLUE, 0.28 * f), 12);
        self.halo(a, r, r, mul(ICE, 0.84 * f), 10);
        self.halo(a, 3. * r, 1.3, mul(WHITE, f), 4);
        self.halo(a, 1.7, r * 1.6, mul(ICE, f), 4);
        self.halo(a, r * 0.24, r * 0.52, mul(WHITE, 1.5 * f), 4);
    }
    fn pack(self, out: &mut Vec<u8>) {
        assert!(
            self.layers
                .iter()
                .all(|v| v.len() % 3 == 0 && v.len() < 32768)
        );
        for n in [
            self.vertices.len(),
            self.layers[0].len(),
            self.layers[1].len(),
        ] {
            out.extend((n as u32).to_le_bytes());
        }
        for u in self.vertices.into_iter().flatten() {
            out.extend(u.to_le_bytes());
        }
        for u in self.layers.into_iter().flatten() {
            out.extend(u.to_le_bytes());
        }
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
}

pub fn render() -> Vec<u8> {
    let mut data = vec![0u8; 300 * 4];
    for frame in 0..300 {
        // The glint has passed. Hold the resolved title until fade-out.
        if (256..=271).contains(&frame) {
            data.copy_within(255 * 4..256 * 4, 4 * frame);
            continue;
        }
        let t = frame as f64 / 60.;
        let mut scene = Scene {
            vertices: vec![],
            index: BTreeMap::new(),
            layers: Default::default(),
            fade: ramp(t, 0., 0.32) * (1. - ramp(t, 4.52, 4.96)),
        };
        draw(&mut scene, t);
        let start = data.len() as u32;
        data[4 * frame..4 * frame + 4].copy_from_slice(&start.to_le_bytes());
        scene.pack(&mut data);
    }
    data
}
struct Camera {
    eye: V,
    tilt: f64,
    roll: f64,
    lens: f64,
}
impl Camera {
    fn at(t: f64) -> Self {
        let fly = ramp(t, 0.44, 2.1);
        let rise = ramp(t, 1.66, 2.52);
        let sway = (fly * TAU).sin() * (1. - rise);
        Self {
            eye: [
                0.65 * sway,
                lerp(0.94, 9., rise),
                -13. + 10. * fly - 10. * rise,
            ],
            tilt: lerp(-0.035, 0.65, rise),
            roll: sway * 0.085,
            lens: lerp(344., 510., rise),
        }
    }
    fn project(&self, v: V) -> (P, f64) {
        let [x, y, z] = add(v, mul(self.eye, -1.));
        let (a, b) = self.tilt.sin_cos();
        let k = self.lens / (b * z - a * y).max(0.18);
        let h = -y * b - z * a;
        let (u, w) = self.roll.sin_cos();
        ([O[0] + k * (x * w - h * u), O[1] + k * (x * u + h * w)], k)
    }
}
fn pillar(i: usize) -> (V, f64, V) {
    let a = (0.11 + 0.78 * (i / 2) as f64 / 8.) * TAU * 0.5;
    let x = if i % 2 == 0 { 1. } else { -1. };
    let seed = (i * 17 % 11) as f64 / 10.;
    (
        [
            x * (2.5 + 3.45 * a.sin()) * (0.88 + 0.2 * seed),
            0.,
            7.3 * a.cos(),
        ],
        1.7 + seed * 3.1,
        if i % 5 == 1 || i % 4 == 0 {
            VIOLET
        } else {
            BLUE
        },
    )
}
fn crystal(s: &mut Scene, c: &Camera, i: usize, t: f64) {
    let ([x, _, z], height, hue) = pillar(i);
    let (a, k) = c.project([x, 0., z]);
    if a[0] < -190. || a[0] > 958. {
        return;
    }
    let rise = ramp(t, 0.27 + (z + 7.) * 0.019, 0.84 + (z + 7.) * 0.023);
    let light = rise * (1. - ramp(t, 2.35, 3.04));
    if light < 0.005 {
        return;
    }
    let width = 0.16 + height * 0.068;
    let h = rise * height * (1. - 0.5 * ramp(t, 1.87, 2.52));
    let b = [x - width, 0., z - 0.18];
    let d = [x + width, 0., z + 0.18];
    let tip = [x + width * 1.31, h, z + 0.28];
    let l = c.project(b).0;
    let r = c.project(d).0;
    let u = c.project(tip).0;
    let v = c.project([x - width * 0.72, h * 0.79, z - 0.08]).0;
    let m = pt(l, r, 0.43);
    let n = pt(v, u, 0.43);
    let q = pt(r, u, 0.78);
    let tint = |k: f64| mul(hue, k * light);
    let rim = |k: f64| mul(blend(hue, WHITE, 0.62), k * light);
    let f = c.project([x, -h * 1.32, z]).0;
    let g = [f[0] - width * k, f[1]];
    let j = [f[0] + width * k, f[1]];
    s.quad(1, [l, r, j, g], [tint(0.35), tint(0.13), BLACK, BLACK]);
    s.tri(1, [l, m, f], [rim(0.32), tint(0.16), BLACK]);
    s.quad(
        0,
        [l, m, n, v],
        [rim(0.85), tint(0.21), tint(0.12), rim(0.56)],
    );
    s.quad(
        0,
        [m, r, u, n],
        [tint(0.09), tint(0.66), tint(0.27), tint(0.08)],
    );
    s.tri(
        0,
        [v, u, pt(l, v, 0.6)],
        [rim(0.88), tint(0.08), tint(0.28)],
    );
    s.tri(
        1,
        [v, q, pt(l, v, 0.59)],
        [tint(0.1), rim(0.46), tint(0.06)],
    );
    s.tri(
        1,
        [l, pt(r, u, 0.45), pt(r, u, 0.55)],
        [rim(0.45), BLACK, tint(0.36)],
    );
    for (a, b) in [(l, v), (r, u), (u, v)] {
        s.beam(1, a, b, (k * 0.012).clamp(0.95, 2.), rim(0.37), rim(0.82));
    }
    s.halo(a, k * 1.5, k * 0.26, rim(0.69), 6);
    s.halo(a, k * 0.85, k * 1.65, tint(0.21), 6);
    if i % 3 == 0 {
        s.halo(v, k * 0.7, k * 0.85, tint(0.28), 6);
    }
}
fn orbit(s: &mut Scene, c: &Camera, t: f64) {
    let light = 1. - ramp(t, 2.52, 2.97);
    if light == 0. {
        return;
    }
    let a = ramp(t, 0.23, 1.87);
    let b = ramp(t, 1.81, 2.56);
    let head = |delay: f64| {
        let p = a * 8.46 - delay * 3.7;
        let path = [
            (p.sin() * 2.25 - 2.6 * delay) * a,
            1.5 + p.cos() * 0.32 * a - 2.7 * delay * a,
            -7.2 + a * 10.4 - delay * (0.1 + 3.45 * a),
        ];
        let theta = TAU * (b * 0.8 - delay * 0.31);
        let radius = 4.75 * (1. - ramp(b - delay * 0.55, 0.28, 1.));
        c.project(blend(
            path,
            [radius * theta.cos(), 1.1, radius * theta.sin()],
            b,
        ))
        .0
    };
    let p = head(0.);
    if a > 0.001 {
        let edge = |d: f64, w: f64| {
            let [x, y] = head(d);
            let [u, v] = head(d + 0.002);
            let r = w * (0.8 + 6. * d * d * a) * (1. - b * 0.52) / (u - x).hypot(v - y).max(0.0001);
            [x + (v - y) * r, y - (u - x) * r]
        };
        let f = |d: f64| light * (1. - d * d) * ramp(a, 0., 0.07);
        for i in 0..22 {
            let d = i as f64 / 22.;
            let e = (i + 1) as f64 / 22.;
            let k = |d: f64| mul(ICE, f(d) * 0.63);
            s.quad(
                1,
                [edge(d, -1.), edge(e, -1.), edge(e, 1.), edge(d, 1.)],
                [k(d), k(e), k(e), k(d)],
            );
            for w in [-6., 6.] {
                s.quad(
                    1,
                    [head(d), head(e), edge(e, w), edge(d, w)],
                    [k(d), k(e), BLACK, BLACK],
                );
            }
        }
    }
    s.star(p, 18. + 15. * b, light);
    let reflection = [p[0], 268.];
    let v = 1. - ramp(t, 0.4, 1.);
    if v > 0. {
        s.halo(reflection, 14., 112., mul(ICE, 0.43 * v), 6);
        s.star(reflection, 10., 0.74 * v);
        for i in 0..42 {
            let ring = |n: i32| {
                let a = TAU * n as f64 / 42.;
                let r = 75. + t * 285.;
                [384. + a.cos() * r, 268. + a.sin() * r * 0.085]
            };
            s.beam(
                1,
                ring(i),
                ring(i + 1),
                1.2,
                mul(BLUE, v * 0.36),
                mul(ICE, v * 0.39),
            );
        }
    }
}
fn draw(s: &mut Scene, t: f64) {
    let cam = Camera::at(t);
    let horizon = lerp(257., 239., ramp(t, 1.7, 2.6));
    let sky = [1., 2., 6.];
    let band = [9., 19., 37.];
    let a = [0., horizon];
    let b = [768., horizon];
    s.quad(0, [[0., 0.], [768., 0.], b, a], [BLACK, sky, band, band]);
    s.quad(
        0,
        [a, b, [768., 384.], [0., 384.]],
        [band, band, BLACK, BLACK],
    );
    s.halo([384., horizon], 490., 2., [25., 50., 75.], 6);
    for i in 0..12 {
        let x = (i * 319 % 761) as f64;
        let y = horizon + (i * i) as f64 * 0.27;
        s.halo([x, y], 120., 0.9, [7., 14., 24.], 4);
    }
    for i in 0..18 {
        crystal(s, &cam, i, t);
    }
    orbit(s, &cam, t);
    if t > 2.32 {
        title(s, t);
    }
}

// The wordmark is built of cut strips. Each strip has a separate
// trajectory from a prism on the ring to its position on the title.
type Facet = [P; 4];
fn bar(x: f64, y: f64, w: f64, h: f64) -> Facet {
    [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}
fn glyph(letter: char) -> Vec<Facet> {
    match letter {
        'A' => vec![
            [[0., 50.], [19., 0.], [31., 0.], [12., 50.]],
            [[26., 0.], [38., 0.], [55., 50.], [42., 50.]],
            bar(13., 31., 28., 9.),
        ],
        'E' => vec![
            bar(0., 0., 12., 50.),
            bar(12., 0., 35., 10.),
            bar(12., 20., 30., 10.),
            bar(12., 40., 35., 10.),
        ],
        'S' => vec![
            [[0., 6.], [6., 0.], [46., 0.], [46., 10.]],
            bar(0., 6., 12., 18.),
            [[0., 6.], [46., 10.], [12., 10.], [0., 10.]],
            [[0., 24.], [12., 20.], [40., 20.], [46., 26.]],
            [[0., 24.], [46., 26.], [35., 30.], [6., 30.]],
            [[34., 25.], [46., 26.], [46., 44.], [34., 44.]],
            [[0., 40.], [36., 40.], [46., 44.], [40., 50.]],
            [[0., 40.], [40., 50.], [8., 50.], [0., 50.]],
        ],
        'P' => vec![
            bar(0., 0., 12., 50.),
            [[12., 0.], [40., 0.], [46., 6.], [12., 10.]],
            [[34., 6.], [46., 6.], [46., 25.], [34., 25.]],
            [[12., 21.], [46., 25.], [40., 31.], [12., 31.]],
            bar(12., 6., 23., 4.),
            bar(12., 21., 23., 4.),
        ],
        '2' => vec![
            [[0., 0.], [40., 0.], [46., 6.], [0., 10.]],
            bar(0., 6., 35., 4.),
            [[34., 6.], [46., 6.], [46., 21.], [34., 20.]],
            [[7., 25.], [34., 16.], [46., 21.], [40., 26.]],
            [[0., 32.], [7., 25.], [40., 26.], [12., 35.]],
            [[0., 32.], [12., 33.], [12., 40.], [0., 40.]],
            bar(0., 40., 46., 10.),
        ],
        _ => unreachable!(),
    }
}
fn title(s: &mut Scene, t: f64) {
    let hold = ramp(t, 3.05, 3.75);
    let sweep = lerp(64., 719., ramp(t, 3.38, 4.24));
    let shine = |x: f64| (-((x - sweep) / 48.).powi(2)).exp();
    let cam = Camera::at(2.55);
    for (j, letter) in "AESPS2".chars().enumerate() {
        let x = [0., 59., 111., 177., 230., 282.][j];
        let base = if j < 3 {
            [186., 201., 232.]
        } else {
            [[15., 204., 251.], [43., 146., 254.], [110., 82., 247.]][j - 3]
        };
        let pos = |[u, v]: P| {
            [
                384. + (x + u - 164. + (25. - v) * 0.34) * 1.61,
                181. + (v - 25.) * 1.61,
            ]
        };
        for (i, p) in glyph(letter).into_iter().enumerate() {
            let id = (i * 13 + j * 7) % 18;
            let phase = (id * 7 % 13) as f64 / 13.;
            let time = t - 0.068 * j as f64 - 0.15 * phase;
            let k = ramp(time, 2.24, 2.91);
            if k <= 0. {
                continue;
            }
            let ([a, _, b], h, hue) = pillar(id);
            let origin = cam.project([a, h * 0.45, b]).0;
            let mid = pt(pt(p[0], p[1], 0.5), pt(p[2], p[3], 0.5), 0.5);
            let arc = (k * TAU * 0.5).sin();
            let [cx, cy] = pt(origin, pos(mid), k);
            let (sin, cos) = ((phase - 0.5) * 7. * (1. - k)).sin_cos();
            let pts = p.map(|v| {
                let [x, y] = pos(v);
                let [u, w] = pos(mid);
                let dx = (x - u) * lerp(0.38, 1., k);
                let dy = (y - w) * lerp(0.18, 1., k);
                let depth = 1. + arc * dy / 92.;
                [
                    cx + arc * (phase - 0.5) * 195. + (dx * cos - dy * sin) / depth,
                    cy - arc * (90. + phase * 59.) + (dx * sin + dy * cos) / depth,
                ]
            });
            let light = ramp(k, 0., 0.29);
            let color = |index: usize| {
                let [u, v] = p[index];
                let front = add(
                    mul(base, 0.89 + 0.16 * (v * 0.115 + 1.4).cos()),
                    mul(WHITE, 0.05 + 0.17 * (1. - v / 50.) + 0.08 * (u / 46.)),
                );
                let shard = blend(hue, WHITE, [0.95, 0.44, 0.18, 0.03][index]);
                let f = if index == 0 { 1. } else { 0.31 + phase * 0.32 };
                mul(blend(mul(shard, f), front, hold), light)
            };
            s.quad(0, pts, [0, 1, 2, 3].map(color));
            for r in 0..4 {
                if hold > 0.95 && r == 2 {
                    continue;
                }
                let u = pts[r];
                let v = pts[(r + 1) % 4];
                let f = light * lerp(0.68, if r == 0 && p[0][1] == 0. { 0.29 } else { 0. }, hold);
                s.beam(1, u, v, 1.22, mul(WHITE, f), mul(ICE, f));
            }
            if k > 0.63 && hold < 1. {
                let mirror = pts.map(|[x, y]| [x, 242. + (221.5 - y) * 1.17]);
                let colors = mirror.map(|[_, y]| {
                    mul(
                        base,
                        0.12 * (1. - hold) * ramp(k, 0.63, 1.) * ramp(y, 342., 235.),
                    )
                });
                s.quad(1, mirror, colors);
            }
        }
        let [cx, _] = pos([24., 25.]);
        let f = ramp(t, 2.86 + j as f64 * 0.08, 3.72);
        s.halo([cx, 181.], 98., 82., mul(base, 0.17 * f), 10);
        s.halo([cx, 253.], 84., 30., mul(base, 0.24 * f), 10);
        s.halo([cx, 243.], 110., 1.4, mul(base, 0.34 * f), 6);
        for q in 0..5 {
            let x = cx + q as f64 * 14. - 31.;
            s.halo(
                [x, 252.],
                16.,
                85. - 7. * (q % 3) as f64,
                mul(
                    base,
                    (0.105 + 0.08 * (q as f64 * 2.).cos() + 0.16 * shine(x)) * f,
                ),
                4,
            );
        }
    }
    let flash = ramp(t, 3.35, 3.55) * (1. - ramp(t, 3.97, 4.24));
    if flash > 0. {
        s.star([sweep, 141.], 21., flash);
    }
}
