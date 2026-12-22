//! Build-time generator for the intro's data (runs on the host from
//! build.rs): the extruded "AES-PSX" logo and "AES OXIDE" tagline meshes, the
//! sine table and star seeds, the synthesized instruments encoded to SPU
//! ADPCM, and the jingle's event list. Output: OUT_DIR/intro_data.rs.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::fmt::Write;

const SEC: &str = "#[unsafe(link_section = \".rom_rodata.intro\")]";

pub fn generate() {
    println!("cargo:rerun-if-changed=src/intro/gen.rs");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut src = String::new();
    mesh(&mut src);
    tables(&mut src);
    tag_mesh(&mut src);
    audio(&mut src);
    std::fs::write(out.join("intro_data.rs"), src).unwrap();
}

// -------------------------------------------------------------------
// Logo mesh. Each glyph is a set of convex pieces (counter-clockwise,
// y up, cap height 20, vertical strokes 5 wide, horizontal bars 4).
// -------------------------------------------------------------------

type P2 = (f64, f64);

fn glyph(c: char) -> (f64, Vec<Vec<P2>>) {
    match c {
        'A' => (
            18.0,
            vec![
                vec![(0., 0.), (5., 0.), (5., 15.), (0., 15.)],
                vec![(13., 0.), (18., 0.), (18., 15.), (13., 15.)],
                vec![(0., 15.), (18., 15.), (13., 20.), (5., 20.)],
                vec![(5., 6.), (13., 6.), (13., 10.), (5., 10.)],
            ],
        ),
        'E' => (
            15.0,
            vec![
                vec![(0., 4.), (5., 4.), (5., 16.), (0., 16.)],
                vec![(0., 16.), (15., 16.), (15., 20.), (3., 20.)],
                vec![(5., 8.), (13., 8.), (13., 12.), (5., 12.)],
                vec![(0., 0.), (12., 0.), (15., 4.), (0., 4.)],
            ],
        ),
        'S' => (
            16.0,
            vec![
                vec![(0., 16.), (16., 16.), (16., 20.), (3., 20.)],
                vec![(0., 12.), (5., 12.), (5., 16.), (0., 16.)],
                vec![(0., 8.), (16., 8.), (16., 12.), (0., 12.)],
                vec![(11., 4.), (16., 4.), (16., 8.), (11., 8.)],
                vec![(0., 0.), (13., 0.), (16., 4.), (0., 4.)],
            ],
        ),
        '-' => (9.0, vec![vec![(0., 8.), (9., 8.), (9., 12.), (0., 12.)]]),
        'P' => (
            16.0,
            vec![
                vec![(0., 0.), (5., 0.), (5., 16.), (0., 16.)],
                vec![(0., 16.), (16., 16.), (13., 20.), (3., 20.)],
                vec![(11., 12.), (16., 12.), (16., 16.), (11., 16.)],
                vec![(5., 8.), (13., 8.), (16., 12.), (5., 12.)],
            ],
        ),
        'X' => {
            // Two crossing bars (5 wide horizontally, slope 0.65): a
            // centre diamond plus four arms.
            let k = 0.65;
            let y_lo = 8.0 / (2.0 * k);
            let y_hi = 18.0 / (2.0 * k);
            (
                18.0,
                vec![
                    vec![(9.0, y_lo), (11.5, 10.), (9.0, y_hi), (6.5, 10.)],
                    vec![(0., 0.), (5., 0.), (9.0, y_lo), (6.5, 10.)],
                    vec![(13., 0.), (18., 0.), (11.5, 10.), (9.0, y_lo)],
                    vec![(11.5, 10.), (18., 20.), (13., 20.), (9.0, y_hi)],
                    vec![(6.5, 10.), (9.0, y_hi), (5., 20.), (0., 20.)],
                ],
            )
        }
        'O' => (
            18.0,
            vec![
                vec![(0., 4.), (5., 4.), (5., 16.), (0., 16.)],
                vec![(13., 4.), (18., 4.), (18., 16.), (13., 16.)],
                vec![(0., 16.), (18., 16.), (15., 20.), (3., 20.)],
                vec![(3., 0.), (15., 0.), (18., 4.), (0., 4.)],
            ],
        ),
        'I' => (5.0, vec![vec![(0., 0.), (5., 0.), (5., 20.), (0., 20.)]]),
        'D' => (
            17.0,
            vec![
                vec![(0., 0.), (5., 0.), (5., 20.), (0., 20.)],
                vec![(5., 16.), (17., 16.), (14., 20.), (5., 20.)],
                vec![(12., 4.), (17., 4.), (17., 16.), (12., 16.)],
                vec![(5., 0.), (14., 0.), (17., 4.), (5., 4.)],
            ],
        ),
        ' ' => (9.0, Vec::new()),
        _ => unreachable!(),
    }
}

