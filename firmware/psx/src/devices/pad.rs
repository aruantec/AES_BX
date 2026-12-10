//! SIO0 (controllers and memory cards, 1F801040h-1F80104Fh) and the
//! controller driver: InitPad/StartPad/StopPad read both ports on every
//! VBlank into the game's buffers.

use super::{I_MASK, I_STAT};
use crate::{hw, kernel};
use kernel::{IntRp, KFn};

const DATA: u32 = 0x1F80_1040;
const STAT: u32 = 0x1F80_1044;
const MODE: u32 = 0x1F80_1048;
const CTRL: u32 = 0x1F80_104A;
const BAUD: u32 = 0x1F80_104E;

/// Set while a driver owns SIO0 outside the VBlank handler (memory card
/// transfers): the pad poll skips that frame instead of interleaving.
pub static mut SIO_BUSY: u8 = 0;

/// ACK wait (polling iterations) for controller bytes, and for memory
/// card bytes (a card's read ACK can come ~31000 cycles late).
pub const ACK_PAD: u32 = 600;
pub const ACK_CARD: u32 = 12000;
/// The card's answer to its address byte comes fast; an empty slot
/// shouldn't cost the long card timeout.
pub const ACK_FIRST: u32 = 1000;

/// Select the device in `slot` (0/1).
#[inline(never)]
pub fn select(slot: u32) {
    hw::w16(MODE, 0x000D);
    hw::w16(BAUD, 0x0088);
    hw::w16(CTRL, 0x0040); // reset
    hw::w16(MODE, 0x000D);
    hw::w16(BAUD, 0x0088);
    hw::w16(CTRL, (0x1003 | (slot & 1) << 13) as u16);
    for _ in 0..40 {
        hw::r16(STAT);
    }
}

#[inline(never)]
pub fn deselect() {
    hw::w16(CTRL, 0);
    hw::w32(I_STAT, !0x80);
}

/// Exchange one byte. Returns the reply and whether the device pulled
/// /ACK within `ack` polls (0 = don't wait: the last byte of a packet).
#[inline(never)]
pub fn xfer(tx: u8, ack: u32) -> (u8, bool) {
    let ctrl = hw::r16(CTRL);
    hw::w8(DATA, tx);
    let mut t = 4000;
    while hw::r16(STAT) & 2 == 0 && t > 0 {
        t -= 1;
    }
    let rx = hw::r8(DATA);
    let mut got = false;
    let mut t = ack;
    while t > 0 {
        if hw::r32(STAT) & 0x200 != 0 {
            got = true;
            break;
        }
        t -= 1;
    }
    hw::w16(CTRL, ctrl | 0x10); // acknowledge the ACK flag
    hw::w32(I_STAT, !0x80);
    (rx, got)
}

struct Pads {
    buf: [u32; 2],
    size: [u32; 2],
    on: u8,
    queued: u8,
    /// OutdatedPadInitAndStart: where the handler stores the buttons.
    button_dst: u32,
    own: [[u8; 0x22]; 2],
    /// Priority 1 (ahead of the kernel's VBlank handler): read the pads.
    rp: IntRp,
    /// Priority 2: acknowledge VBlank if nobody did (ChangeClearPad).
    rp_ack: IntRp,
}

static mut P: Pads = Pads {
    buf: [0; 2],
    size: [0; 2],
    on: 0,
    queued: 0,
    button_dst: 0,
    own: [[0; 0x22]; 2],
    rp: IntRp {
        next: core::ptr::null_mut(),
        handler: 0,
        verifier: 0,
        unused: 0,
    },
    rp_ack: IntRp {
        next: core::ptr::null_mut(),
        handler: 0,
        verifier: 0,
        unused: 0,
    },
};

fn st() -> &'static mut Pads {
    unsafe { &mut *(&raw mut P) }
}

/// Read the controller in `slot` into `buf` (at most `size` bytes):
/// status (00h ok / FFh none), ID1, then the ID's halfwords.
#[inline(never)]
fn poll(slot: u32, buf: u32, size: u32) {
    if buf == 0 || size == 0 {
        return;
    }
    let b = buf as *mut u8;
    select(slot);
    let mut ok = xfer(0x01, ACK_PAD).1;
    let mut id = 0xFF;
    if ok {
        let r = xfer(0x42, ACK_PAD);
        id = r.0;
        ok = r.1;
    }
    if ok {
        let r = xfer(0x00, ACK_PAD);
        ok = r.1 && r.0 == 0x5A;
    }
    if ok {
        let half = match id & 15 {
            0 => 16,
            n => n as u32,
        };
        let n = half * 2;
        let mut i = 0;
        while i < n {
            let last = i + 1 == n;
            let r = xfer(0x00, if last { 0 } else { ACK_PAD });
            if 2 + i < size {
                unsafe { *b.add(2 + i as usize) = r.0 };
            }
            i += 1;
            if !last && !r.1 {
                break;
            }
        }
        unsafe { *b = 0 };
        if size > 1 {
            unsafe { *b.add(1) = id };
        }
    } else {
        unsafe { *b = 0xFF };
    }
    deselect();
}

