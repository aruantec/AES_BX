//! The start-up intro: a real-time 3D "AES-PSX" logo and a short jingle,
//! about 4.6 seconds, then back to the boot code.
//!
//! The logo and the "AES OXIDE" tagline under it are extruded
//! block-letter meshes (generated at build time by `gen.rs`; the tagline
//! one mesh per letter, each turning in on its own axis), transformed by
//! the GTE (RTPT), back-face culled (NCLIP),
//! depth-sorted into an ordering table (AVSZ4), lit per vertex (NCCS with
//! three lights) and drawn as Gouraud quads by DMA2 in linked-list mode.
//! Timing comes from HBlanks counted by root counter 1 and VBlanks polled
//! in I_STAT — no interrupts are used. Everything runs from ROM; working
//! buffers live in user RAM, which the disc loader reuses afterwards.

mod gpu;
mod gte;
mod spu;

use crate::hw::{r32, w32};
use gpu::{Packets, gp0, gp1, rgb, xy};

/// One logo face: four vertex indices (cyclic order; a triangle repeats
/// its last vertex), the unit normal, the face kind (0 front, 1 side,
/// 2 back) and four base colours with the GPU command in the top byte.
#[repr(C)]
pub struct Face {
    pub v: [u16; 4],
    pub nxy: u32,
    pub nz: u16,
    pub kind: u16,
    pub c: [u32; 4],
}

mod data {
    use super::Face;
    use super::spu::Event;
    include!(concat!(env!("OUT_DIR"), "/intro_data.rs"));
}

use data::{
    FACES, N_FACES, N_STARS, N_VERTS, SIN, STARS, TAG_FACES, TAG_LETTERS, TAG_N_FACES, TAG_N_VERTS,
    TAG_VERTS, VERTS,
};

// Work RAM (user area, free until the disc's executable is loaded).
const WORK: u32 = 0x8010_0000;
const OT_LEN: usize = 2048;
const OT: [u32; 2] = [WORK, WORK + 0x2000];
const PKT: [u32; 2] = [WORK + 0x4_0000, WORK + 0x4_C000];
const PKT_SIZE: u32 = 0xC000;
const SXY: u32 = WORK + 0x1_0000;
const SZ: u32 = WORK + 0x1_1000;
const MESH_V: u32 = WORK + 0x1_2000;
const MESH_F: u32 = WORK + 0x1_3000;
const STAR_RAM: u32 = WORK + 0x1_1800;
const STAGING: u32 = WORK + 0x1_8000; // SPU samples, ~46 KiB
const TAG_V: u32 = WORK + 0x3_0000;
const TAG_F: u32 = WORK + 0x3_1000;

const _: () = assert!(N_VERTS * 8 <= 0x1000 && N_VERTS * 4 <= 0x800);
const _: () = assert!(N_STARS * core::mem::size_of::<Star>() <= 0x800);
const _: () = assert!(N_FACES * core::mem::size_of::<Face>() <= 0x5000);
const _: () = assert!(core::mem::size_of::<Face>() == 32);
const _: () = assert!(STAGING + data::SPU_DATA.len() as u32 * 4 <= TAG_V);
const _: () = assert!(TAG_N_VERTS * 8 <= 0x1000);
const _: () = assert!(TAG_N_FACES * core::mem::size_of::<Face>() <= 0x5000);

// Screen and timeline (in 60 Hz frames).
const W: i32 = 320;
const H: i32 = 240;
const CX: i32 = 160;
const CY: i32 = 100;
const FOCAL: u32 = 300;
const LAND: i32 = 100;
const FADE_IN: i32 = 20;
const FADE_OUT: i32 = 246;
const END: i32 = 278;

/// Draw mode: additive semi-transparency, dithering on, drawing to the
/// displayed area allowed.
const E1_BASE: u32 = 0xE100_0000 | 0x600 | 1 << 5;

