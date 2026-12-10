//! Memory-mapped I/O helpers and the debug TTY.

#[inline(always)]
pub fn w32(addr: u32, v: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, v) }
}

#[inline(always)]
pub fn r32(addr: u32) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

#[inline(always)]
pub fn w16(addr: u32, v: u16) {
    unsafe { core::ptr::write_volatile(addr as *mut u16, v) }
}

#[inline(always)]
pub fn r16(addr: u32) -> u16 {
    unsafe { core::ptr::read_volatile(addr as *const u16) }
}

#[inline(always)]
pub fn w8(addr: u32, v: u8) {
    unsafe { core::ptr::write_volatile(addr as *mut u8, v) }
}

#[inline(always)]
pub fn r8(addr: u32) -> u8 {
    unsafe { core::ptr::read_volatile(addr as *const u8) }
}

/// Debug output through the expansion-2 DUART transmit register (dev
/// boards / emulators capture it; retail hardware ignores it).
pub fn tty(s: &str) {
    for b in s.bytes() {
        w8(0x1F80_2023, b);
    }
}

/// Call RAM code from ROM (or the reverse) through a register: `jal`
/// only reaches its own 256 MiB segment, and the ROM (0xBFC...) and the
/// kernel's RAM (0x800...) differ — the linker would silently truncate
/// the target. Reading the pointer volatile keeps the compiler from
/// turning the call back into a direct `jal`.
#[inline(always)]
pub fn far<F: Copy>(f: F) -> F {
    unsafe { core::ptr::read_volatile(&f) }
}
