//! Project eight independently moving solid blocks at build time. Store
//! front-facing quads far to near. The IPL shades and scans them into YUYV.
use std::{f64::consts::PI, path::Path};
const FRAMES: usize = 240;
fn ease(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn project(p: [f64; 3], yaw: f64, tilt: f64) -> [f64; 3] {
    let [x, y, z] = p;
    let (a, b) = yaw.sin_cos();
    let (c, d) = tilt.sin_cos();
    let (u, v) = (b * x + a * z, b * z - a * x);
    [u, d * y - c * v, c * y + d * v]
}
fn coord(v: f64) -> [u8; 2] {
    (v.round() as i16).to_be_bytes()
}
fn mesh(bytes: &mut Vec<u8>, frame: usize) {
    let t = frame as f64 / 60.;
    let settle = ease((t - 1.6) / 2.4);
    let yaw = PI * 0.25 + 3.1 * (1. - (t / 1.82).min(1.)).powi(2) + 0.13 * (settle - 0.5);
    let tilt = 0.58 + 0.29 * (1. - ease(t / 1.64)) * (t * 3.).cos() + 0.065 * settle;
    let scale = 47. + 14. * ease(t / 1.65) - 2. * settle;
    let cy = 186. - 6. * ease(t / 1.60) - 2. * settle;
    let unit = |i: usize| {
        let mut p = [0.; 3];
        p[i] = 1.;
        p
    };
    let mut cubes = Vec::new();
    for index in 0..8 {
        let delay = 0.038 * ((index * 5) % 8) as f64;
        let open = 1. - ease((t - delay) / (1.58 - delay));
        let c = std::array::from_fn(|i| {
            let sign = if (index >> i) & 1 == 0 { -1. } else { 1. };
            sign * (0.538 + open * (1.15 + 0.10 * ((index + i) % 3) as f64))
        });
        let center = project(c, yaw, tilt);
        cubes.push((center, index, open));
    }
    cubes.sort_by(|a, b| a.0[2].total_cmp(&b.0[2]));
    for (center, index, open) in cubes {
        let turn = yaw + open * (index as f64 * 1.7).sin() * 1.14;
        let lift = tilt + open * (index as f64 * 1.9).cos() * 0.79;
        let axes = [0, 1, 2].map(|i| project(unit(i), turn, lift));
        let side = 0.494 - 0.24 * open;
        for axis in 0..3 {
            let normal = axes[axis];
            let sign = normal[2].signum();
            let corners = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)];
            for (u, v) in corners {
                let p: [f64; 3] = std::array::from_fn(|i| {
                    center[i]
                        + side
                            * (normal[i] * sign
                                + axes[(axis + 1) % 3][i] * u
                                + axes[(axis + 2) % 3][i] * v)
                });
                let zoom = scale * 11. / (11. - p[2]);
                bytes.extend(coord(320. + p[0] * zoom));
                bytes.extend(coord(cy - p[1] * zoom));
            }
            // Cool skylight, turquoise key light and violet reflected light.
            let surface = if normal[1] * sign > 0.42 {
                0
            } else if normal[0] * sign < 0. {
                1
            } else {
                2
            };
            bytes.push(surface);
            let sheen =
                ((normal[2].abs() - 0.45) * 65. - center[1] * 17. + center[2] * 18.).round();
            bytes.push(sheen.clamp(-64., 64.) as i8 as u8);
        }
    }
}

fn sparks(bytes: &mut Vec<u8>, frame: usize) {
    let t = frame as f64 / 60.;
    for i in 0..72 {
        let seed = (i * 173 % 251) as f64 / 251.;
        let phi = i as f64 * 2.399963;
        let (x, y, k) = if i < 48 {
            let a = ease((t - 0.36 * seed) / (1.21 + 0.32 * seed));
            let r = (1. - a) * (145. + 195. * seed) + 20.;
            let phase = phi + a * 2.35;
            (phase.cos() * r, phase.sin() * r * 0.76, 1. - a.powi(6))
        } else {
            let a = ((t - 1.53) / (0.52 + 0.88 * seed)).clamp(0., 1.);
            let r = 75. + (1. - (1. - a).powi(3)) * (33. + seed * 172.);
            (
                phi.cos() * r,
                phi.sin() * r * 0.70,
                (a * PI).sin() * (1. - a),
            )
        };
        let bright = (k * (0.50 + 0.50 * (t * 8. + phi).sin()).abs() * 255.).round();
        let pos = (((320. + x) as u32).min(1023) << 10) | ((180. + y) as u32).min(1023);
        bytes.extend(((pos << 8) | bright as u32).to_be_bytes());
    }
}