/// The tagline's size relative to the logo (4.12): its letters are
/// modelled at the logo's scale and shrunk by the transform.
const TAG_K: i32 = 1390;
/// Where the tagline sits below the resting logo, in camera space.
const TAG_TY: i32 = 166;
/// The tagline leans back a little (1/1024 turns) so its top bevels
/// catch the light.
const TAG_TILT: i32 = -40;
/// The resting logo's distance.
const REST_Z: i32 = 600;

/// Signed division with the CPU's DIV instruction directly: no
/// divide-by-zero panic path (that code lives in the RAM kernel, which
/// ROM code can't reach with a plain call). Callers never pass 0.
#[inline(always)]
fn div(a: i32, b: i32) -> i32 {
    let q: i32;
    unsafe {
        // div $8, $9 ; mflo $8 (encoded: no COP-free mnemonic forms)
        core::arch::asm!(".word 0x0109001A", ".word 0x00004012", "nop", "nop",
            inlateout("$8") a => q, in("$9") b, options(nomem, nostack, pure));
    }
    q
}

/// Word copy that never turns into a memcpy call.
#[unsafe(link_section = ".rom_text.intro")]
fn copy_words(src: *const u32, dst: *mut u32, n: usize) {
    for i in 0..n {
        unsafe { core::ptr::write_volatile(dst.add(i), core::ptr::read_volatile(src.add(i))) };
    }
}

/// Scale a 0xBBGGRR colour by k/256.
#[inline(always)]
fn scale(c: u32, k: u32) -> u32 {
    rgb(
        (c & 0xFF) * k >> 8,
        (c >> 8 & 0xFF) * k >> 8,
        (c >> 16 & 0xFF) * k >> 8,
    )
}

#[inline(always)]
fn sin(a: i32) -> i32 {
    SIN[(a & 1023) as usize] as i32
}

#[inline(always)]
fn cos(a: i32) -> i32 {
    SIN[((a + 256) & 1023) as usize] as i32
}

#[unsafe(link_section = ".rom_text.intro")]
fn mat_mul(a: &[i32; 9], b: &[i32; 9]) -> [i32; 9] {
    // Built as a literal: a zero-initialised array would become a call
    // to the RAM kernel's memset.
    let e = |i: usize, j: usize| {
        (a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j]) >> 12
    };
    [
        e(0, 0),
        e(0, 1),
        e(0, 2),
        e(1, 0),
        e(1, 1),
        e(1, 2),
        e(2, 0),
        e(2, 1),
        e(2, 2),
    ]
}

/// Rotation Ry(yaw) * Rx(pitch) * Rz(roll), angles in 1/1024 turns.
#[unsafe(link_section = ".rom_text.intro")]
fn rotation(yaw: i32, pitch: i32, roll: i32) -> [i32; 9] {
    let (sy, cy) = (sin(yaw), cos(yaw));
    let (sp, cp) = (sin(pitch), cos(pitch));
    let (sr, cr) = (sin(roll), cos(roll));
    let ry = [cy, 0, sy, 0, 4096, 0, -sy, 0, cy];
    let rx = [4096, 0, 0, 0, cp, -sp, 0, sp, cp];
    let rz = [cr, -sr, 0, sr, cr, 0, 0, 0, 4096];
    mat_mul(&mat_mul(&ry, &rx), &rz)
}

/// Lights in camera space (unit vectors toward the light, 1.3.12): a
/// warm key from the upper left, a cool fill from the lower right and a
/// rim light from above and behind.
const LIGHTS: [i32; 9] = [-1843, -2253, -2867, 2867, 1229, -2662, 0, -3482, 2171];
/// Light colours: column j = colour of light j (rows R, G, B).
const LIGHT_COL: [i32; 9] = [4096, 1024, 2048, 3932, 1434, 2150, 3686, 2458, 2970];
const AMBIENT: [i32; 3] = [737, 737, 983];

/// 0..4096 ease-out cubic.
#[inline(always)]
fn ease_out(u: i32) -> i32 {
    let v = 4096 - u.clamp(0, 4096);
    4096 - ((((v * v) >> 12) * v) >> 12)
}

