//! CD-ROM controller driver: ports 1F801800h-1F801803h, sector data by
//! DMA channel 3, controller interrupts INT1-INT5 through the kernel's
//! priority-0 interrupt chain.

use super::{I_MASK, I_STAT, irq_off, irq_restore};
use crate::{hw, kernel};
use kernel::{IntRp, KFn};

const BASE: u32 = 0x1F80_1800;
const DPCR: u32 = 0x1F80_10F0;
const EV_CD: u32 = 0xF000_0003;

// What the current command waits for.
const IDLE: u8 = 0;
/// Done on the first response (INT3).
const ACK: u8 = 1;
/// INT3, then the second response (INT2) finishes it.
const ACK2: u8 = 2;
const DONE2: u8 = 3;
/// ReadN/ReadS: one INT1 per sector, then a Pause (ACK2).
const READ: u8 = 4;

struct Cd {
    phase: u8,
    /// Deliver an event when the current command finishes (async API).
    notify: u8,
    queued: u8,
    /// 0 = okay, else the CD event spec of the failure.
    err: u32,
    left: u32,
    dst: u32,
    words: u32,
    /// CdAsyncGetStatus destination.
    stat_dst: u32,
    resp: [u8; 8],
    int5: [u8; 2],
    rp: IntRp,
}

static mut CD: Cd = Cd {
    phase: IDLE,
    notify: 0,
    queued: 0,
    err: 0,
    left: 0,
    dst: 0,
    words: 0,
    stat_dst: 0,
    resp: [0; 8],
    int5: [0; 2],
    rp: IntRp {
        next: core::ptr::null_mut(),
        handler: 0,
        verifier: 0,
        unused: 0,
    },
};

fn st() -> &'static mut Cd {
    unsafe { &mut *(&raw mut CD) }
}

fn index(i: u8) {
    hw::w8(BASE, i);
}

#[inline(never)]
fn bcd(v: u32) -> u8 {
    ((v / 10) << 4 | v % 10) as u8
}

#[inline(never)]
fn send(cmd: u8, params: &[u8]) {
    let mut t = 0x10000;
    while hw::r8(BASE) & 0x80 != 0 && t > 0 {
        t -= 1;
    }
    index(1);
    hw::w8(BASE + 3, 0x40); // clear the parameter FIFO
    index(0);
    for &p in params {
        hw::w8(BASE + 2, p);
    }
    hw::w8(BASE + 1, cmd);
}

/// Copy one sector from the data FIFO to RAM by DMA3.
#[inline(never)]
fn dma_in(dst: u32, words: u32) {
    index(0);
    hw::w8(BASE + 3, 0x80); // want data
    hw::w32(DPCR, hw::r32(DPCR) | 0x8000);
    hw::w32(0x1F80_10B0, dst & 0x1F_FFFC);
    hw::w32(0x1F80_10B4, words | 1 << 16);
    hw::w32(0x1F80_10B8, 0x1100_0000);
    let mut t = 0x10000;
    while hw::r32(0x1F80_10B8) & 0x0100_0000 != 0 && t > 0 {
        t -= 1;
    }
    hw::w8(BASE + 3, 0);
}

#[inline(never)]
fn finish(err: u32) {
    let s = st();
    s.phase = IDLE;
    s.err = err;
    if s.notify != 0 {
        s.notify = 0;
        kernel::deliver_event(EV_CD, if err == 0 { 0x20 } else { err });
    }
}

/// Handle one pending controller interrupt. Returns false when none was
/// pending. Runs with interrupts masked (IRQ chain or a wait loop).
fn service() -> bool {
    let s = st();
    index(1);
    let f = hw::r8(BASE + 3) & 7;
    if f == 0 {
        return false;
    }
    let mut n = 0;
    while hw::r8(BASE) & 0x20 != 0 && n < 16 {
        let b = hw::r8(BASE + 1);
        if n < 8 {
            s.resp[n] = b;
        }
        n += 1;
    }
    if f == 1 && s.phase == READ && s.left != 0 {
        dma_in(s.dst, s.words);
        s.dst += s.words * 4;
        s.left -= 1;
    }
    index(1);
    hw::w8(BASE + 3, 0x1F);
    hw::w32(I_STAT, !4);
    match f {
        1 => {
            if s.phase == READ && s.left == 0 {
                s.phase = ACK2;
                send(0x09, &[]); // Pause
            }
        }
        2 => {
            if s.phase == ACK2 || s.phase == DONE2 {
                finish(0);
            }
        }
        3 => match s.phase {
            ACK => {
                if s.stat_dst != 0 {
                    hw::w8(s.stat_dst, s.resp[0]);
                    s.stat_dst = 0;
                }
                finish(0)
            }
            ACK2 => s.phase = DONE2,
            _ => {}
        },
        4 => {
            if s.phase != IDLE {
                finish(0x80);
            }
        }
        _ => {
            s.int5 = [s.resp[0], s.resp[1]];
            if s.phase != IDLE {
                finish(0x8000);
            }
        }
    }
    true
}

