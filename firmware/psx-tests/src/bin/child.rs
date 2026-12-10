//! Child program for the Exec test: reports its arguments, whether its
//! BSS was cleared by Exec and its stack pointer, then returns.

#![no_std]
#![no_main]
#![feature(asm_experimental_arch)]

use aruanbx_psx_tests::*;

// No BSS clearing here: Exec must have done it from the header.
core::arch::global_asm!(
    r#"
    .section .text.start, "ax"
    .global _start
_start:
    j       {main}
    nop
"#,
    main = sym main,
);

const MAILBOX: u32 = 0x801E_FF00;

static mut PROBE: [u32; 16] = [0; 16];

extern "C" fn main(argc: u32, argv: u32) -> u32 {
    print("child running\n");
    let mut or = 0;
    for i in 0..16 {
        or |= unsafe { core::ptr::read_volatile((&raw const PROBE as *const u32).add(i)) };
    }
    write(MAILBOX, argc);
    write(MAILBOX + 4, argv);
    write(MAILBOX + 8, or);
    write(MAILBOX + 12, unsafe { get_sp() });
    42
}