/// 0..256 progress of `f` through [start, start + len).
#[inline(always)]
fn ramp(f: i32, start: i32, len: i32) -> i32 {
    ((f - start) * 256 / len).clamp(0, 256)
}

struct Star {
    x: i32,
    y: i32,
    z: i32, // * 16
    tint: u32,
}

/// The current moment: frame number, time and step in 1/16 frames.
struct Moment {
    f: i32,
    t16: i32,
    dt16: i32,
}

#[unsafe(link_section = ".rom_text.intro")]
pub fn play() {
    let sr = gte::enable();
    // Keep the video standard the boot code selected (GPUSTAT.20).
    let pal = gpu::status() & (1 << 20) != 0;
    // HBlanks per 1/60 s (the timeline is in 60 Hz frames either way).
    let lines: i32 = if pal { 260 } else { 263 };
    let dpcr = r32(gpu::DPCR);
    w32(gpu::DPCR, dpcr | 0x0808_0800); // DMA2, DMA4, DMA6 enabled
    let t1_mode = r32(gpu::T1_MODE);
    w32(gpu::T1_MODE, 0x0100); // root counter 1: HBlank clock, free run
    w32(gpu::I_MASK, 0);

    init_gpu(pal);
    let saved = spu::init(STAGING as *mut u32);
    gte::init(CX, CY, FOCAL, 256);
    copy_words(VERTS.as_ptr().cast(), MESH_V as *mut u32, N_VERTS * 2);
    copy_words(FACES.as_ptr().cast(), MESH_F as *mut u32, N_FACES * 8);
    copy_words(
        TAG_VERTS.as_ptr().cast(),
        TAG_V as *mut u32,
        TAG_N_VERTS * 2,
    );
    copy_words(
        TAG_FACES.as_ptr().cast(),
        TAG_F as *mut u32,
        TAG_N_FACES * 8,
    );
    let stars = unsafe { &mut *(STAR_RAM as *mut [Star; N_STARS]) };
    for (s, seed) in stars.iter_mut().zip(STARS.iter()) {
        s.x = seed[0] as i32;
        s.y = seed[1] as i32;
        s.z = (seed[2] as i32) << 4;
        s.tint = seed[3] as u32;
    }

    let mut player = spu::Player::new();
    let mut cur = 0usize;
    let mut frames_drawn = 0u32;
    let mut hbl: i32 = 0;
    let mut last = gpu::hblank_counter();
    let mut prev16 = 0;
    loop {
        let now = gpu::hblank_counter();
        hbl += (now.wrapping_sub(last) & 0xFFFF) as i32;
        last = now;
        let t16 = div(hbl * 16, lines);
        let m = Moment {
            f: t16 >> 4,
            t16,
            dt16: t16 - prev16,
        };
        prev16 = t16;
        if m.f >= END {
            break;
        }
        let master = 256 - ramp(m.f, FADE_OUT, END - 4 - FADE_OUT);
        player.tick(m.f as u32, master as u32);
        build(cur, &m, stars);
        gpu::draw_done();
        gpu::vsync();
        if frames_drawn > 0 {
            gp1(0x0500_0000 | ((cur as u32 ^ 1) * 240) << 10);
            gp1(0x0300_0000); // display on
        }
        let y0 = cur as u32 * 240;
        gp0(0xE300_0000 | y0 << 10);
        gp0(0xE400_0000 | (W as u32 - 1) | (y0 + H as u32 - 1) << 10);
        gp0(0xE500_0000 | y0 << 11);
        gpu::draw_ot(OT[cur] as *mut u32, OT_LEN as u32);
        frames_drawn += 1;
        cur ^= 1;
    }

    // Leave the hardware quiet: display off and black, no DMA requests,
    // voices off, counters / interrupt flags / SR as the boot code had.
    gpu::draw_done();
    gpu::vsync();
    gp1(0x0300_0001);
    gpu::fill(0, 0, 320, 480, 0);
    gpu::wait_idle();
    gp0(0xE600_0000);
    gp1(0x0400_0000);
    spu::shutdown(&saved);
    w32(gpu::T1_MODE, t1_mode & 0x03FF);
    w32(gpu::DPCR, dpcr);
    w32(gpu::I_MASK, 0);
    w32(gpu::I_STAT, 0);
    gte::restore_sr(sr);
}