/// Base colour of a glyph group at height `y` (0 = baseline, 20 = cap):
/// a linear ramp, so Gouraud interpolation across any face reproduces it
/// exactly and adjacent pieces meet without seams.
fn ramp(group: usize, y: f64) -> [f64; 3] {
    let (top, bot) = match group {
        0 => ([252., 255., 255.], [102., 158., 233.]), // AES: silver
        1 => ([235., 235., 240.], [110., 115., 135.]), // dash
        2 => ([255., 231., 155.], [239., 81., 29.]), // PSX: gold
        _ => ([192., 206., 234.], [40., 52., 90.]), // tagline: steel
    };
    let t = (y / 20.0).clamp(0.0, 1.0);
    [0, 1, 2].map(|i| bot[i] + (top[i] - bot[i]) * t)
}

fn cross2(a: P2, b: P2) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn sub2(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}

struct Mesh {
    verts: Vec<[i16; 3]>,
    index: HashMap<[i16; 3], u16>,
    faces: Vec<(Vec<u16>, [i16; 3], u16, Vec<u32>)>,
}

impl Mesh {
    fn vert(&mut self, p: [f64; 3]) -> u16 {
        let k = p.map(|c| c.round() as i16);
        if let Some(&i) = self.index.get(&k) {
            return i;
        }
        let i = self.verts.len() as u16;
        self.verts.push(k);
        self.index.insert(k, i);
        i
    }

    /// Add a planar convex face given in cyclic order with its outward
    /// unit normal. The stored winding makes the GTE's NCLIP positive
    /// exactly when the face looks at the camera (camera at the origin
    /// looking down +z, y down): cross(v1-v0, v2-v0) opposes the normal.
    fn face(&mut self, mut pts: Vec<[f64; 3]>, n: [f64; 3], kind: u16, mut cols: Vec<[f64; 3]>) {
        let e1 = [
            pts[1][0] - pts[0][0],
            pts[1][1] - pts[0][1],
            pts[1][2] - pts[0][2],
        ];
        let e2 = [
            pts[2][0] - pts[0][0],
            pts[2][1] - pts[0][1],
            pts[2][2] - pts[0][2],
        ];
        let c = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        if c[0] * n[0] + c[1] * n[1] + c[2] * n[2] > 0.0 {
            pts.reverse();
            cols.reverse();
        }
        let mut idx: Vec<u16> = pts.iter().map(|&p| self.vert(p)).collect();
        if idx.len() == 3 {
            idx.push(idx[2]);
            cols.push(cols[2]);
        }
        let mul = match kind {
            0 => 1.0,
            1 => 0.86,
            _ => 0.55,
        };
        // Colour words carry the Gouraud-quad command (0x38) in the CODE
        // byte: NCCS passes it through, so the lit colour is a ready
        // packet word.
        let cw: Vec<u32> = cols
            .iter()
            .map(|c| {
                let q = c.map(|v| ((v * mul).round() as i32).clamp(0, 255) as u32);
                0x3800_0000 | q[2] << 16 | q[1] << 8 | q[0]
            })
            .collect();
        let nn = n.map(|v| (v * 4096.0).round() as i16);
        self.faces.push((idx, nn, kind, cw));
    }
}

/// Place a glyph's pieces at `x` and make every piece counter-clockwise.
fn place(pieces: Vec<Vec<P2>>, x: f64) -> Vec<Vec<P2>> {
    pieces
        .into_iter()
        .map(|p| {
            let mut p: Vec<P2> = p.into_iter().map(|(px, py)| (px + x, py)).collect();
            let area: f64 = (0..p.len())
                .map(|i| cross2(p[i], p[(i + 1) % p.len()]))
                .sum();
            if area < 0.0 {
                p.reverse();
            }
            p
        })
        .collect()
}

