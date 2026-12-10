//! Geometry Transformation Engine (coprocessor 2) access for the intro.
//! Register numbers and command words follow the public GTE register /
//! command descriptions. Two instructions separate every MTC2/CTC2 from
//! the command that consumes it, and MFC2 results get their load delay.

use core::arch::asm;

// Command words (the COP2 "imm25" field).
const RTPT: u32 = 0x0280030; // perspective transform, three vertices
const NCLIP: u32 = 0x1400006; // normal clipping (signed screen area)
const AVSZ4: u32 = 0x168002E; // average of four Z values * ZSF4
const NCCS: u32 = 0x108041B; // normal colour colour, single vector

macro_rules! cop2 {
    ($cmd:expr) => {
        asm!("nop", "nop", ".word {c}", "nop", c = const 0x4A00_0000 | $cmd, options(nomem, nostack))
    };
}

// MTC2 / CTC2 / MFC2 encoded by hand (the assembler has no COP2
// mnemonics for this CPU): the value passes through $t0 (r8).
const MTC2: u32 = 0x4880_0000 | 8 << 16;
const CTC2: u32 = 0x48C0_0000 | 8 << 16;
const MFC2: u32 = 0x4800_0000 | 8 << 16;

macro_rules! ctc2 {
    ($reg:literal, $v:expr) => {
        asm!(".word {w}", w = const CTC2 | $reg << 11, in("$8") $v, options(nomem, nostack))
    };
}

macro_rules! mtc2 {
    ($reg:literal, $v:expr) => {
        asm!(".word {w}", w = const MTC2 | $reg << 11, in("$8") $v, options(nomem, nostack))
    };
}

macro_rules! mfc2 {
    ($reg:literal) => {{
        let v: u32;
        asm!(".word {w}", "nop", w = const MFC2 | $reg << 11, out("$8") v, options(nomem, nostack));
        v
    }};
}

/// Enable coprocessor 2 in the status register; returns the old SR.
#[unsafe(link_section = ".rom_text.intro")]
pub fn enable() -> u32 {
    let sr: u32;
    unsafe {
        asm!("mfc0 $8, $12", "nop", out("$8") sr, options(nomem, nostack));
        // CU2 on, interrupts (IEc) off for the intro's polling loop.
        let new = (sr | 1 << 30) & !1;
        asm!("mtc0 $8, $12", "nop", "nop", in("$8") new, options(nomem, nostack));
    }
    sr
}

#[unsafe(link_section = ".rom_text.intro")]
pub fn restore_sr(sr: u32) {
    unsafe { asm!("mtc0 $8, $12", "nop", "nop", in("$8") sr, options(nomem, nostack)) }
}

/// Pack two 1.3.12 values into one GTE matrix register.
#[inline(always)]
fn pk(a: i32, b: i32) -> u32 {
    (a as u32 & 0xFFFF) | (b as u32) << 16
}

/// Fixed state: screen offset, projection distance, Z averaging scale.
#[unsafe(link_section = ".rom_text.intro")]
pub fn init(ofx: i32, ofy: i32, h: u32, zsf4: u32) {
    unsafe {
        ctc2!(24, (ofx << 16) as u32);
        ctc2!(25, (ofy << 16) as u32);
        ctc2!(26, h);
        ctc2!(27, 0u32); // no depth cueing
        ctc2!(28, 0u32);
        ctc2!(29, zsf4 * 4 / 3);
        ctc2!(30, zsf4);
        ctc2!(21, 0u32); // far colour
        ctc2!(22, 0u32);
        ctc2!(23, 0u32);
    }
}

/// Rotation matrix (row-major, 1.3.12) and translation.
#[unsafe(link_section = ".rom_text.intro")]
pub fn set_transform(m: &[i32; 9], tx: i32, ty: i32, tz: i32) {
    unsafe {
        ctc2!(0, pk(m[0], m[1]));
        ctc2!(1, pk(m[2], m[3]));
        ctc2!(2, pk(m[4], m[5]));
        ctc2!(3, pk(m[6], m[7]));
        ctc2!(4, m[8] as u32);
        ctc2!(5, tx as u32);
        ctc2!(6, ty as u32);
        ctc2!(7, tz as u32);
    }
}

/// Light direction matrix (rows = light vectors in model space), light
/// colour matrix (columns = light colours) and ambient (BK).
#[unsafe(link_section = ".rom_text.intro")]
pub fn set_lights(l: &[i32; 9], c: &[i32; 9], bk: [i32; 3]) {
    unsafe {
        ctc2!(8, pk(l[0], l[1]));
        ctc2!(9, pk(l[2], l[3]));
        ctc2!(10, pk(l[4], l[5]));
        ctc2!(11, pk(l[6], l[7]));
        ctc2!(12, l[8] as u32);
        ctc2!(13, bk[0] as u32);
        ctc2!(14, bk[1] as u32);
        ctc2!(15, bk[2] as u32);
        ctc2!(16, pk(c[0], c[1]));
        ctc2!(17, pk(c[2], c[3]));
        ctc2!(18, pk(c[4], c[5]));
        ctc2!(19, pk(c[6], c[7]));
        ctc2!(20, c[8] as u32);
    }
}

/// Perspective-transform three vertices (packed XY / Z words). Writes
/// the screen XY words and the screen Z values.
#[inline(always)]
pub unsafe fn rtpt(v: *const [u32; 2], sxy: *mut u32, sz: *mut u32) {
    unsafe {
        mtc2!(0, (*v)[0]);
        mtc2!(1, (*v)[1]);
        mtc2!(2, (*v.add(1))[0]);
        mtc2!(3, (*v.add(1))[1]);
        mtc2!(4, (*v.add(2))[0]);
        mtc2!(5, (*v.add(2))[1]);
        cop2!(RTPT);
        *sxy = mfc2!(12);
        *sxy.add(1) = mfc2!(13);
        *sxy.add(2) = mfc2!(14);
        *sz = mfc2!(17);
        *sz.add(1) = mfc2!(18);
        *sz.add(2) = mfc2!(19);
    }
}

/// Signed doubled screen area of a triangle (> 0 = facing the camera).
#[inline(always)]
pub fn nclip(a: u32, b: u32, c: u32) -> i32 {
    unsafe {
        mtc2!(12, a);
        mtc2!(13, b);
        mtc2!(14, c);
        cop2!(NCLIP);
        mfc2!(24) as i32
    }
}

/// Ordering-table depth of a quad: (z0+z1+z2+z3) * ZSF4 >> 12.
#[inline(always)]
pub fn avsz4(z0: u32, z1: u32, z2: u32, z3: u32) -> u32 {
    unsafe {
        mtc2!(16, z0);
        mtc2!(17, z1);
        mtc2!(18, z2);
        mtc2!(19, z3);
        cop2!(AVSZ4);
        mfc2!(7)
    }
}

/// Light one face normal against four vertex base colours (NCCS per
/// vertex: colour * (BK + LCM * clamp(LLM * N))). The colours' CODE
/// byte is passed through to the results.
#[inline(always)]
pub fn light4(nxy: u32, nz: u32, c: &[u32; 4]) -> [u32; 4] {
    unsafe {
        mtc2!(0, nxy);
        mtc2!(1, nz);
        mtc2!(6, c[0]);
        cop2!(NCCS);
        let a = mfc2!(22);
        mtc2!(6, c[1]);
        cop2!(NCCS);
        let b = mfc2!(22);
        mtc2!(6, c[2]);
        cop2!(NCCS);
        let d = mfc2!(22);
        mtc2!(6, c[3]);
        cop2!(NCCS);
        [a, b, d, mfc2!(22)]
    }
}