#[unsafe(link_section = ".rom_text.intro")]
fn init_gpu(pal: bool) {
    gp1(0x0000_0000); // reset
    gp1(0x0100_0000); // reset command buffer
    gp1(0x0200_0000); // acknowledge GPU IRQ
    gp1(0x0300_0001); // display off until the first frame is ready
    gp1(0x0400_0000);
    gp1(0x0500_0000);
    gp1(0x0600_0000 | 0x260 | (0x260 + 320 * 8) << 12);
    let y1 = if pal { 0x2B } else { 0x10 };
    gp1(0x0700_0000 | y1 | (y1 + 240) << 10);
    gp1(0x0800_0001 | (pal as u32) << 3); // 320x240, 15-bit, progressive
    gp0(E1_BASE);
    gp0(0xE200_0000);
    gp0(0xE300_0000);
    gp0(0xE400_0000 | 1023 | 511 << 10);
    gp0(0xE500_0000);
    gp0(0xE600_0000);
    gpu::fill(0, 0, 320, 480, 0);
    gp1(0x0400_0002); // DMA: CPU -> GP0
}

// Additive light reflected off the floor. All geometry is submitted
// through the same GPU ordering table as the GTE meshes.
#[unsafe(link_section = ".rom_text.intro")]
fn halo(pk: &mut Packets, z: usize, x: i32, y: i32, rx: i32, ry: i32, c: u32) {
    let pt = |a| xy(x + (cos(a) * rx >> 12), y + (sin(a) * ry >> 12));
    let mut a = 0;
    while a < 1024 {
        pk.tri(z, 0x32, [c, 0, 0], [xy(x, y), pt(a), pt(a + 128)]);
        a += 128;
    }
}

#[unsafe(link_section = ".rom_text.intro")]
fn spark(pk: &mut Packets, z: usize, x: i32, y: i32, k: u32) {
    halo(pk, z, x, y, 43, 22, scale(rgb(18, 68, 124), k));
    halo(pk, z, x, y, 11, 10, scale(rgb(99, 210, 255), k));
    halo(pk, z, x, y, 34, 2, scale(rgb(130, 210, 255), k));
    halo(pk, z, x, y, 2, 16, scale(rgb(255, 230, 184), k));
    halo(pk, z, x, y, 4, 4, scale(rgb(255, 255, 255), k));
}