/// Extrude one glyph (its convex pieces) between z = -depth/2 (front)
/// and +depth/2 (back); `to3` maps a 2D point to model space.
fn extrude(m: &mut Mesh, group: usize, pieces: &[Vec<P2>], depth: f64, to3: &dyn Fn(P2, f64) -> [f64; 3]) {
    let zf = -depth / 2.0;
    let zb = depth / 2.0;
    for (pi, piece) in pieces.iter().enumerate() {
        let cols: Vec<[f64; 3]> = piece.iter().map(|p| ramp(group, p.1)).collect();
        m.face(
            piece.iter().map(|&p| to3(p, zf)).collect(),
            [0., 0., -1.],
            0,
            cols.clone(),
        );
        m.face(
            piece.iter().map(|&p| to3(p, zb)).collect(),
            [0., 0., 1.],
            2,
            cols,
        );
        // Side walls: every edge minus the stretches it shares
        // (collinear, opposite direction) with another piece.
        for e in 0..piece.len() {
            let a = piece[e];
            let b = piece[(e + 1) % piece.len()];
            let d = sub2(b, a);
            let len2 = d.0 * d.0 + d.1 * d.1;
            let len = len2.sqrt();
            let mut covered: Vec<(f64, f64)> = Vec::new();
            for (qi, other) in pieces.iter().enumerate() {
                if qi == pi {
                    continue;
                }
                for f in 0..other.len() {
                    let c = other[f];
                    let g = other[(f + 1) % other.len()];
                    if (cross2(d, sub2(c, a)) / len).abs() > 1e-6
                        || (cross2(d, sub2(g, a)) / len).abs() > 1e-6
                    {
                        continue;
                    }
                    let dd = sub2(g, c);
                    if d.0 * dd.0 + d.1 * dd.1 >= 0.0 {
                        continue;
                    }
                    let t0 = ((c.0 - a.0) * d.0 + (c.1 - a.1) * d.1) / len2;
                    let t1 = ((g.0 - a.0) * d.0 + (g.1 - a.1) * d.1) / len2;
                    let (lo, hi) = (t0.min(t1).max(0.0), t0.max(t1).min(1.0));
                    if hi > lo {
                        covered.push((lo, hi));
                    }
                }
            }
            covered.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap());
            let mut free = Vec::new();
            let mut t = 0.0;
            for (lo, hi) in covered {
                if lo > t + 1e-6 {
                    free.push((t, lo));
                }
                t = f64::max(t, hi);
            }
            if t < 1.0 - 1e-6 {
                free.push((t, 1.0));
            }
            let n2 = (d.1 / len, -d.0 / len); // outward for a CCW piece
            let n3 = [n2.0, -n2.1, 0.0];
            for (t0, t1) in free {
                let p = (a.0 + d.0 * t0, a.1 + d.1 * t0);
                let q = (a.0 + d.0 * t1, a.1 + d.1 * t1);
                let (cp, cq) = (ramp(group, p.1), ramp(group, q.1));
                m.face(
                    vec![to3(p, zf), to3(q, zf), to3(q, zb), to3(p, zb)],
                    n3,
                    1,
                    vec![cp, cq, cq, cp],
                );
            }
        }
    }
}

impl Mesh {
    fn new() -> Self {
        Mesh {
            verts: Vec::new(),
            index: HashMap::new(),
            faces: Vec::new(),
        }
    }

    /// Pad the vertex list to a multiple of three (RTPT batches).
    fn pad(&mut self) {
        while self.verts.len() % 3 != 0 {
            let v = self.verts[0];
            self.verts.push(v);
        }
    }
}

