#![no_std]
#![no_main]
mod disc;
mod display;
use core::arch::{asm, global_asm};

global_asm!(
    r#"
    .section .info,"a"
    .ascii "AES GCX\0"
    .long 1, _reset, 0xfff00400, _length
    .long CHIME, 768000
    .section .reset,"ax"
    .globl _reset
_reset:
    lis 1, 0x817f
    lis 3, 0xfff0
    ori 3, 3, 0x400
    lis 4, 0xc160
    lis 5, _length@h
    ori 5, 5, _length@l
    mtctr 5
1:  lwz 6, 0(3)
    stw 6, 0(4)
    addi 3, 3, 4
    addi 4, 4, 4
    bdnz 1b
    sync
    isync
    lis 3, boot@h
    ori 3, 3, boot@l
    mtctr 3
    bctr
"#
);

#[panic_handler]
fn halt(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

fn time() -> u32 {
    let v;
    unsafe {
        asm!("mftb {0}",out(reg) v,options(nostack,nomem));
    }
    v
}

fn put32(a: u32, v: u32) {
    unsafe {
        core::ptr::write_volatile(a as *mut u32, v);
    }
}
fn get32(a: u32) -> u32 {
    unsafe { core::ptr::read_volatile(a as *const u32) }
}
fn put16(a: u32, v: u16) {
    unsafe {
        core::ptr::write_volatile(a as *mut u16, v);
    }
}
const HZ: u32 = 40_500_000;
#[repr(align(32))]
struct Samples([u8; 768000]);
#[unsafe(no_mangle)]
static CHIME: Samples = Samples(*include_bytes!(concat!(env!("OUT_DIR"), "/score.pcm")));

fn intro() {
    // Channel zero, standard eight-byte pad report, one poll per field.
    put32(0xcc006400, 0x00400300);
    put32(0xcc006438, 0x80000000);
    put32(0xcc006430, 0x00f60180);
    let addr = CHIME.0.as_ptr() as u32 & 0x01ffffff;
    put32(0xcc006c00, 0);
    put16(0xcc005030, (addr >> 16) as u16);
    put16(0xcc005032, addr as u16);
    put16(0xcc005036, 0x8000 | 24000);
    let start = time();
    let mut back = false;
    let mut last = u32::MAX;
    let mut skip = None;
    loop {
        let tick = time().wrapping_sub(start) / (HZ / 60);
        if tick >= 240 {
            break;
        }
        if tick == last {
            continue;
        }
        last = tick;
        if tick > 8 && get32(0xcc006404) & 0x11000000 != 0 && skip.is_none() {
            skip = Some(tick);
            put16(0xcc005036, 0);
        }
        let mut light = (tick * 14).min(256).min((240 - tick) * 10);
        if let Some(at) = skip {
            if tick >= at + 8 {
                break;
            }
            light = light.min((at + 8 - tick) * 32);
        }
        display::present(tick, back, light);
        back = !back;
    }
    put16(0xcc005036, 0);
    put16(0xcc002002, 0);
}
#[unsafe(no_mangle)]
pub extern "C" fn boot() -> ! {
    intro();
    loop {
        if let Some(entry) = disc::load() {
            put32(0xcc006430, 0);
            unsafe {
                asm!("sync","isync","mtctr {0}","bctr",in(reg) entry, options(noreturn));
            }
        }
        // Keep the failure visible and require a new press for each retry.
        display::disc_error();
        while get32(0xcc006404) & 0x11000000 != 0 {}
        while get32(0xcc006404) & 0x11000000 == 0 {}
        put16(0xcc002002, 0);
    }
}
