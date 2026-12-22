#![no_std]
#![no_main]
#![feature(asm_experimental_arch)]
mod sound;
mod video;

use core::arch::global_asm;

// Both processors fetch the ROM at reset. Keep branch and load delay
// slots safe on the IOP. Only the two stacks need writable storage.
global_asm!(
    r#"
.set noreorder
.section .reset,"ax"
.globl _start
_start:
    mfc0 $8, $15
    nop
    sltiu $9, $8, 0x59
    bne $9, $0, 1f
    nop
    lui $29, 0x81ff
    j ee
    nop
1:  lui $29, 0x801f
    j iop
    nop

.section .directory,"a"
    .ascii "RESET"
    .space 7
    .word 0x1000
    .ascii "ROMDIR"
    .space 6
    .word 96
    .ascii "EXTINFO"
    .space 5
    .word 0
    .ascii "ROMVER"
    .space 6
    .word 16
    .ascii "AESPS2"
    .space 6
    .word _size
    .space 16
    .ascii "0100AD20261222"
    .space 2
"#
);

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    idle()
}
fn idle() -> ! {
    loop {
        core::hint::spin_loop()
    }
}
fn write(addr: u32, data: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, data) }
}
fn read(addr: u32) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

#[unsafe(no_mangle)]
pub extern "C" fn ee() -> ! {
    video::init();
    let mut tick = 0;
    while tick < 300 {
        video::draw(tick);
        video::vsync();
        tick += 1;
    }
    write(0xa0007000, 0x41455332);
    idle()
}

#[unsafe(no_mangle)]
pub extern "C" fn iop() -> ! {
    sound::play();
    idle()
}