/// Write a vertex and face table: `<name>_VERTS` / `<name>_FACES` with
/// their `N_` counts (no prefix for the logo).
fn emit(src: &mut String, name: &str, verts: &[[i16; 3]], faces: &[(Vec<u16>, [i16; 3], u16, Vec<u32>)]) {
    writeln!(src, "pub const {name}N_VERTS: usize = {};", verts.len()).unwrap();
    writeln!(src, "{SEC}\npub static {name}VERTS: [[u32; 2]; {name}N_VERTS] = [").unwrap();
    for v in verts {
        let xy = (v[0] as u16 as u32) | (v[1] as u16 as u32) << 16;
        writeln!(src, "    [0x{xy:08X}, 0x{:08X}],", v[2] as u16 as u32).unwrap();
    }
    writeln!(src, "];").unwrap();
    writeln!(src, "pub const {name}N_FACES: usize = {};", faces.len()).unwrap();
    writeln!(src, "{SEC}\npub static {name}FACES: [Face; {name}N_FACES] = [").unwrap();
    for (idx, n, kind, c) in faces {
        let nxy = (n[0] as u16 as u32) | (n[1] as u16 as u32) << 16;
        writeln!(
            src,
            "    Face {{ v: [{}, {}, {}, {}], nxy: 0x{nxy:08X}, nz: {}, kind: {kind}, c: [0x{:08X}, 0x{:08X}, 0x{:08X}, 0x{:08X}] }},",
            idx[0], idx[1], idx[2], idx[3], n[2] as u16 as u32, c[0], c[1], c[2], c[3]
        )
        .unwrap();
    }
    writeln!(src, "];").unwrap();
}

fn mesh(src: &mut String) {
    let text = "AES-PSX";
    let gap = 3.0;
    let scale = 4.0;
    let depth = 26.0;
    let mut glyphs = Vec::new();
    let mut x = 0.0;
    for (i, ch) in text.chars().enumerate() {
        let (w, pieces) = glyph(ch);
        let group = if i < 3 {
            0
        } else if ch == '-' {
            1
        } else {
            2
        };
        glyphs.push((group, place(pieces, x)));
        x += w + gap;
    }
    let width = x - gap;
    let cx = width / 2.0;
    let to3 = |p: P2, z: f64| [(p.0 - cx + (p.1-10.)*0.21) * scale, -(p.1 - 10.0) * scale, z];
    let mut m = Mesh::new();
    for (group, pieces) in &glyphs {
        extrude(&mut m, *group, pieces, depth, &to3);
    }
    m.pad();
    emit(src, "", &m.verts, &m.faces);
}

/// The "AES OXIDE" tagline: the same extruded block letters, one small
/// mesh per letter (modelled around the letter's own centre, so each can
/// turn on its own axis), in one vertex / face table. `TAG_LETTERS`
/// holds per letter: first vertex, vertex count (a multiple of three),
/// first face, face count (face indices are relative to the letter's
/// first vertex) and the letter centre's x offset from the line centre,
/// in model units.
fn tag_mesh(src: &mut String) {
    let text = "AES OXIDE";
    let gap = 3.0;
    let scale = 4.0;
    let depth = 30.0;
    let mut placed = Vec::new();
    let mut x = 0.0;
    for ch in text.chars() {
        let (w, pieces) = glyph(ch);
        if !pieces.is_empty() {
            placed.push((x, w, pieces));
        }
        x += w + gap;
    }
    let cx = (x - gap) / 2.0;
    let mut verts = Vec::new();
    let mut faces = Vec::new();
    let mut letters = Vec::new();
    for (x0, w, pieces) in placed {
        let mut m = Mesh::new();
        let to3 = |p: P2, z: f64| [(p.0 - w / 2.0) * scale, -(p.1 - 10.0) * scale, z];
        extrude(&mut m, 3, &place(pieces, 0.0), depth, &to3);
        m.pad();
        let off = ((x0 + w / 2.0 - cx) * scale).round() as i32;
        letters.push([verts.len() as i32, m.verts.len() as i32, faces.len() as i32, m.faces.len() as i32, off]);
        verts.extend(m.verts);
        faces.extend(m.faces);
    }
    emit(src, "TAG_", &verts, &faces);
    writeln!(src, "pub const TAG_N_LETTERS: usize = {};", letters.len()).unwrap();
    writeln!(src, "{SEC}\npub static TAG_LETTERS: [[i16; 5]; TAG_N_LETTERS] = [").unwrap();
    for l in &letters {
        writeln!(src, "    [{}, {}, {}, {}, {}],", l[0], l[1], l[2], l[3], l[4]).unwrap();
    }
    writeln!(src, "];").unwrap();
}