#[unsafe(link_section = ".rom_text.intro")]
fn stage(pk: &mut Packets, z: usize, m: &Moment, k: u32) {
    let f = m.f;
    let cool = rgb(52, 163, 255);
    let warm = rgb(255, 116, 44);
    let landing = ramp(f, 65, 35) as u32 * k >> 8;
    if landing > 0 {
        // Streaks below the two halves of the metal lettering.
        for i in 0..14 {
            let x = 36 + i * 19;
            let col = if i < 7 { cool } else { warm };
            halo(
                pk,
                z,
                x,
                133,
                16,
                23 + (i * 19 % 33),
                scale(col, landing * (17 + (i as u32 * 7 % 25)) >> 8),
            );
        }
        halo(pk, z, 160, 130, 178, 4, scale(rgb(54, 88, 124), landing));
        halo(pk, z, 160, 130, 187, 1, scale(rgb(130, 175, 223), landing));
    }
    if f >= 103 {
        return;
    }
    let power = k * (256 - ramp(f, 63, 40)) as u32 >> 8;
    let a = m.t16 * 7 / 4;
    let travel = ramp(f, 7, 67);
    let radius = sin(travel * 2) * 105 >> 12;
    let point = |i: i32| {
        let p = a - i * 17;
        let x = CX + (radius * sin(p) >> 12);
        let y = CY + 6 + ((radius * cos(p) >> 12) * 3 >> 3);
        (x, y)
    };
    let (x, y) = point(0);
    spark(pk, z, x, y, power);
    halo(pk, z, x, 148, 8, 36, scale(rgb(46, 125, 179), power));
    for i in 0..17 {
        let (u, v) = point(i);
        let (r, t) = point(i + 1);
        let c = scale(rgb(159, 222, 255), power * (17 - i) as u32 / 18);
        pk.line(z, 0x52, c, xy(u, v), scale(c, 215), xy(r, t));
        pk.quad(
            z,
            0x3a,
            [scale(c, 100), scale(c, 100), 0, 0],
            [xy(u, v), xy(r, t), xy(u, v + 5), xy(r, t + 5)],
        );
    }
    // A camera travelling along +Z through two lines of asymmetric
    // cut prisms. The reflected faces extend down from the waterline.
    for i in 0..14 {
        let row = i >> 1;
        let sign = if i & 1 == 0 { -1 } else { 1 };
        let depth = 182 + row * 97 - travel * 2;
        if depth < 70 {
            continue;
        }
        let rise = ramp(f, 10 + row * 3, 24);
        if rise == 0 {
            continue;
        }
        let x = CX + sign * div(21900 + row * 620, depth);
        if !(-55..375).contains(&x) {
            continue;
        }
        let y = 110 + div(7900, depth);
        let h = div((15400 + (i * 31 % 13) * 890) * rise, depth * 256);
        let w = div(2400, depth).max(3);
        let col = if (i + row) % 3 == 0 { warm } else { cool };
        let c = scale(col, power);
        let edge = scale(rgb(212, 240, 255), power);
        let l = xy(x - w, y);
        let r = xy(x + w, y);
        let u = xy(x + w * 2, y - h);
        let v = xy(x, y - h * 3 / 4);
        let q = xy(x + w, y - h / 2);
        halo(pk, z, x, y, w * 4, 5, scale(edge, 170));
        halo(pk, z, x, y, w * 3, h, scale(c, 49));
        pk.line(z, 0x52, edge, l, scale(edge, 132), v);
        pk.line(z, 0x52, edge, v, c, u);
        pk.line(z, 0x52, scale(c, 132), r, edge, u);
        pk.tri(z, 0x32, [scale(c, 153), scale(c, 44), edge], [l, q, v]);
        pk.tri(z, 0x30, [c, edge, scale(c, 56)], [v, u, q]);
        pk.quad(
            z,
            0x38,
            [scale(c, 70), scale(c, 18), c, scale(c, 38)],
            [v, u, l, r],
        );
        pk.quad(
            z,
            0x3a,
            [scale(c, 98), scale(c, 54), 0, 0],
            [l, r, xy(x - w * 2, y + h), xy(x + w, y + h)],
        );
    }
    let rad = 18 + f * 3;
    let ring = |a| xy(CX + (cos(a) * rad >> 12), 148 + (sin(a) * rad >> 15));
    let mut a = 0;
    while a < 1024 {
        pk.line(
            z,
            0x52,
            scale(cool, power >> 1),
            ring(a),
            scale(cool, power >> 2),
            ring(a + 32),
        );
        a += 32;
    }
    halo(pk, z, 160, 148, 215, 2, scale(rgb(65, 118, 176), power));
}