/// Priority-0 interrupt chain verifier: services the controller and lets
/// the chain go on.
extern "C" fn verify() -> u32 {
    for _ in 0..8 {
        if !service() {
            break;
        }
    }
    0
}

#[inline(never)]
fn start(phase: u8, cmd: u8, params: &[u8]) {
    let sr = irq_off();
    let s = st();
    s.phase = phase;
    s.err = 0;
    send(cmd, params);
    irq_restore(sr);
}

/// Wait for the current command, servicing the controller by polling.
#[inline(never)]
fn wait() -> bool {
    let mut t: u32 = 0x0200_0000;
    loop {
        let sr = irq_off();
        service();
        let ph = st().phase;
        irq_restore(sr);
        if ph == IDLE {
            return st().err == 0;
        }
        t -= 1;
        if t == 0 {
            st().phase = IDLE;
            st().notify = 0;
            return false;
        }
    }
}

#[inline(never)]
fn cmd(c: u8, params: &[u8], phase: u8) -> bool {
    start(phase, c, params);
    wait()
}

#[inline(never)]
fn setloc(lba: u32) -> bool {
    let a = lba + 150;
    cmd(0x02, &[bcd(a / 4500), bcd(a / 75 % 60), bcd(a % 75)], ACK)
}

fn sector_words(mode: u32) -> u32 {
    if mode & 0x20 != 0 {
        0x924 / 4
    } else {
        0x800 / 4
    }
}

/// Synchronous read of `count` sectors at `lba` to `dst`, with retries.
pub fn read(lba: u32, count: u32, dst: u32, mode: u8) -> bool {
    let s = st();
    s.notify = 0;
    s.left = count;
    s.dst = dst;
    s.words = sector_words(mode as u32);
    for _ in 0..4 {
        if s.left == 0 {
            return true;
        }
        let at = lba + count - s.left;
        if cmd(0x0E, &[mode], ACK) && setloc(at) {
            start(READ, 0x06, &[]);
            if wait() {
                return true;
            }
        }
        // Stop the head before retrying from the first missing sector.
        cmd(0x09, &[], ACK2);
    }
    false
}

/// GetStat; the status byte or None.
pub fn status() -> Option<u8> {
    if cmd(0x01, &[], ACK) {
        Some(st().resp[0])
    } else {
        None
    }
}

fn enqueue() {
    let s = st();
    if s.queued == 0 {
        s.queued = 1;
        s.rp.verifier = verify as *const () as u32;
        s.rp.handler = 0;
        kernel::enqueue_int(0, &raw mut s.rp);
    }
}

fn dequeue() {
    let s = st();
    if s.queued != 0 {
        s.queued = 0;
        kernel::dequeue_int(0, &raw mut s.rp);
    }
}

/// CdInit: reset the controller, hook the interrupt, spin the drive up.
pub fn init() -> bool {
    let s = st();
    s.phase = IDLE;
    s.notify = 0;
    index(1);
    hw::w8(BASE + 3, 0x5F); // acknowledge everything, clear parameters
    hw::w8(BASE + 2, 0x1F); // enable INT1-INT5
    index(0);
    hw::w8(BASE + 3, 0);
    while hw::r8(BASE) & 0x20 != 0 {
        hw::r8(BASE + 1);
    }
    hw::w32(I_STAT, !4);
    hw::w32(I_MASK, hw::r32(I_MASK) | 4);
    hw::w32(DPCR, hw::r32(DPCR) | 0x8000);
    enqueue();
    super::iso::invalidate();
    // GetStat first: it clears a latched "shell opened" bit.
    status();
    cmd(0x0A, &[], ACK2) && cmd(0x0C, &[], ACK) && cmd(0x0E, &[0x80], ACK)
}

// ---- kernel table entries ----