// -------------------------------------------------------------------
// Sine table (1024 steps per turn, 4.12 fixed point) and star seeds.
// -------------------------------------------------------------------

struct Lcg(u32);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo) as u32) as i32
    }
}

fn tables(src: &mut String) {
    writeln!(src, "{SEC}\npub static SIN: [i16; 1024] = [").unwrap();
    for i in 0..1024 {
        let v = ((i as f64) * 2.0 * PI / 1024.0).sin() * 4096.0;
        write!(src, "{},", v.round() as i32).unwrap();
        if i % 16 == 15 {
            writeln!(src).unwrap();
        }
    }
    writeln!(src, "];").unwrap();
    let mut r = Lcg(0x5EED_1234);
    let n = 72;
    writeln!(src, "pub const N_STARS: usize = {n};").unwrap();
    writeln!(src, "{SEC}\npub static STARS: [[i16; 4]; N_STARS] = [").unwrap();
    for _ in 0..n {
        let x = r.range(-1400, 1400);
        let y = r.range(-1000, 1000);
        let z = r.range(64, 4096);
        let tint = r.range(0, 3);
        writeln!(src, "    [{x}, {y}, {z}, {tint}],").unwrap();
    }
    writeln!(src, "];").unwrap();
}

// -------------------------------------------------------------------
// Audio: synthesized instruments, an SPU ADPCM encoder written from the
// documented block format, and the jingle as a frame-timed event list.
// -------------------------------------------------------------------

/// Prediction filter coefficients of the SPU ADPCM format (/64).
const POS: [i32; 4] = [0, 60, 115, 98];
const NEG: [i32; 4] = [0, 0, -52, -55];

/// Encode one 28-sample block: try every filter (0-3) and shift (0-12)
/// against the documented decoder and keep the closest result.
fn encode_block(x: &[i32], hist: &mut (i32, i32), flags: u8) -> [u8; 16] {
    let mut best: Option<(i64, u8, u8, [i8; 28], (i32, i32))> = None;
    for f in 0..4usize {
        for sh in 0..=12u32 {
            let (mut h1, mut h2) = *hist;
            let mut err = 0i64;
            let mut q = [0i8; 28];
            for i in 0..28 {
                let pred = (h1 * POS[f] + h2 * NEG[f] + 32) >> 6;
                let r = (x[i] - pred) as f64 * (1u32 << sh) as f64 / 4096.0;
                let qi = (r.round() as i32).clamp(-8, 7);
                let s = (((qi << 12) >> sh) + pred).clamp(-0x8000, 0x7FFF);
                let e = (x[i] - s) as i64;
                err += e * e;
                q[i] = qi as i8;
                h2 = h1;
                h1 = s;
            }
            if best.as_ref().is_none_or(|b| err < b.0) {
                best = Some((err, f as u8, sh as u8, q, (h1, h2)));
            }
        }
    }
    let (_, f, sh, q, h) = best.unwrap();
    *hist = h;
    let mut blk = [0u8; 16];
    blk[0] = (f << 4) | sh;
    blk[1] = flags;
    for i in 0..14 {
        blk[2 + i] = (q[2 * i] as u8 & 0xF) | ((q[2 * i + 1] as u8 & 0xF) << 4);
    }
    blk
}

/// One-shot sample: loop-start flag on the first block, loop-end
/// (without repeat) on a trailing silent block, which ends the voice.
fn encode_oneshot(s: &[f64]) -> Vec<u8> {
    let mut x: Vec<i32> = s
        .iter()
        .map(|v| (v.round() as i32).clamp(-0x8000, 0x7FFF))
        .collect();
    while x.len() % 28 != 0 {
        x.push(0);
    }
    x.extend([0; 28]);
    let n = x.len() / 28;
    let mut h = (0, 0);
    let mut out = Vec::new();
    for b in 0..n {
        let flags = if b == 0 {
            0x04
        } else if b == n - 1 {
            0x01
        } else {
            0
        };
        out.extend(encode_block(&x[b * 28..b * 28 + 28], &mut h, flags));
    }
    out
}