/// OutdatedPadGetButtons: both pads' button halfwords, byte-swapped.
fn old_buttons() -> u32 {
    let s = st();
    let mut v = 0;
    for i in 0..2 {
        let b = &s.own[i];
        let mut h = 0xFFFF;
        if b[0] == 0 && (b[1] == 0x41 || b[1] == 0x23) {
            h = (b[2] as u32) << 8 | b[3] as u32;
            if b[1] == 0x23 {
                h |= 0x07C7;
                if b[4] > 0x10 {
                    h &= !0x40;
                }
                if b[5] > 0x10 {
                    h &= !0x80;
                }
            }
        }
        v |= h << (16 * i);
    }
    v
}

/// VBlank: poll both ports. Runs before the kernel's VBlank handler so
/// an auto-acknowledging root counter 3 can't hide the VBlank from it;
/// lets the interrupt chain go on.
extern "C" fn verify() -> u32 {
    if hw::r32(I_STAT) & 1 == 0 {
        return 0;
    }
    let s = st();
    if s.on != 0 && unsafe { SIO_BUSY } == 0 {
        poll(0, s.buf[0], s.size[0]);
        poll(1, s.buf[1], s.size[1]);
        if s.button_dst != 0 {
            hw::w32(s.button_dst, old_buttons());
        }
    }
    0
}

/// After the VBlank handlers: acknowledge VBlank as ChangeClearPad says.
extern "C" fn verify_ack() -> u32 {
    if hw::r32(I_STAT) & 1 != 0 && kernel::pad_clears_vblank() {
        hw::w32(I_STAT, !1);
    }
    0
}

fn init_pad(b1: u32, s1: u32, b2: u32, s2: u32) {
    let s = st();
    s.buf = [b1, b2];
    s.size = [s1.min(0x22), s2.min(0x22)];
    for i in 0..2 {
        for j in 0..s.size[i] {
            hw::w8(s.buf[i] + j, 0);
        }
    }
    s.on = 1;
}

fn start_pad() {
    let s = st();
    if s.queued == 0 {
        s.queued = 1;
        s.rp.verifier = verify as *const () as u32;
        s.rp_ack.verifier = verify_ack as *const () as u32;
        kernel::enqueue_int(1, &raw mut s.rp);
        kernel::enqueue_int(2, &raw mut s.rp_ack);
    }
    // As on the original: the pad handler takes over the VBlank
    // acknowledge (ChangeClearPad) from the root-counter handler.
    kernel::change_clear_rcnt(3, 0);
    hw::w32(I_MASK, hw::r32(I_MASK) | 1);
}

// B(12h) InitPad(buf1, siz1, buf2, siz2)
unsafe extern "C" fn k_init(b1: u32, s1: u32, b2: u32, s2: u32) -> u32 {
    init_pad(b1, s1, b2, s2);
    1
}

// B(13h) StartPad()
unsafe extern "C" fn k_start(_: u32, _: u32, _: u32, _: u32) -> u32 {
    start_pad();
    1
}

// B(14h) StopPad()
unsafe extern "C" fn k_stop(_: u32, _: u32, _: u32, _: u32) -> u32 {
    let s = st();
    if s.queued != 0 {
        s.queued = 0;
        kernel::dequeue_int(1, &raw mut s.rp);
        kernel::dequeue_int(2, &raw mut s.rp_ack);
    }
    kernel::change_clear_rcnt(3, 1);
    1
}

// B(15h) OutdatedPadInitAndStart(type, button_dest, -, -)
unsafe extern "C" fn k_old_init(ty: u32, dst: u32, _: u32, _: u32) -> u32 {
    if ty & !1 != 0x2000_0000 {
        return 0;
    }
    let s = st();
    let a = s.own.as_mut_ptr() as u32;
    init_pad(a, 0x22, a + 0x22, 0x22);
    s.own[0][0] = 0xFF;
    s.own[1][0] = 0xFF;
    s.button_dst = dst;
    start_pad();
    2
}

// B(16h) OutdatedPadGetButtons()
unsafe extern "C" fn k_old_get(_: u32, _: u32, _: u32, _: u32) -> u32 {
    let v = old_buttons();
    let s = st();
    if s.button_dst != 0 {
        hw::w32(s.button_dst, v);
    }
    v
}

/// InitCard(pad_enable) also selects whether pads are polled.
pub fn set_enabled(on: bool) {
    st().on = on as u8;
}

pub fn install() {
    let b: &[(usize, KFn)] = &[
        (0x12, k_init),
        (0x13, k_start),
        (0x14, k_stop),
        (0x15, k_old_init),
        (0x16, k_old_get),
    ];
    for &(n, f) in b {
        kernel::set_b(n, f);
    }
}