/// Build one frame's ordering table and packets. Within one OT entry
/// the packet added last is drawn first.
#[unsafe(link_section = ".rom_text.intro")]
fn build(buf: usize, m: &Moment, stars: &mut [Star; N_STARS]) {
    let ot = OT[buf] as *mut u32;
    gpu::clear_ot(ot, OT_LEN as u32);
    let mut pk = Packets {
        p: PKT[buf] as *mut u32,
        ot,
    };
    let f = m.f;
    let back = OT_LEN - 1;

    // Approach: 0..4096 over the fly-in, eased out.
    let e = ease_out((m.t16 - 50 * 16) * 4096 / ((LAND - 50) * 16));
    let away = 4096 - e;
    // Global brightness 0..256 for the fades: every colour (and the GTE
    // light colours) is scaled, a true multiplicative fade.
    let k = if f < FADE_IN {
        ramp(f, 0, FADE_IN)
    } else {
        256 - ramp(f, FADE_OUT, END - 4 - FADE_OUT)
    } as u32;
    let k = k * k >> 8; // perceptually smoother

    // --- Backmost entry: draw mode + mask set, sky, glow, stars, then
    // mask set off again so the logo's pixels stay unmasked. ---
    let w = pk.add(back, 1);
    unsafe { *w = 0xE600_0000 };
    stage(&mut pk, back, m, k);
    draw_stars(&mut pk, back, m, stars, away, k >> 1);
    let pulse = if f < LAND - 4 {
        0
    } else {
        256 - ramp(f, LAND - 4, 30)
    };
    let g = (95 * e >> 12) + pulse * 2;
    let g = g as u32 * k >> 8;
    let gc = rgb(18 * g >> 8, 34 * g >> 8, 80 * g >> 8);
    let mut a = 0;
    while a < 1024 {
        let p0 = xy(CX + (cos(a) * 170 >> 12), CY + 4 + (sin(a) * 70 >> 12));
        let p1 = xy(
            CX + (cos(a + 64) * 170 >> 12),
            CY + 4 + (sin(a + 64) * 70 >> 12),
        );
        pk.tri(back, 0x32, [gc, 0, 0], [xy(CX, CY + 4), p0, p1]);
        a += 64;
    }
    let (top, mid, bot) = (
        scale(rgb(1, 2, 8), k),
        scale(rgb(9, 18, 38), k),
        scale(rgb(0, 1, 7), k),
    );
    pk.quad(
        back,
        0x38,
        [mid, mid, bot, bot],
        [xy(0, 110), xy(W, 110), xy(0, H), xy(W, H)],
    );
    pk.quad(
        back,
        0x38,
        [top, top, mid, mid],
        [xy(0, 0), xy(W, 0), xy(0, 110), xy(W, 110)],
    );
    pk.put2(back, E1_BASE, 0xE600_0001);

    // --- The logo. ---
    let ph = m.t16 * 23 >> 6;
    let yaw = -(away * 292 >> 12) + ((sin(ph) * 12 >> 12) * e >> 12);
    let pitch = -(away * 160 >> 12) + ((sin(ph * 3 / 4 + 200) * 12 >> 12) * e >> 12);
    let roll = away * 96 >> 12;
    let rot = rotation(yaw, pitch, roll);
    // Ease the apparent size (1/z), not z, so it grows steadily.
    let size = 245 + (e * (4096 - 245) >> 12); // 4096 = resting size
    let tz = div(REST_Z * 4096, size);
    let ty = div(away * tz, 40960);
    gte::set_transform(&rot, 0, ty, tz);
    let llm = mat_mul(&LIGHTS, &rot);
    let lc = LIGHT_COL.map(|c| c * k as i32 >> 8);
    let amb = AMBIENT.map(|c| c * k as i32 >> 8);
    gte::set_lights(&llm, &lc, amb);
    if f >= 52 {
        draw_mesh(&mut pk, MESH_V, N_VERTS, MESH_F, N_FACES);
    }

    // --- Light sweeps, drawn only where the mask bit is clear (the
    // logo). ---
    let w = pk.add(1, 1);
    unsafe { *w = 0xE600_0000 };
    glint(&mut pk, f, 106, 48, 160 * k >> 8);
    glint(&mut pk, f, 198, 40, 90 * k >> 8);
    let w = pk.add(1, 1);
    unsafe { *w = 0xE600_0002 };

    // --- Tagline and divider. ---
    tagline(&mut pk, f, ph, k);
    if (113..=144).contains(&f) {
        let x = -38 + div((f - 106) * 440, 48);
        spark(&mut pk, 0, x, CY - 19, k * 3 / 5);
    }
    let hw = (ramp(f, 110, 30) * 145) >> 8;
    if hw > 0 {
        let c = scale(rgb(60, 100, 160), k);
        let y = CY + 30;
        pk.line(0, 0x52, 0, xy(CX - hw, y), c, xy(CX, y));
        pk.line(0, 0x52, c, xy(CX, y), 0, xy(CX + hw, y));
    }
    debug_assert!(pk.p as u32 - PKT[buf] <= PKT_SIZE);
}

