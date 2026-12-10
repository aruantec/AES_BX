//! Disc boot: CdInit, SYSTEM.CNF (BOOT / TCB / EVENT / STACK), the
//! PS-X EXE header and body, then SetConf and Exec. Without a readable
//! disc it reports on the TTY and keeps polling the drive.
//!
//! Runs once, from ROM. ROM and RAM code are in different 256 MiB
//! segments, out of reach of `jal`: every call into the RAM-resident
//! drivers goes through a function pointer (`far`), and the ROM code
//! itself uses no library calls (no slice copies / compares, no panics).

use super::{cd, file, iso};
use crate::{hw, kernel};

/// The 3Ch-byte exec header handed to Exec (file bytes 10h..4Bh).
#[repr(C, align(4))]
struct Header([u32; 15]);

static mut HDR: Header = Header([0; 15]);
static mut CNF: Cnf = Cnf {
    boot: [0; BOOT_MAX],
    blen: 0,
    tcb: 0,
    event: 0,
    stack: 0,
};

const BOOT_MAX: usize = 96;
const ARG: u32 = 0x8000_0180;

struct Cnf {
    boot: [u8; BOOT_MAX],
    blen: usize,
    tcb: u32,
    event: u32,
    stack: u32,
}

/// Turn a direct call into an indirect one (the compiler can't see
/// through the volatile read, so it emits `jalr`).
#[inline(always)]
pub(super) fn far<F: Copy>(f: F) -> F {
    unsafe { core::ptr::read_volatile(&f) }
}

#[unsafe(link_section = ".rom_text.devices_loader")]
fn say(s: &str) {
    let p = s.as_ptr();
    for i in 0..s.len() {
        hw::w8(0x1F80_2023, unsafe { *p.add(i) });
    }
}

#[unsafe(link_section = ".rom_text.devices_loader")]
fn say_raw(p: *const u8, n: usize) {
    for i in 0..n {
        hw::w8(0x1F80_2023, unsafe { *p.add(i) });
    }
}

#[unsafe(link_section = ".rom_text.devices_loader")]
fn say_hex(v: u32) {
    let mut i = 32;
    while i > 0 {
        i -= 4;
        let d = ((v >> i) & 15) as u8;
        hw::w8(0x1F80_2023, if d < 10 { b'0' + d } else { b'A' - 10 + d });
    }
}

#[unsafe(link_section = ".rom_text.devices_loader")]
fn same(p: *const u8, s: &[u8]) -> bool {
    let q = s.as_ptr();
    for i in 0..s.len() {
        if unsafe { *p.add(i) | 0x20 != *q.add(i) | 0x20 } {
            return false;
        }
    }
    true
}

/// Skip blanks.
#[unsafe(link_section = ".rom_text.devices_loader")]
fn blanks(t: *const u8, mut i: usize, end: usize) -> usize {
    while i < end && matches!(unsafe { *t.add(i) }, b' ' | b'\t') {
        i += 1;
    }
    i
}

#[unsafe(link_section = ".rom_text.devices_loader")]
fn hex(t: *const u8, mut i: usize, end: usize, dflt: u32) -> u32 {
    let mut v = 0u32;
    let mut any = false;
    // Some discs write C-style "0x801FFFF0".
    if i + 1 < end && unsafe { *t.add(i) == b'0' && *t.add(i + 1) | 0x20 == b'x' } {
        i += 2;
    }
    while i < end {
        let c = unsafe { *t.add(i) } | 0x20;
        let d = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => break,
        };
        v = v << 4 | d as u32;
        any = true;
        i += 1;
    }
    if any { v } else { dflt }
}

/// SYSTEM.CNF: "KEY = VALUE" lines; BOOT's value is the path, optionally
/// followed by an argument string that goes to 80000180h.
#[unsafe(link_section = ".rom_text.devices_loader")]
fn parse(t: *const u8, n: usize, c: &mut Cnf) {
    let mut i = 0;
    while i < n {
        let mut end = i;
        while end < n && !matches!(unsafe { *t.add(end) }, b'\r' | b'\n' | 0x1A | 0) {
            end += 1;
        }
        let k = blanks(t, i, end);
        let mut eq = k;
        while eq < end && unsafe { *t.add(eq) } != b'=' {
            eq += 1;
        }
        let mut kend = eq;
        while kend > k && matches!(unsafe { *t.add(kend - 1) }, b' ' | b'\t') {
            kend -= 1;
        }
        if eq < end {
            let v = blanks(t, eq + 1, end);
            let key = |s: &[u8]| kend - k == s.len() && same(unsafe { t.add(k) }, s);
            if key(b"BOOT") {
                let mut e = v;
                while e < end && !matches!(unsafe { *t.add(e) }, b' ' | b'\t') {
                    e += 1;
                }
                let len = (e - v).min(BOOT_MAX);
                for j in 0..len {
                    unsafe { c.boot.as_mut_ptr().add(j).write_volatile(*t.add(v + j)) };
                }
                c.blen = len;
                let a = blanks(t, e, end);
                let mut alen = (end - a).min(127);
                while alen > 0 && matches!(unsafe { *t.add(a + alen - 1) }, b' ' | b'\t') {
                    alen -= 1;
                }
                for j in 0..alen {
                    hw::w8(ARG + j as u32, unsafe { *t.add(a + j) });
                }
                hw::w8(ARG + alen as u32, 0);
            } else if key(b"TCB") {
                c.tcb = hex(t, v, end, c.tcb);
            } else if key(b"EVENT") {
                c.event = hex(t, v, end, c.event);
            } else if key(b"STACK") {
                c.stack = hex(t, v, end, c.stack);
            }
        }
        i = end + 1;
    }
}