unsafe extern "C" fn k_init(_: u32, _: u32, _: u32, _: u32) -> u32 {
    init() as u32
}

unsafe extern "C" fn k_remove(_: u32, _: u32, _: u32, _: u32) -> u32 {
    dequeue();
    1
}

unsafe extern "C" fn k_enqueue(_: u32, _: u32, _: u32, _: u32) -> u32 {
    enqueue();
    0
}

unsafe extern "C" fn k_dequeue(_: u32, _: u32, _: u32, _: u32) -> u32 {
    dequeue();
    0
}

/// Start an asynchronous command; 0 when the drive is still busy.
fn async_start(phase: u8, c: u8, params: &[u8]) -> u32 {
    if st().phase != IDLE {
        return 0;
    }
    st().notify = 1;
    start(phase, c, params);
    1
}

// A(78h) CdAsyncSeekL(src): src = 3 BCD bytes (MM,SS,FF).
unsafe extern "C" fn k_seekl(src: u32, _: u32, _: u32, _: u32) -> u32 {
    if st().phase != IDLE {
        return 0;
    }
    let p = src as *const u8;
    let loc = unsafe { [*p, *p.add(1), *p.add(2)] };
    if !cmd(0x02, &loc, ACK) {
        return 0;
    }
    async_start(ACK2, 0x15, &[])
}

// A(7Ch) CdAsyncGetStatus(dst)
unsafe extern "C" fn k_async_stat(dst: u32, _: u32, _: u32, _: u32) -> u32 {
    if st().phase != IDLE {
        return 0;
    }
    st().stat_dst = dst;
    async_start(ACK, 0x01, &[])
}

// A(7Eh) CdAsyncReadSector(count, dst, mode): mode bits 0-7 = Setmode,
// bit 8 = ReadS instead of ReadN.
unsafe extern "C" fn k_async_read(count: u32, dst: u32, mode: u32, _: u32) -> u32 {
    let s = st();
    if s.phase != IDLE || !cmd(0x0E, &[mode as u8], ACK) {
        return 0;
    }
    s.left = count;
    s.dst = dst;
    s.words = sector_words(mode);
    async_start(READ, if mode & 0x100 != 0 { 0x1B } else { 0x06 }, &[])
}

// A(81h) CdAsyncSetMode(mode)
unsafe extern "C" fn k_async_mode(mode: u32, _: u32, _: u32, _: u32) -> u32 {
    async_start(ACK, 0x0E, &[mode as u8])
}

// A(94h) CdromGetInt5errCode(dst1, dst2)
unsafe extern "C" fn k_int5(d1: u32, d2: u32, _: u32, _: u32) -> u32 {
    let s = st();
    if d1 != 0 {
        hw::w8(d1, s.int5[0]);
    }
    if d2 != 0 {
        hw::w8(d2, s.int5[1]);
    }
    0
}

// A(A4h) CdGetLbn(filename)
unsafe extern "C" fn k_get_lbn(name: u32, _: u32, _: u32, _: u32) -> u32 {
    let path = unsafe { super::cstr(name, 128) };
    let path = match path.iter().position(|&c| c == b':') {
        Some(i) => &path[i + 1..],
        None => path,
    };
    match super::iso::lookup(path) {
        Some(e) => e.lba,
        None => u32::MAX,
    }
}

// A(A5h) CdReadSector(count, sector, buffer)
unsafe extern "C" fn k_read_sector(count: u32, sector: u32, buf: u32, _: u32) -> u32 {
    if read(sector, count, buf, 0x80) {
        count
    } else {
        u32::MAX
    }
}

// A(A6h) CdGetStatus()
unsafe extern "C" fn k_get_status(_: u32, _: u32, _: u32, _: u32) -> u32 {
    match status() {
        Some(s) => s as u32,
        None => u32::MAX,
    }
}

pub fn install() {
    let a: &[(usize, KFn)] = &[
        (0x54, k_init),
        (0x71, k_init),
        (0x95, k_init),
        (0x56, k_remove),
        (0x72, k_remove),
        (0x78, k_seekl),
        (0x7C, k_async_stat),
        (0x7E, k_async_read),
        (0x81, k_async_mode),
        (0x94, k_int5),
        (0xA2, k_enqueue),
        (0xA3, k_dequeue),
        (0xA4, k_get_lbn),
        (0xA5, k_read_sector),
        (0xA6, k_get_status),
    ];
    for &(n, f) in a {
        kernel::set_a(n, f);
    }
}