/// Transform a mesh (`nv` vertices, a multiple of three, at `verts`;
/// `nf` faces at `faces`, indexing those vertices) with the GTE's
/// current transform and lights, and emit its visible faces.
#[unsafe(link_section = ".rom_text.intro")]
fn draw_mesh(pk: &mut Packets, verts: u32, nv: usize, faces: u32, nf: usize) {
    let verts = verts as *const [u32; 2];
    let sxy = SXY as *mut u32;
    let sz = SZ as *mut u32;
    unsafe {
        let mut i = 0;
        while i < nv {
            gte::rtpt(verts.add(i), sxy.add(i), sz.add(i));
            i += 3;
        }
        let faces = faces as *const Face;
        for i in 0..nf {
            let fc = &*faces.add(i);
            let (ia, ib, ic, id) = (
                fc.v[0] as usize,
                fc.v[1] as usize,
                fc.v[2] as usize,
                fc.v[3] as usize,
            );
            let (a, b, c, d) = (*sxy.add(ia), *sxy.add(ib), *sxy.add(ic), *sxy.add(id));
            if gte::nclip(a, b, c) <= 0 {
                continue;
            }
            let z = gte::avsz4(*sz.add(ia), *sz.add(ib), *sz.add(ic), *sz.add(id)) as usize;
            let z = z.clamp(2, OT_LEN - 2);
            let col = gte::light4(fc.nxy, fc.nz as i16 as u32, &fc.c);
            // Project each front facet onto the floor with a vertical
            // falloff. The back entry draws it under all lettering.
            if verts as u32 == MESH_V && fc.kind == 0 && (b >> 16) < 130 {
                let mirror =
                    |v: u32| xy(v as i16 as i32, 132 + ((128 - (v >> 16) as i32) * 3 >> 2));
                let tint = |v: u32, c: u32| scale(c, ((v >> 16).saturating_sub(78)).min(48));
                pk.quad(
                    OT_LEN - 2,
                    0x3A,
                    [
                        tint(a, col[0]),
                        tint(b, col[1]),
                        tint(d, col[3]),
                        tint(c, col[2]),
                    ],
                    [mirror(a), mirror(b), mirror(d), mirror(c)],
                );
            }
            let w = pk.add(z, 8);
            *w = col[0];
            *w.add(1) = a;
            *w.add(2) = col[1];
            *w.add(3) = b;
            *w.add(4) = col[3];
            *w.add(5) = d;
            *w.add(6) = col[2];
            *w.add(7) = c;
        }
    }
}

/// Starfield: streaks while the logo travels, slow drift afterwards.
#[unsafe(link_section = ".rom_text.intro")]
fn draw_stars(
    pk: &mut Packets,
    z: usize,
    m: &Moment,
    stars: &mut [Star; N_STARS],
    away: i32,
    k: u32,
) {
    let speed = 5 + (away * 150 >> 12); // depth units per frame
    for s in stars.iter_mut() {
        s.z -= speed * m.dt16;
        if s.z < 80 << 4 {
            s.z += 4000 << 4;
        }
        let zh = s.z >> 4;
        let zt = zh + speed * 5;
        let hx = CX + div(s.x * 256, zh);
        let hy = CY + div(s.y * 256, zh);
        if hx < -8 || hx > W + 8 || hy < -8 || hy > H + 8 {
            continue;
        }
        let tx = CX + div(s.x * 256, zt);
        let ty = CY + div(s.y * 256, zt);
        let b = ((4200 - zh) * 255 / 4096).clamp(0, 255) as u32 * k >> 8;
        let c = match s.tint {
            0 => rgb(b * 3 / 4, b * 3 / 4, b),
            1 => rgb(b, b, b),
            _ => rgb(b, b * 7 / 8, b * 5 / 8),
        };
        pk.line(z, 0x52, c, xy(hx, hy), 0, xy(tx, ty));
    }
}

