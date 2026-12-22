//! Software scan conversion directly into alternating 640 by 480 YUYV buffers.
use super::{put16, put32};
const WIDTH: usize = 320;
const BLACK: u32 = 0x10801080;
const SKY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/sky"));
const MESH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mesh"));
const DUST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dust"));
const TYPE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/type"));
const LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/light"));
type Palette = [[u32; 256]; 7];

fn mix(a: u32, b: u32, t: u32) -> u32 {
    let pair = |a: u32, b: u32| {
        let mask = 0xff00ff;
        (((a & mask) * (256 - t) + (b & mask) * t) >> 8) & mask
    };
    (pair(a >> 8, b >> 8) << 8) | pair(a, b)
}

fn palette(light: u32) -> Palette {
    let mut p = [[0; 256]; 7];
    for (out, bytes) in p.iter_mut().flatten().zip(LIGHT.chunks_exact(4)) {
        *out = mix(BLACK, u32::from_be_bytes(bytes.try_into().unwrap()), light);
    }
    p
}

fn face(buf: &mut [u32], p: &Palette, bytes: &[u8], tick: i32) {
    let mut corners = [(0, 0); 4];
    let mut top = 480;
    let mut bottom = 0;
    for (dst, xy) in corners.iter_mut().zip(bytes.chunks_exact(4)) {
        let x = i16::from_be_bytes([xy[0], xy[1]]) as i32;
        let y = i16::from_be_bytes([xy[2], xy[3]]) as i32;
        *dst = (x, y);
        top = top.min(y);
        bottom = bottom.max(y);
    }
    if bottom <= top {
        return;
    }
    let ramp = &p[bytes[16] as usize];
    let accent = bytes[17] as i8 as i32;
    let height = bottom - top;
    let mut bounds = [(2560i32, 0i32); 480];
    for i in 0..4 {
        let (mut x, mut y) = corners[i];
        let (mut u, mut v) = corners[(i + 1) & 3];
        if y > v {
            core::mem::swap(&mut y, &mut v);
            core::mem::swap(&mut x, &mut u);
        }
        if y == v || v <= 0 || y >= 480 {
            continue;
        }
        let delta = ((u - x) << 12) / (v - y);
        let mut at = (x << 12) + delta / 2 + delta * (-y).max(0);
        for span in &mut bounds[y.max(0) as usize..v.min(480) as usize] {
            span.0 = span.0.min(at >> 10);
            span.1 = span.1.max(at >> 10);
            at += delta;
        }
    }
    for y in top.max(0)..bottom.min(480) {
        let (x0, x1) = bounds[y as usize];
        let a = x0.clamp(0, 2560) as usize;
        let b = x1.clamp(0, 2560) as usize;
        if a >= b {
            continue;
        }
        let line = &mut buf[y as usize * WIDTH..][..WIDTH];
        let slope = 145 * (bottom - y) / height;
        let reflection = (96 - ((y - 104) * 2 - (tick - 84) * 7).abs()).max(0);
        let shade = (65 + slope + accent + reflection).clamp(0, 255) as usize;
        let rim = p[4][(shade + 32).min(255)];
        let color = ramp[shade];
        let edge = (y - top).min(bottom - 1 - y);
        let fill = match edge {
            0 => rim,
            1 => ramp[shade / 2],
            _ => color,
        };
        // Clip the two fractional end pairs before blending a thin rim.
        // Interior stores stay on whole YUYV pairs.
        let l = a.div_ceil(8);
        let r = b / 8;
        if l >= r {
            run(line, a, b, rim, 256);
            continue;
        }
        for word in &mut line[l..r] {
            *word = fill;
        }
        run(line, a, l * 8, fill, 256);
        run(line, r * 8, b, fill, 256);
        run(line, a, a + 5, rim, 238);
        run(line, b - 5, b, rim, 178);
        if r - l > 4 {
            run(line, a + 5, a + 10, ramp[shade / 2], 120);
            run(line, b - 10, b - 5, ramp[(shade + 42).min(255)], 165);
        }
    }
}

fn spark(buf: &mut [u32], x: usize, y: usize, color: u32, power: u32) {
    if x < 4 || y < 4 || x >= 636 || y >= 476 || power < 10 {
        return;
    }
    let center = y * WIDTH + x / 2;
    let r = if power > 175 { 3 } else { 1 };
    for d in 0..=r {
        let n = d as usize;
        let f = power >> d;
        for i in [
            center - n,
            center + n,
            center - WIDTH * n,
            center + WIDTH * n,
        ] {
            buf[i] = mix(buf[i], color, f);
            if n == 0 {
                break;
            }
        }
    }
}

