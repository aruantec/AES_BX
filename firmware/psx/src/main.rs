//! AES-PSX — an original PlayStation BIOS, written from public hardware
//! documentation. Boot order: reset vector (assembly) → `boot_main` in
//! ROM → kernel installed into low RAM → intro → disc boot.

#![no_std]
#![feature(asm_experimental_arch)]
#![no_main]

mod boot;
mod devices;
mod hw;
mod intro;
mod kernel;

use core::panic::PanicInfo;

core::arch::global_asm!(
    r#"
    .section .reset, "ax"
    .set noreorder
    .global _start
_start:
    # Memory control: expansion / BIOS ROM / SPU / CD-ROM bus timing and
    # the RAM size register, set before anything else touches the bus.
    lui     $t0, 0x1F80
    lui     $t1, 0x1F00
    sw      $t1, 0x1000($t0)        # expansion 1 base
    lui     $t1, 0x1F80
    ori     $t1, $t1, 0x2000
    sw      $t1, 0x1004($t0)        # expansion 2 base
    lui     $t1, 0x0013
    ori     $t1, $t1, 0x243F
    sw      $t1, 0x1010($t0)        # BIOS ROM delay / size
    li      $t1, 0x0B88
    sw      $t1, 0x1060($t0)        # RAM size: 2 MiB mirrored to 8 MiB
    li      $sp, 0x801FFF00
    move    $fp, $sp
    j       boot_main
    nop

    # Boot-time exception vector (SR.BEV = 1): nothing may trap here.
    .org 0x180
bev_exception:
    j       bev_exception
    nop
"#
);

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    hw::tty("AES-PSX: firmware panic\n");
    loop {}
}
