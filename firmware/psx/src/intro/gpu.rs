//! GPU, DMA and timing helpers for the intro (GP0/GP1 commands, the
//! ordering-table clear on DMA6 and linked-list drawing on DMA2, VBlank
//! polling through I_STAT, the HBlank-clocked root counter 1).

use crate::hw::{r32, w32};

pub const GP0: u32 = 0x1F80_1810;
pub const GP1: u32 = 0x1F80_1814;
const GPUSTAT: u32 = 0x1F80_1814;
pub const I_STAT: u32 = 0x1F80_1070;
pub const I_MASK: u32 = 0x1F80_1074;
const DMA2: u32 = 0x1F80_10A0;
const DMA6: u32 = 0x1F80_10E0;
pub const DPCR: u32 = 0x1F80_10F0;
const T1_COUNT: u32 = 0x1F80_1110;
pub const T1_MODE: u32 = 0x1F80_1114;

/// Wait until the GPU can take a new command (GPUSTAT bit 26) and its
/// DMA side is idle (bit 28).
#[unsafe(link_section = ".rom_text.intro")]
pub fn wait_idle() {
    while r32(GPUSTAT) & (1 << 26 | 1 << 28) != (1 << 26 | 1 << 28) {}
}

#[unsafe(link_section = ".rom_text.intro")]
pub fn gp0(v: u32) {
    while r32(GPUSTAT) & (1 << 26) == 0 {}
    w32(GP0, v);
}

#[inline(always)]
pub fn gp1(v: u32) {
    w32(GP1, v);
}

#[unsafe(link_section = ".rom_text.intro")]
pub fn status() -> u32 {
    r32(GPUSTAT)
}

/// Fill a VRAM rectangle (x multiple of 16) with a colour.
#[unsafe(link_section = ".rom_text.intro")]
pub fn fill(x: u32, y: u32, w: u32, h: u32, rgb: u32) {
    wait_idle();
    gp0(0x0200_0000 | rgb);
    gp0(y << 16 | x);
    gp0(h << 16 | w);
}

#[inline(always)]
fn dma_wait(base: u32) {
    while r32(base + 8) & (1 << 24) != 0 {}
}

/// Clear an ordering table of `n` entries with DMA6 (each entry links
/// to the previous one; entry 0 terminates the list).
#[unsafe(link_section = ".rom_text.intro")]
pub fn clear_ot(ot: *mut u32, n: u32) {
    dma_wait(DMA6);
    w32(DMA6, (ot as u32 + (n - 1) * 4) & 0x00FF_FFFF);
    w32(DMA6 + 4, n);
    w32(DMA6 + 8, 0x1100_0002);
    dma_wait(DMA6);
}

/// Start drawing a linked list from its first (farthest) entry.
#[unsafe(link_section = ".rom_text.intro")]
pub fn draw_ot(ot: *mut u32, n: u32) {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    dma_wait(DMA2);
    w32(DMA2, (ot as u32 + (n - 1) * 4) & 0x00FF_FFFF);
    w32(DMA2 + 4, 0);
    w32(DMA2 + 8, 0x0100_0401);
}

#[unsafe(link_section = ".rom_text.intro")]
pub fn draw_done() {
    dma_wait(DMA2);
    wait_idle();
}

/// Wait for the next VBlank: acknowledge a stale flag first so a VBlank
/// that passed while drawing doesn't count.
#[unsafe(link_section = ".rom_text.intro")]
pub fn vsync() {
    w32(I_STAT, !1);
    while r32(I_STAT) & 1 == 0 {}
    w32(I_STAT, !1);
}

/// Root counter 1 counting HBlanks, free running.
#[unsafe(link_section = ".rom_text.intro")]
pub fn hblank_counter() -> u32 {
    r32(T1_COUNT) & 0xFFFF
}

/// Packet writer: builds primitives into a buffer and links them into
/// an ordering table (higher index = farther = drawn first; within one
/// entry the most recently added packet is drawn first).
pub struct Packets {
    pub p: *mut u32,
    pub ot: *mut u32,
}

impl Packets {
    /// Reserve `n` words of packet body at OT entry `z`; returns a
    /// pointer to the body.
    #[inline(always)]
    pub fn add(&mut self, z: usize, n: u32) -> *mut u32 {
        unsafe {
            let e = self.ot.add(z);
            let pkt = self.p;
            *pkt = n << 24 | (*e & 0x00FF_FFFF);
            *e = pkt as u32 & 0x00FF_FFFF;
            self.p = pkt.add(1 + n as usize);
            pkt.add(1)
        }
    }

    #[inline(always)]
    pub fn put2(&mut self, z: usize, a: u32, b: u32) {
        let w = self.add(z, 2);
        unsafe {
            *w = a;
            *w.add(1) = b;
        }
    }

    /// Gouraud line (semi-transparent when `cmd` = 0x52).
    #[unsafe(link_section = ".rom_text.intro")]
    pub fn line(&mut self, z: usize, cmd: u32, c0: u32, xy0: u32, c1: u32, xy1: u32) {
        let w = self.add(z, 4);
        unsafe {
            *w = cmd << 24 | c0;
            *w.add(1) = xy0;
            *w.add(2) = c1;
            *w.add(3) = xy1;
        }
    }

    /// Gouraud triangle.
    #[unsafe(link_section = ".rom_text.intro")]
    pub fn tri(&mut self, z: usize, cmd: u32, c: [u32; 3], v: [u32; 3]) {
        let w = self.add(z, 6);
        unsafe {
            *w = cmd << 24 | c[0];
            *w.add(1) = v[0];
            *w.add(2) = c[1];
            *w.add(3) = v[1];
            *w.add(4) = c[2];
            *w.add(5) = v[2];
        }
    }

    /// Gouraud quad, vertices in the GPU's order (TL, TR, BL, BR).
    #[unsafe(link_section = ".rom_text.intro")]
    pub fn quad(&mut self, z: usize, cmd: u32, c: [u32; 4], v: [u32; 4]) {
        let w = self.add(z, 8);
        unsafe {
            *w = cmd << 24 | c[0];
            *w.add(1) = v[0];
            *w.add(2) = c[1];
            *w.add(3) = v[1];
            *w.add(4) = c[2];
            *w.add(5) = v[2];
            *w.add(6) = c[3];
            *w.add(7) = v[3];
        }
    }
}

/// Pack a screen coordinate.
#[inline(always)]
pub fn xy(x: i32, y: i32) -> u32 {
    (x as u32 & 0xFFFF) | (y as u32) << 16
}

#[inline(always)]
pub fn rgb(r: u32, g: u32, b: u32) -> u32 {
    b << 16 | g << 8 | r
}