fn yuv(r: f64, g: f64, b: f64) -> [u8; 4] {
    let byte = |x: f64| x.round().clamp(0., 255.) as u8;
    let y = byte(16. + 0.257 * r + 0.504 * g + 0.098 * b);
    [
        y,
        byte(128. - 0.148 * r - 0.291 * g + 0.439 * b),
        y,
        byte(128. + 0.439 * r - 0.368 * g - 0.071 * b),
    ]
}

fn colors() -> Vec<u8> {
    let mut out = Vec::new();
    for ramp in 0..7 {
        for step in 0..256 {
            let f = step as f64 / 255.;
            let (r, g, b) = match ramp {
                0 => (38. + 161. * f, 140. + 113. * f, 245. + 10. * f),
                1 => (4. + 23. * f, 43. + 168. * f, 139. + 116. * f),
                2 => (29. + 115. * f, 17. + 65. * f, 132. + 123. * f),
                3 => (1. + 10. * f, 2. + 45. * f, 9. + 104. * f),
                4 => (140. + 115. * f, 203. + 52. * f, 255.),
                5 => (142. + 113. * f, 173. + 82. * f, 216. + 39. * f),
                _ => (118. - 63. * f, 70. + 156. * f, 255.),
            };
            out.extend(yuv(r, g, b));
        }
    }
    out
}

fn background() -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..240 {
        for x in 0..320 {
            let u = x as f64 - 160.;
            let v = y as f64 - 89.;
            let glow = (-((u / 90.).powi(2) + (v / 72.).powi(2))).exp();
            let foot = (-((u / 40.).powi(2) + ((v - 61.) / 3.).powi(2))).exp();
            let beam = (-((u / 95.).powi(2) + ((v - 61.) / 0.8).powi(2))).exp();
            let light = glow * 0.86 + foot * 0.32 + beam * 0.15;
            out.push((light * 255.).round() as u8);
        }
    }
    out
}

// Custom polygonal display lettering. Convert the six outlines into runs
// with quarter-pixel horizontal endpoints, preserving the counter in A.
fn letters() -> Vec<u8> {
    let forms = [
        "0,48 19,0 33,0 52,48 40,48 36,38 16,38 12,48|20,28 32,28 26,12",
        "0,0 41,0 41,10 11,10 11,19 37,19 37,28 11,28 11,38 41,38 41,48 0,48",
        "0,8 8,0 44,0 44,10 13,10 11,12 11,17 13,19 37,19 45,27 45,40 37,48 0,48 0,38 32,38 34,36 34,31 32,29 8,29 0,21",
        "0,10 10,0 46,0 46,10 14,10 11,13 11,35 14,38 35,38 35,29 24,29 24,20 46,20 46,48 10,48 0,38",
        "0,10 10,0 44,0 44,10 14,10 11,13 11,35 14,38 44,38 44,48 10,48 0,38",
        "0,0 14,0 25,15 36,0 50,0 32,24 50,48 36,48 25,33 14,48 0,48 18,24",
    ];
    let mut out = Vec::new();
    for (i, s) in forms.iter().enumerate() {
        let mut edges = Vec::new();
        for path in s.split('|') {
            let vertices: Vec<_> = path
                .split_whitespace()
                .map(|p| {
                    let (x, y) = p.split_once(',').unwrap();
                    (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
                })
                .collect();
            edges.extend(
                vertices
                    .iter()
                    .copied()
                    .zip(vertices.iter().copied().cycle().skip(1)),
            );
        }
        let left = [149, 208, 257, 329, 384, 435][i];
        for row in 0..48 {
            let y = row as f64 + 0.5;
            let mut xs = Vec::new();
            for &((x0, y0), (x1, y1)) in &edges {
                if (y0 <= y) != (y1 <= y) {
                    let x = left as f64 + x0 + (x1 - x0) * (y - y0) / (y1 - y0) + (48. - y) * 0.14;
                    xs.push((x * 4.).round() as u16);
                }
            }
            xs.sort();
            assert!(xs.len().is_multiple_of(2));
            for pair in xs.chunks_exact(2) {
                out.push(i as u8);
                out.push(row);
                for edge in pair {
                    out.extend(edge.to_be_bytes());
                }
            }
        }
    }
    out
}

pub fn render(dir: &Path) {
    let mut faces = Vec::new();
    let mut dust = Vec::new();
    for i in 0..FRAMES {
        mesh(&mut faces, i);
        if i < 180 {
            sparks(&mut dust, i);
        }
    }
    for (name, data) in [
        ("mesh", faces),
        ("dust", dust),
        ("sky", background()),
        ("light", colors()),
        ("type", letters()),
    ] {
        std::fs::write(dir.join(name), data).unwrap();
    }
}