/// Looping sample: re-encoded until the first block is predicted from
/// the history the decoder actually has when it wraps around.
fn encode_loop(s: &[f64]) -> Vec<u8> {
    let x: Vec<i32> = s
        .iter()
        .map(|v| (v.round() as i32).clamp(-0x8000, 0x7FFF))
        .collect();
    assert!(x.len() % 28 == 0);
    let n = x.len() / 28;
    let mut h = (0, 0);
    let mut out = Vec::new();
    for _ in 0..4 {
        out.clear();
        for b in 0..n {
            let flags = if b == 0 {
                0x06
            } else if b == n - 1 {
                0x03
            } else {
                0x02
            };
            out.extend(encode_block(&x[b * 28..b * 28 + 28], &mut h, flags));
        }
    }
    out
}

fn normalize(v: &mut [f64], peak: f64) {
    let m = v.iter().fold(0.0f64, |a, &b| a.max(b.abs()));
    for s in v.iter_mut() {
        *s *= peak / m;
    }
}

fn midi_hz(n: f64) -> f64 {
    440.0 * 2f64.powf((n - 69.0) / 12.0)
}

/// Plucked lead: a bright harmonic stack whose upper partials die first.
fn pluck(sr: f64, note: f64) -> Vec<f64> {
    let f = midi_hz(note);
    let len = (sr * 0.75) as usize;
    let mut v = vec![0.0; len];
    for (i, s) in v.iter_mut().enumerate() {
        let t = i as f64 / sr;
        let mut acc = 0.0;
        let mut n = 1.0;
        while n * f < sr * 0.45 && n <= 18.0 {
            let odd = if (n as i32) % 2 == 1 { 1.0 } else { 0.55 };
            acc += odd / f64::powf(n, 1.05)
                * (-t * (3.5 + 2.4 * (n - 1.0))).exp()
                * (2.0 * PI * n * f * t).sin();
            n += 1.0;
        }
        *s = acc * (t / 0.003).min(1.0) * (-t * 2.2).exp();
    }
    normalize(&mut v, 22000.0);
    v
}

/// Bell: inharmonic partials, each decaying faster than the last.
fn bell(sr: f64, note: f64) -> Vec<f64> {
    let f = midi_hz(note);
    let parts = [
        (1.0, 1.0, 1.6),
        (2.0, 0.42, 2.6),
        (2.76, 0.32, 3.6),
        (4.07, 0.2, 5.2),
        (5.43, 0.12, 7.0),
        (0.5, 0.12, 1.2),
    ];
    let len = (sr * 1.8) as usize;
    let mut v = vec![0.0; len];
    for (i, s) in v.iter_mut().enumerate() {
        let t = i as f64 / sr;
        let mut acc = 0.0;
        for &(r, a, d) in &parts {
            if r * f < sr * 0.45 {
                acc += a * (-t * d).exp() * (2.0 * PI * r * f * t).sin();
            }
        }
        *s = acc * (t / 0.0015).min(1.0);
    }
    normalize(&mut v, 22000.0);
    v
}

/// Bass: a round sine with a touch of second and third harmonic.
fn bass(sr: f64, note: f64) -> Vec<f64> {
    let f = midi_hz(note);
    let len = (sr * 2.2) as usize;
    let mut v = vec![0.0; len];
    for (i, s) in v.iter_mut().enumerate() {
        let t = i as f64 / sr;
        let w = 2.0 * PI * f * t;
        let raw = w.sin()
            + 0.32 * (2.0 * w).sin() * (-t * 3.0).exp()
            + 0.12 * (3.0 * w).sin() * (-t * 5.0).exp();
        *s = (raw * 1.3).tanh() * (t / 0.008).min(1.0) * (-t * 1.1).exp();
    }
    normalize(&mut v, 24000.0);
    v
}

/// Pad: one looping cycle of a soft, band-limited saw.
fn pad_cycle(len: usize) -> Vec<f64> {
    let mut v = vec![0.0; len];
    for (i, s) in v.iter_mut().enumerate() {
        let ph = i as f64 / len as f64;
        *s = (1..=10)
            .map(|n| (1.0 / f64::powf(n as f64, 1.35)) * (2.0 * PI * n as f64 * ph).sin())
            .sum();
    }
    normalize(&mut v, 18000.0);
    v
}

