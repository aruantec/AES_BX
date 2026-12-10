//! Device drivers (CD-ROM, memory card, pads) and the disc boot loader.
//!
//! Everything here is installed into the kernel's A0h/B0h/C0h tables by
//! `init()`. The drivers work synchronously where the documented API is
//! synchronous and poll their hardware with interrupts masked, so they
//! also work before the kernel's interrupt handling is live (boot) and
//! from inside critical sections; the asynchronous entry points finish
//! on the kernel's interrupt chain and report through events.

mod card;
mod cd;
mod file;
mod iso;
mod loader;
mod pad;

use crate::{hw, kernel};

pub(crate) const I_STAT: u32 = 0x1F80_1070;
pub(crate) const I_MASK: u32 = 0x1F80_1074;

/// Mask interrupts (COP0 SR.IEc) and return the previous SR.
#[inline(always)]
pub(crate) fn irq_off() -> u32 {
    let sr: u32;
    unsafe {
        core::arch::asm!("mfc0 {0}, $12", out(reg) sr);
        core::arch::asm!("mtc0 $8, $12", "nop", "nop", in("$8") sr & !1);
    }
    sr
}

#[inline(always)]
pub(crate) fn irq_restore(sr: u32) {
    unsafe { core::arch::asm!("mtc0 $8, $12", "nop", in("$8") sr) }
}

/// Write one byte to the debug TTY.
pub(crate) fn putc(b: u8) {
    hw::w8(0x1F80_2023, b);
}

pub(crate) fn upper(c: u8) -> u8 {
    if c.is_ascii_lowercase() { c - 32 } else { c }
}

/// A NUL-terminated string in RAM (capped at `max` bytes).
pub(crate) unsafe fn cstr<'a>(p: u32, max: usize) -> &'a [u8] {
    if p == 0 {
        return &[];
    }
    let s = p as *const u8;
    let mut n = 0;
    while n < max && unsafe { *s.add(n) } != 0 {
        n += 1;
    }
    unsafe { core::slice::from_raw_parts(s, n) }
}

/// Byte copy that never turns into a library call.
pub(crate) fn copy(dst: *mut u8, src: *const u8, n: usize) {
    for i in 0..n {
        unsafe { core::ptr::write_volatile(dst.add(i), *src.add(i)) }
    }
}

pub(crate) fn le32(p: *const u8) -> u32 {
    unsafe {
        *p as u32 | (*p.add(1) as u32) << 8 | (*p.add(2) as u32) << 16 | (*p.add(3) as u32) << 24
    }
}

/// `?` matches one character, `*` the rest. Case-insensitive. With
/// `iso`, ISO9660 decorations (";1" version, a bare trailing ".") are
/// ignored on both sides.
pub(crate) fn wild(pat: &[u8], name: &[u8], iso: bool) -> bool {
    fn trim(s: &[u8]) -> &[u8] {
        let mut n = s.iter().position(|&c| c == b';').unwrap_or(s.len());
        if n > 0 && s[n - 1] == b'.' {
            n -= 1;
        }
        &s[..n]
    }
    let (pat, name) = if iso {
        (trim(pat), trim(name))
    } else {
        (pat, name)
    };
    let mut i = 0;
    loop {
        if i == pat.len() {
            return i == name.len();
        }
        let p = pat[i];
        if p == b'*' {
            return true;
        }
        if i == name.len() || (p != b'?' && upper(p) != upper(name[i])) {
            return false;
        }
        i += 1;
    }
}

unsafe extern "C" fn ret0(_: u32, _: u32, _: u32, _: u32) -> u32 {
    0
}

fn install_misc() {
    // Internal hooks of the documented driver set that games never need:
    // harmless no-ops.
    for n in [0x90, 0x91, 0x92, 0x93, 0x9E, 0xA7, 0xA8, 0xA9, 0xAA, 0xAE] {
        kernel::set_a(n, ret0);
    }
    kernel::set_b(0x59, ret0); // testdevice
}

/// Called from the ROM boot code. ROM and RAM are out of `jal` range of
/// each other, so this stays in ROM and reaches the RAM-resident drivers
/// through function pointers.
#[unsafe(link_section = ".rom_text.devices_init")]
pub fn init() {
    let fns: [fn(); 5] = [
        cd::install,
        file::install,
        card::install,
        pad::install,
        install_misc,
    ];
    for f in fns {
        loader::far(f)();
    }
}

/// Load the disc's boot program (SYSTEM.CNF → PS-X EXE) and start it.
#[unsafe(link_section = ".rom_text.devices_loader")]
pub fn boot_disc() -> ! {
    loader::boot()
}
