//! Program loading and starting (Load / LoadTest / Exec / LoadExec),
//! FlushCache, the configuration calls and small system functions.

use super::{asm, call_b, r, stdio, w};

/// B0h file functions (FileOpen = B(32h) ...).
const B_OPEN: usize = 0x32;
const B_READ: usize = 0x34;
const B_CLOSE: usize = 0x36;

pub fn flush_cache() {
    unsafe { asm::k_flush_cache() }
}

pub unsafe extern "C" fn a_flush_cache(_: u32, _: u32, _: u32, _: u32) -> u32 {
    flush_cache();
    0
}

/// Exec(header, argc, argv): clear the program's BSS, then run it on
/// its own stack / gp. Returns 1 when the program returns.
pub fn exec(h: u32, argc: u32, argv: u32) -> u32 {
    let (b_addr, b_size) = (r(h + 0x18), r(h + 0x1C));
    if b_size != 0 {
        unsafe { core::ptr::write_bytes(b_addr as *mut u8, 0, b_size as usize) };
    }
    unsafe { asm::k_exec_call(h, argc, argv) }
}

pub unsafe extern "C" fn a_exec(h: u32, argc: u32, argv: u32, _: u32) -> u32 {
    exec(h, argc, argv)
}

/// Read the PS-X EXE header of `name` into `hdr` (0x3C bytes from
/// offset 0x10), leaving the file open at offset 0x800. Returns the fd.
fn open_exe(name: u32, hdr: u32) -> Option<u32> {
    let fd = call_b(B_OPEN, name, 1, 0, 0);
    if (fd as i32) < 0 {
        return None;
    }
    let mut head = [0u32; 0x200];
    let got = call_b(B_READ, fd, head.as_mut_ptr() as u32, 0x800, 0);
    if got != 0x800
        || head[0] != u32::from_le_bytes(*b"PS-X")
        || head[1] != u32::from_le_bytes(*b" EXE")
    {
        call_b(B_CLOSE, fd, 0, 0, 0);
        return None;
    }
    for i in 0..15 {
        w(hdr + i * 4, head[4 + i as usize]);
    }
    Some(fd)
}

/// LoadTest(name, header): header only; returns pc0 (0 on failure).
pub unsafe extern "C" fn a_load_test(name: u32, hdr: u32, _: u32, _: u32) -> u32 {
    match open_exe(name, hdr) {
        Some(fd) => {
            call_b(B_CLOSE, fd, 0, 0, 0);
            r(hdr)
        }
        None => 0,
    }
}

/// Load(name, header): header + program text; returns 1 on success.
pub unsafe extern "C" fn a_load(name: u32, hdr: u32, _: u32, _: u32) -> u32 {
    let Some(fd) = open_exe(name, hdr) else {
        return 0;
    };
    let (t_addr, t_size) = (r(hdr + 0x08), r(hdr + 0x0C));
    let got = call_b(B_READ, fd, t_addr, t_size, 0);
    call_b(B_CLOSE, fd, 0, 0, 0);
    flush_cache();
    (got == t_size) as u32
}

static mut LOADEXEC_HDR: [u32; 15] = [0; 15];

/// LoadExec(name, stackbase, stackoffset).
pub unsafe extern "C" fn a_load_exec(name: u32, sp: u32, sp_off: u32, _: u32) -> u32 {
    let h = (&raw mut LOADEXEC_HDR) as u32;
    if unsafe { a_load(name, h, 0, 0) } == 0 {
        return 0;
    }
    w(h + 0x20, sp);
    w(h + 0x24, sp_off);
    super::enter_critical();
    exec(h, 1, 0)
}

pub unsafe extern "C" fn a_set_conf(ev: u32, tcb: u32, stack: u32, _: u32) -> u32 {
    super::set_conf(ev, tcb, stack);
    0
}

/// SetMem(megabytes): 2 or 8 MiB RAM window.
pub unsafe extern "C" fn a_set_mem(mb: u32, _: u32, _: u32, _: u32) -> u32 {
    let v = match mb {
        2 => 0x0888,
        8 => 0x0B88,
        _ => return 0,
    };
    w(0x1F80_1060, v);
    w(0x8000_0060, mb);
    0
}

/// GetSysSp: the kernel's exception stack.
pub unsafe extern "C" fn a_get_sys_sp(_: u32, _: u32, _: u32, _: u32) -> u32 {
    asm::exc_stack_top()
}

static VERSION: [u8; 8] = *b"AES-PSX\0";

/// GetSystemInfo(index): 0 = BIOS date (BCD), 2 = RAM KiB, 5 = version
/// string; others 0.
pub unsafe extern "C" fn a_get_system_info(i: u32, _: u32, _: u32, _: u32) -> u32 {
    match i {
        0 => 0x2026_1209,
        2 => r(0x8000_0060) * 1024,
        5 => VERSION.as_ptr() as u32,
        _ => 0,
    }
}

pub unsafe extern "C" fn a_exit(code: u32, _: u32, _: u32, _: u32) -> u32 {
    stdio::puts_str("AES-PSX: exit ");
    stdio::put_hex(code);
    stdio::puts_str("\n");
    loop {}
}

pub unsafe extern "C" fn a_system_error(kind: u32, code: u32, _: u32, _: u32) -> u32 {
    stdio::puts_str("AES-PSX: system error ");
    stdio::put_hex(kind);
    stdio::puts_str(" ");
    stdio::put_hex(code);
    stdio::puts_str("\n");
    loop {}
}

/// _boot: restart from the reset vector.
pub unsafe extern "C" fn a_boot(_: u32, _: u32, _: u32, _: u32) -> u32 {
    unsafe { core::mem::transmute::<usize, extern "C" fn() -> !>(0xBFC0_0000)() }
}

// A(00h..09h): the file functions route to the B0h table (B(32h..3Bh)).
macro_rules! via_b {
    ($($name:ident = $n:expr;)*) => {$(
        pub unsafe extern "C" fn $name(a: u32, b: u32, c: u32, d: u32) -> u32 {
            call_b($n, a, b, c, d)
        }
    )*};
}

via_b! {
    a_file_open = 0x32;
    a_file_seek = 0x33;
    a_file_read = 0x34;
    a_file_write = 0x35;
    a_file_close = 0x36;
    a_file_ioctl = 0x37;
    a_file_get_device_flag = 0x39;
    a_file_getc = 0x3A;
    a_file_putc = 0x3B;
}