/// One boot attempt; returns only on failure.
#[unsafe(link_section = ".rom_text.devices_loader")]
#[inline(never)]
fn try_boot() {
    if !far(cd::init as fn() -> bool)() {
        return;
    }
    if far(iso::root as fn() -> Option<iso::Ent>)().is_none() {
        say("AES-PSX: no ISO9660 volume\n");
        return;
    }
    let cd_file = far(file::cd_file as fn(&[u8]) -> Option<iso::Ent>);
    let sector = far(iso::sector as fn(u32) -> Option<*const u8>);
    // Not zero-initialized: that would be a memset call into RAM.
    let c = unsafe { &mut *(&raw mut CNF) };
    c.blen = 0;
    c.tcb = 4;
    c.event = 16;
    c.stack = 0x801F_FF00;
    hw::w8(ARG, 0);
    match cd_file(b"cdrom:\\SYSTEM.CNF;1") {
        Some(e) => {
            let Some(p) = sector(e.lba) else {
                return;
            };
            parse(p, e.size.min(2048) as usize, c);
            say("AES-PSX: SYSTEM.CNF BOOT=");
            say_raw(c.boot.as_ptr(), c.blen);
            say(" TCB=");
            say_hex(c.tcb);
            say(" EVENT=");
            say_hex(c.event);
            say(" STACK=");
            say_hex(c.stack);
            say("\n");
        }
        None => say("AES-PSX: no SYSTEM.CNF, booting PSX.EXE\n"),
    }
    if c.blen == 0 {
        let d = b"cdrom:\\PSX.EXE;1";
        for j in 0..d.len() {
            unsafe { c.boot.as_mut_ptr().add(j).write_volatile(d[j]) };
        }
        c.blen = d.len();
    }
    let path = unsafe { core::slice::from_raw_parts(c.boot.as_ptr(), c.blen) };
    let Some(exe) = cd_file(path) else {
        say("AES-PSX: boot file not found: ");
        say_raw(c.boot.as_ptr(), c.blen);
        say("\n");
        return;
    };
    let Some(p) = sector(exe.lba) else {
        return;
    };
    if !same(p, b"PS-X EXE") {
        say("AES-PSX: not a PS-X EXE\n");
        return;
    }
    let h = unsafe { &mut *(&raw mut HDR) };
    for i in 0..15 {
        let q = unsafe { p.add(0x10 + 4 * i) };
        h.0[i] = unsafe {
            *q as u32
                | (*q.add(1) as u32) << 8
                | (*q.add(2) as u32) << 16
                | (*q.add(3) as u32) << 24
        };
    }
    let t_size = h.0[3].min(exe.size.saturating_sub(0x800));
    say("AES-PSX: EXE pc=");
    say_hex(h.0[0]);
    say(" t_addr=");
    say_hex(h.0[2]);
    say(" t_size=");
    say_hex(t_size);
    say("\n");
    let read = far(cd::read as fn(u32, u32, u32, u8) -> bool);
    if t_size != 0 && !read(exe.lba + 1, t_size.div_ceil(0x800), h.0[2], 0x80) {
        say("AES-PSX: EXE read error\n");
        return;
    }
    // The boot executable runs on SYSTEM.CNF's stack.
    h.0[8] = c.stack;
    h.0[9] = 0;
    say("AES-PSX: EXE loaded, exec\n");
    far(kernel::set_conf as fn(u32, u32, u32))(c.event, c.tcb, c.stack);
    far(kernel::exec as fn(u32, u32, u32) -> !)(h as *mut Header as u32, 1, 0);
}

#[unsafe(link_section = ".rom_text.devices_loader")]
pub fn boot() -> ! {
    let mut told = false;
    loop {
        try_boot();
        if !told {
            say("AES-PSX: no disc\n");
            told = true;
        }
        // Wait a moment, then look at the drive again.
        for _ in 0..0x8_0000 {
            hw::r32(super::I_STAT);
        }
    }
}