/// A diagonal light band sweeping left to right across the logo.
#[unsafe(link_section = ".rom_text.intro")]
fn glint(pk: &mut Packets, f: i32, start: i32, len: i32, peak: u32) {
    if f < start || f >= start + len {
        return;
    }
    let c = -60 + div((f - start) * 440, len);
    let (y0, y1) = (CY - 34, CY + 34);
    let hw = 16;
    let p = rgb(peak, peak, peak * 7 / 8);
    let (t, b) = (c + 22, c - 22);
    pk.quad(
        1,
        0x3A,
        [0, p, 0, p],
        [xy(t - hw, y0), xy(t, y0), xy(b - hw, y1), xy(b, y1)],
    );
    pk.quad(
        1,
        0x3A,
        [p, 0, p, 0],
        [xy(t, y0), xy(t + hw, y0), xy(b, y1), xy(b + hw, y1)],
    );
}

/// `m * k` (4.12), built as a literal like `mat_mul`: `.map` over a
/// 9-word array compiles to a memcpy in the RAM kernel, which ROM code
/// can't call.
#[unsafe(link_section = ".rom_text.intro")]
fn scale_mat(m: &[i32; 9], k: i32) -> [i32; 9] {
    let e = |i: usize| m[i] * k >> 12;
    [e(0), e(1), e(2), e(3), e(4), e(5), e(6), e(7), e(8)]
}

/// `m * v` for a 4.12 matrix.
#[inline(always)]
fn mat_vec(m: &[i32; 9], v: [i32; 3]) -> [i32; 3] {
    let r = |i: usize| (m[i * 3] * v[0] + m[i * 3 + 1] * v[1] + m[i * 3 + 2] * v[2]) >> 12;
    [r(0), r(1), r(2)]
}

/// "AES OXIDE" in extruded 3D letters under the logo, lit like it: one
/// after another each letter turns in from edge-on and rises into place
/// while it brightens; the whole line then sways with the logo.
#[unsafe(link_section = ".rom_text.intro")]
fn tagline(pk: &mut Packets, f: i32, ph: i32, bright: u32) {
    let line = rotation(
        sin(ph) * 14 >> 12,
        TAG_TILT + (sin(ph * 3 / 4 + 200) * 8 >> 12),
        0,
    );
    for (i, l) in TAG_LETTERS.iter().enumerate() {
        let t = ramp(f, 120 + i as i32 * 4, 20);
        if t == 0 {
            continue;
        }
        let turn = 4096 - ease_out(t * 16);
        let rot = mat_mul(&line, &rotation(turn * 256 >> 12, 0, 0));
        let m = scale_mat(&rot, TAG_K);
        let off = mat_vec(&line, [l[4] as i32 * TAG_K >> 12, turn * 60 >> 12, 0]);
        gte::set_transform(&m, off[0], TAG_TY + off[1], REST_Z + off[2]);
        let kb = (t as u32 * bright >> 8) as i32;
        let lc = scale_mat(&LIGHT_COL, kb << 4);
        let amb = AMBIENT.map(|c| c * kb >> 8);
        gte::set_lights(&mat_mul(&LIGHTS, &rot), &lc, amb);
        let v = TAG_V + l[0] as u32 * 8;
        let fc = TAG_F + l[2] as u32 * core::mem::size_of::<Face>() as u32;
        draw_mesh(pk, v, l[1] as usize, fc, l[3] as usize);
    }
}