// One chroma sample per pair. Blend each luma independently to retain
// subpixel edges on the white and blue lettering.
fn run(line: &mut [u32], a: usize, b: usize, color: u32, alpha: u32) {
    for w in a / 8..b.div_ceil(8) {
        let x = w * 8;
        let part = |i: usize| (b.min(i + 4).saturating_sub(a.max(i))) as u32 * alpha / 4;
        let u = part(x);
        let v = part(x + 4);
        let base = line[w];
        line[w] = if u == v {
            mix(base, color, u)
        } else {
            (mix(base, color, u) & 0xff000000)
                | (mix(base, color, v) & 0x0000ff00)
                | (mix(base, color, (u + v) / 2) & 0x00ff00ff)
        };
    }
}

fn wordmark(buf: &mut [u32], p: &Palette, tick: i32) {
    for span in TYPE.chunks_exact(6) {
        let letter = span[0] as i32;
        let u = (tick - 77 - letter * 4).clamp(0, 26);
        if u == 0 {
            continue;
        }
        let rise = (26 - u) * (26 - u) / 40;
        let alpha = 256 - (26 - u).pow(2) * 256 / 676;
        let row = span[1] as i32;
        let y = (336 + row + rise) as usize;
        let a = u16::from_be_bytes([span[2], span[3]]) as usize;
        let b = u16::from_be_bytes([span[4], span[5]]) as usize;
        let shade = if row < 2 {
            255
        } else if row == 47 {
            55
        } else {
            245 - row * 4
        };
        let ramp = if letter < 3 { 5 } else { 6 };
        let shine = (190 - ((tick - 121) * 14 + 150 - a as i32 / 4 - row / 3).abs() * 3).max(0);
        let ink = mix(p[ramp][shade as usize], p[4][255], shine as u32);
        run(&mut buf[y * WIDTH..][..WIDTH], a, b, ink, alpha as u32);
    }
}

fn draw(tick: u32, back: bool, light: u32, error: bool) {
    let addr = if back { 0x00200000 } else { 0x00100000 };
    let frame =
        unsafe { core::slice::from_raw_parts_mut((0xc0000000u32 | addr) as *mut u32, WIDTH * 480) };
    let p = palette(light);
    for (out, src) in frame
        .chunks_exact_mut(WIDTH * 2)
        .zip(SKY.chunks_exact(WIDTH))
    {
        let (a, b) = out.split_at_mut(WIDTH);
        for ((hi, lo), &k) in a.iter_mut().zip(b).zip(src) {
            let color = p[3][k as usize];
            *hi = color;
            *lo = color;
        }
    }
    let i = tick as usize;
    if i < 180 {
        for dot in DUST[i * 288..][..288].chunks_exact(4) {
            let xy = u32::from_be_bytes(dot.try_into().unwrap());
            spark(
                frame,
                (xy >> 18) as usize,
                ((xy >> 8) & 1023) as usize,
                p[4][170],
                xy & 255,
            );
        }
    }
    for quad in MESH[i * 432..][..432].chunks_exact(18) {
        face(frame, &p, quad, tick as i32);
    }
    wordmark(frame, &p, tick as i32);
    if error {
        message(frame);
    }
    // Display the completed back buffer only.
    unsafe {
        core::arch::asm!("sync", options(nostack));
    }
    put32(0xcc00201c, addr);
    put32(0xcc002024, addr);
    put16(0xcc002000, 240 << 4);
    put16(0xcc002048, 0x2828);
    put16(0xcc002002, 1);
}

pub fn present(tick: u32, back: bool, light: u32) {
    draw(tick, back, light, false);
}
pub fn disc_error() {
    draw(190, false, 256, true);
}

// Five-bit rows for a small retry prompt. Use the same ink as the wordmark.
fn message(frame: &mut [u32]) {
    let text = b"DISC ERROR   A RETRY";
    for (n, c) in text.iter().enumerate() {
        let glyph = match c {
            b'D' => [30, 17, 17, 17, 17, 17, 30],
            b'I' => [31, 4, 4, 4, 4, 4, 31],
            b'S' => [15, 16, 16, 14, 1, 1, 30],
            b'C' => [15, 16, 16, 16, 16, 16, 15],
            b'E' => [31, 16, 16, 30, 16, 16, 31],
            b'R' => [30, 17, 17, 30, 20, 18, 17],
            b'O' => [14, 17, 17, 17, 17, 17, 14],
            b'A' => [14, 17, 17, 31, 17, 17, 17],
            b'T' => [31, 4, 4, 4, 4, 4, 4],
            b'Y' => [17, 17, 10, 4, 4, 4, 4],
            _ => continue,
        };
        let ink = if n < 10 { 0xe080e080 } else { 0xbca7bc55 };
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if bits & (16 >> col) != 0 {
                    let i = (418 + row * 2) * WIDTH + (WIDTH - 7 * text.len()) / 2 + 7 * n + col;
                    frame[i] = ink;
                    frame[i + WIDTH] = ink;
                }
            }
        }
    }
}
