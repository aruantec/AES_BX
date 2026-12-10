//! SPU side of the intro: upload the ADPCM instruments, play the jingle
//! from its frame-timed event list, and leave the SPU quiet afterwards.

use super::data::{EVENTS, SPU_DATA, SPU_DATA_ADDR, SPU_SILENT};
use crate::hw::{r16, r32, w16, w32};

const VOICE: u32 = 0x1F80_1C00;
const MAIN_VOL: u32 = 0x1F80_1D80;
const REV_VOL: u32 = 0x1F80_1D84;
const KON: u32 = 0x1F80_1D88;
const KOFF: u32 = 0x1F80_1D8C;
const PMON: u32 = 0x1F80_1D90;
const NON: u32 = 0x1F80_1D94;
const EON: u32 = 0x1F80_1D98;
const XFER_ADDR: u32 = 0x1F80_1DA6;
const SPUCNT: u32 = 0x1F80_1DAA;
const XFER_CTRL: u32 = 0x1F80_1DAC;
const SPUSTAT: u32 = 0x1F80_1DAE;
const DMA4: u32 = 0x1F80_10C0;

pub const VOICES: u32 = 24;
/// Master volume while the jingle plays (fixed mode, max 0x3FFF).
const MASTER: u32 = 0x3800;

#[repr(C)]
pub struct Event {
    pub frame: u16,
    pub voice: u8,
    /// 0 = key on, 1 = key off, 2 = key on as noise.
    pub op: u8,
    pub pitch: u16,
    pub vol: [u16; 2],
    pub addr: u16,
    pub adsr: [u16; 2],
}

/// Registers the intro changes, restored on exit.
pub struct Saved {
    cnt: u16,
    main: [u16; 2],
}

/// Switch the SPU's transfer mode (SPUCNT bits 4-5) and wait until
/// SPUSTAT mirrors it.
#[unsafe(link_section = ".rom_text.intro")]
fn xfer_mode(mode: u16) {
    let c = r16(SPUCNT) & !0x30 | mode << 4;
    w16(SPUCNT, c);
    let mut n = 0x10000;
    while r16(SPUSTAT) & 0x3F != c & 0x3F && n > 0 {
        n -= 1;
    }
}

#[unsafe(link_section = ".rom_text.intro")]
fn wait_not_busy() {
    let mut n = 0x10000;
    while r16(SPUSTAT) & (1 << 10) != 0 && n > 0 {
        n -= 1;
    }
}

/// Enable the SPU, silence every voice and upload the instruments with
/// DMA4 from a RAM staging buffer.
#[unsafe(link_section = ".rom_text.intro")]
pub fn init(staging: *mut u32) -> Saved {
    let saved = Saved {
        cnt: r16(SPUCNT),
        main: [r16(MAIN_VOL), r16(MAIN_VOL + 2)],
    };
    w16(SPUCNT, 0xC000); // enable, unmute, no reverb, no transfers
    w16(MAIN_VOL, 0);
    w16(MAIN_VOL + 2, 0);
    w16(REV_VOL, 0);
    w16(REV_VOL + 2, 0);
    w16(KOFF, 0xFFFF);
    w16(KOFF + 2, 0x00FF);
    for r in [PMON, NON, EON] {
        w16(r, 0);
        w16(r + 2, 0);
    }
    for v in 0..VOICES {
        let b = VOICE + v * 16;
        w16(b, 0);
        w16(b + 2, 0);
        w16(b + 4, 0);
        w16(b + 6, SPU_SILENT);
    }
    // ROM -> RAM (the DMA engine only reads main RAM) -> SPU RAM.
    let n = SPU_DATA.len();
    for (i, w) in SPU_DATA.iter().enumerate() {
        unsafe { core::ptr::write_volatile(staging.add(i), *w) };
    }
    xfer_mode(0);
    wait_not_busy();
    w16(XFER_CTRL, 0x0004);
    w16(XFER_ADDR, (SPU_DATA_ADDR / 8) as u16);
    xfer_mode(2);
    w32(DMA4, staging as u32 & 0x00FF_FFFF);
    w32(DMA4 + 4, 16 | (n as u32 / 16) << 16);
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    w32(DMA4 + 8, 0x0100_0201);
    while r32(DMA4 + 8) & (1 << 24) != 0 {}
    wait_not_busy();
    xfer_mode(0);
    saved
}

/// The jingle's playback position.
pub struct Player {
    next: usize,
    noise: bool,
}

impl Player {
    pub const fn new() -> Self {
        Player {
            next: 0,
            noise: false,
        }
    }

    /// Fire every event due by `frame` and set the master volume
    /// (0..=256 of `MASTER`).
    #[unsafe(link_section = ".rom_text.intro")]
    pub fn tick(&mut self, frame: u32, master: u32) {
        let (mut kon, mut koff, mut non) = (0u32, 0u32, 0u32);
        while self.next < EVENTS.len() && EVENTS[self.next].frame as u32 <= frame {
            let e = &EVENTS[self.next];
            let bit = 1u32 << e.voice;
            if e.op == 1 {
                koff |= bit;
                kon &= !bit;
            } else {
                let b = VOICE + e.voice as u32 * 16;
                w16(b, e.vol[0]);
                w16(b + 2, e.vol[1]);
                w16(b + 4, e.pitch);
                w16(b + 6, e.addr);
                w16(b + 8, e.adsr[0]);
                w16(b + 10, e.adsr[1]);
                kon |= bit;
                if e.op == 2 {
                    non |= bit;
                    self.noise = true;
                }
            }
            self.next += 1;
        }
        if non != 0 {
            w16(NON, non as u16);
            w16(NON + 2, (non >> 16) as u16);
        }
        // Noise whoosh: the noise clock rises while the logo approaches.
        if self.noise {
            let shift = 11u32.saturating_sub(frame / 12).max(4);
            w16(SPUCNT, (0xC000 | shift << 10 | 3 << 8) as u16);
        }
        if koff != 0 {
            w16(KOFF, koff as u16);
            w16(KOFF + 2, (koff >> 16) as u16);
        }
        if kon != 0 {
            w16(KON, kon as u16);
            w16(KON + 2, (kon >> 16) as u16);
        }
        let m = (MASTER * master.min(256) >> 8) as u16;
        w16(MAIN_VOL, m);
        w16(MAIN_VOL + 2, m);
    }
}

/// Key everything off and put back what the intro changed.
#[unsafe(link_section = ".rom_text.intro")]
pub fn shutdown(saved: &Saved) {
    w16(MAIN_VOL, 0);
    w16(MAIN_VOL + 2, 0);
    w16(KOFF, 0xFFFF);
    w16(KOFF + 2, 0x00FF);
    for r in [PMON, NON, EON] {
        w16(r, 0);
        w16(r + 2, 0);
    }
    for v in 0..VOICES {
        let b = VOICE + v * 16;
        w16(b, 0);
        w16(b + 2, 0);
        w16(b + 4, 0);
        w16(b + 6, SPU_SILENT);
    }
    w16(SPUCNT, saved.cnt);
    w16(MAIN_VOL, saved.main[0]);
    w16(MAIN_VOL + 2, saved.main[1]);
}