struct Inst {
    addr: u32, // SPU RAM byte address
    base_note: f64,
    base_pitch: f64, // pitch register value that plays base_note
    adsr1: u16,
    adsr2: u16,
}

impl Inst {
    fn pitch(&self, note: f64) -> u16 {
        let p = self.base_pitch * 2f64.powf((note - self.base_note) / 12.0);
        (p.round() as i64).clamp(1, 0x3FFF) as u16
    }
}

type Ev = (u32, u8, u8, u16, u16, u16, u16, u16, u16);

fn key_on(ev: &mut Vec<Ev>, frame: u32, voice: u8, inst: &Inst, note: f64, vol: f64, pan: f64) {
    let l = vol * ((1.0 - pan) / 2.0).sqrt();
    let r = vol * ((1.0 + pan) / 2.0).sqrt();
    let q = |v: f64| ((v * 0x3FFF as f64).round() as i32).clamp(0, 0x3FFF) as u16;
    ev.push((
        frame,
        voice,
        0,
        inst.pitch(note),
        q(l),
        q(r),
        (inst.addr / 8) as u16,
        inst.adsr1,
        inst.adsr2,
    ));
}

fn audio(src: &mut String) {
    const SPU_BASE: u32 = 0x1000;
    let mut ram = Vec::new();
    // Block 0: silence looping on itself (noise voice, parking address).
    let mut silent = [0u8; 16];
    silent[1] = 0x07;
    ram.extend(silent);
    let place = |data: Vec<u8>, ram: &mut Vec<u8>| -> u32 {
        let a = SPU_BASE + ram.len() as u32;
        ram.extend(data);
        a
    };
    let pad_len = 56; // one cycle: 44.1 kHz / 56 = 787.5 Hz at pitch 0x1000
    let pad_addr = place(encode_loop(&pad_cycle(pad_len)), &mut ram);
    let pluck_addr = place(encode_oneshot(&pluck(22050.0, 72.0)), &mut ram);
    let bell_addr = place(encode_oneshot(&bell(22050.0, 84.0)), &mut ram);
    let bass_addr = place(encode_oneshot(&bass(11025.0, 36.0)), &mut ram);
    while ram.len() % 64 != 0 {
        ram.push(0);
    }
    // ADSR: attack fastest linear / sustain level max (0x000F), sustain
    // held (linear increase, slowest), exponential release.
    let pad = Inst {
        addr: pad_addr,
        base_note: 79.0,
        base_pitch: 4096.0 * midi_hz(79.0) / (44100.0 / pad_len as f64),
        adsr1: (12 << 10) | 0x000F, // slow linear swell
        adsr2: 0x1F00 | 0x20 | 15,
    };
    let pluck = Inst {
        addr: pluck_addr,
        base_note: 72.0,
        base_pitch: 2048.0,
        adsr1: 0x000F,
        adsr2: 0x1F00 | 0x20 | 11,
    };
    let bell = Inst {
        addr: bell_addr,
        base_note: 84.0,
        base_pitch: 2048.0,
        adsr1: 0x000F,
        adsr2: 0x1F00 | 0x20 | 13,
    };
    let bass = Inst {
        addr: bass_addr,
        base_note: 36.0,
        base_pitch: 1024.0,
        adsr1: 0x000F,
        adsr2: 0x1F00 | 0x20 | 12,
    };

    // Events: (frame, voice, op, pitch, volL, volR, addr/8, adsr1, adsr2)
    // op 0 = key on, 1 = key off, 2 = key on in noise mode.
    let mut ev: Vec<Ev> = Vec::new();
    let step = 6u32; // 16th notes at 150 BPM, in 60 Hz frames
    // Bars 1-2 while the logo flies in: IV - V arpeggio, dotted echo.
    let arp = [
        53, 57, 60, 64, 65, 69, 72, 76, 55, 59, 62, 67, 71, 74, 79, 83,
    ];
    for (i, &n) in arp.iter().enumerate() {
        let f = i as u32 * step;
        let vol = 0.30 + 0.20 * i as f64 / 15.0;
        let pan = if i % 2 == 0 { -0.3 } else { 0.3 };
        key_on(&mut ev, f, 0, &pluck, n as f64, vol, pan);
        key_on(&mut ev, f + 9, 1, &pluck, n as f64, vol * 0.33, -pan);
    }
    key_on(&mut ev, 0, 2, &bass, 41.0, 0.55, 0.0);
    key_on(&mut ev, 48, 2, &bass, 43.0, 0.55, 0.0);
    // A soft noise whoosh while it travels.
    let noise_adsr1 = (15 << 10) | (3 << 8) | 0x000F;
    ev.push((
        4,
        19,
        2,
        0x1000,
        0x0260,
        0x0260,
        (SPU_BASE / 8) as u16,
        noise_adsr1,
        0x1F00 | 0x20 | 10,
    ));
    ev.push((92, 19, 1, 0, 0, 0, 0, 0, 0));
    // Landing: C major add9 pad in detuned pairs, bass, bells.
    let land = 96;
    key_on(&mut ev, land, 2, &bass, 36.0, 0.62, 0.0);
    for (i, &n) in [60.0, 64.0, 67.0, 74.0].iter().enumerate() {
        let pan = -0.5 + i as f64 / 3.0;
        key_on(&mut ev, land, 3 + 2 * i as u8, &pad, n - 0.06, 0.095, pan);
        key_on(&mut ev, land, 4 + 2 * i as u8, &pad, n + 0.06, 0.095, -pan);
    }
    let mut bell_v = 0u8;
    let mut echo_v = 0u8;
    let mut ring = |ev: &mut Vec<Ev>, f: u32, n: f64, vol: f64, pan: f64| {
        key_on(ev, f, 11 + bell_v, &bell, n, vol, pan);
        bell_v = (bell_v + 1) % 5;
        key_on(ev, f + 12, 16 + echo_v, &bell, n, vol * 0.3, -pan);
        echo_v = (echo_v + 1) % 3;
    };
    ring(&mut ev, land, 84.0, 0.42, 0.0);
    ring(&mut ev, land, 79.0, 0.26, -0.2);
    // Sparkles with the light sweep, then a last soft chime.
    for (i, &(f, n)) in [
        (114, 88.0),
        (120, 91.0),
        (126, 95.0),
        (132, 98.0),
        (144, 96.0),
    ]
    .iter()
    .enumerate()
    {
        ring(
            &mut ev,
            f,
            n,
            0.24 - 0.025 * i as f64,
            if i % 2 == 0 { 0.35 } else { -0.35 },
        );
    }
    ring(&mut ev, 186, 91.0, 0.14, 0.0);
    ring(&mut ev, 186, 84.0, 0.16, 0.0);
    // Release pad and bass under the fade-out.
    for v in 2..11u8 {
        ev.push((232, v, 1, 0, 0, 0, 0, 0, 0));
    }
    ev.sort_by_key(|e| e.0);

    let words: Vec<u32> = ram
        .chunks(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    writeln!(src, "pub const SPU_DATA_ADDR: u32 = 0x{SPU_BASE:X};").unwrap();
    writeln!(src, "pub const SPU_SILENT: u16 = 0x{:X};", SPU_BASE / 8).unwrap();
    writeln!(
        src,
        "{SEC}\npub static SPU_DATA: [u32; {}] = [",
        words.len()
    )
    .unwrap();
    for c in words.chunks(8) {
        let line: Vec<String> = c.iter().map(|w| format!("0x{w:08X}")).collect();
        writeln!(src, "    {},", line.join(", ")).unwrap();
    }
    writeln!(src, "];").unwrap();
    writeln!(src, "{SEC}\npub static EVENTS: [Event; {}] = [", ev.len()).unwrap();
    for e in &ev {
        writeln!(
            src,
            "    Event {{ frame: {}, voice: {}, op: {}, pitch: 0x{:04X}, vol: [0x{:04X}, 0x{:04X}], addr: 0x{:04X}, adsr: [0x{:04X}, 0x{:04X}] }},",
            e.0, e.1, e.2, e.3, e.4, e.5, e.6, e.7, e.8
        )
        .unwrap();
    }
    writeln!(src, "];").unwrap();
}
