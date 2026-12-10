//! ROM-resident boot: install the kernel into RAM, then hand over to the
//! kernel, the intro and the disc loader.

use crate::{devices, hw, intro, kernel};

unsafe extern "C" {
    static __kernel_lma: u8;
    static __kernel_vma: u8;
    static __kernel_end: u8;
    static __bss_start: u8;
    static __bss_end: u8;
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".rom_text.boot_main")]
pub extern "C" fn boot_main() -> ! {
    unsafe {
        // Copy the kernel's code and data from ROM to low RAM, clear BSS.
        // Plain word loops: core's memcpy lives in the code being copied.
        let mut src = &__kernel_lma as *const u8 as *const u32;
        let mut dst = &__kernel_vma as *const u8 as *mut u32;
        let end = &__kernel_end as *const u8 as *const u32;
        while (dst as *const u32) < end {
            core::ptr::write_volatile(dst, core::ptr::read_volatile(src));
            src = src.add(1);
            dst = dst.add(1);
        }
        let mut p = &__bss_start as *const u8 as *mut u32;
        let end = &__bss_end as *const u8 as *const u32;
        while (p as *const u32) < end {
            core::ptr::write_volatile(p, 0);
            p = p.add(1);
        }
    }
    hw::tty("AES-PSX\n");
    // The kernel lives in RAM: reach it through a register.
    hw::far(kernel::install as fn())();
    devices::init();
    intro::play();
    devices::boot_disc()
}
