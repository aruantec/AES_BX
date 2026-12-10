//! Shared runtime for the AES-PSX kernel test programs: the entry point,
//! kernel call stubs (A0h / B0h / C0h / SYSCALL) and TTY output.

#![no_std]
#![feature(asm_experimental_arch)]

use core::panic::PanicInfo;

core::arch::global_asm!(
    r#"
    .set noreorder
    .macro KCALL name, vec, num
    .section .text.\name, "ax"
    .global \name
\name:
    li      $t2, \vec
    jr      $t2
    li      $t1, \num
    .endm

    KCALL a_todigit, 0xA0, 0x0A
    KCALL a_strtoul, 0xA0, 0x0C
    KCALL a_strtol, 0xA0, 0x0D
    KCALL a_abs, 0xA0, 0x0E
    KCALL a_atoi, 0xA0, 0x10
    KCALL a_atol, 0xA0, 0x11
    KCALL a_setjmp, 0xA0, 0x13
    KCALL a_longjmp, 0xA0, 0x14
    KCALL a_strcat, 0xA0, 0x15
    KCALL a_strncat, 0xA0, 0x16
    KCALL a_strcmp, 0xA0, 0x17
    KCALL a_strncmp, 0xA0, 0x18
    KCALL a_strcpy, 0xA0, 0x19
    KCALL a_strncpy, 0xA0, 0x1A
    KCALL a_strlen, 0xA0, 0x1B
    KCALL a_index, 0xA0, 0x1C
    KCALL a_rindex, 0xA0, 0x1D
    KCALL a_strpbrk, 0xA0, 0x20
    KCALL a_strspn, 0xA0, 0x21
    KCALL a_strcspn, 0xA0, 0x22
    KCALL a_strtok, 0xA0, 0x23
    KCALL a_strstr, 0xA0, 0x24
    KCALL a_toupper, 0xA0, 0x25
    KCALL a_tolower, 0xA0, 0x26
    KCALL a_bcopy, 0xA0, 0x27
    KCALL a_bzero, 0xA0, 0x28
    KCALL a_bcmp, 0xA0, 0x29
    KCALL a_memcpy, 0xA0, 0x2A
    KCALL a_memset, 0xA0, 0x2B
    KCALL a_memmove, 0xA0, 0x2C
    KCALL a_memcmp, 0xA0, 0x2D
    KCALL a_memchr, 0xA0, 0x2E
    KCALL a_rand, 0xA0, 0x2F
    KCALL a_srand, 0xA0, 0x30
    KCALL a_qsort, 0xA0, 0x31
    KCALL a_malloc, 0xA0, 0x33
    KCALL a_free, 0xA0, 0x34
    KCALL a_bsearch, 0xA0, 0x36
    KCALL a_calloc, 0xA0, 0x37
    KCALL a_realloc, 0xA0, 0x38
    KCALL a_init_heap, 0xA0, 0x39
    KCALL a_putchar, 0xA0, 0x3C
    KCALL a_puts, 0xA0, 0x3E
    KCALL a_printf, 0xA0, 0x3F
    KCALL a_exec, 0xA0, 0x43
    KCALL a_flush_cache, 0xA0, 0x44
    KCALL a_get_gpu_status, 0xA0, 0x4D
    KCALL a_get_conf, 0xA0, 0x9D
    KCALL a_get_system_info, 0xA0, 0xB4
    KCALL a_unknown, 0xA0, 0xBF

    KCALL b_alloc_kernel_memory, 0xB0, 0x00
    KCALL b_set_rcnt, 0xB0, 0x02
    KCALL b_get_rcnt, 0xB0, 0x03
    KCALL b_start_rcnt, 0xB0, 0x04
    KCALL b_stop_rcnt, 0xB0, 0x05
    KCALL b_deliver_event, 0xB0, 0x07
    KCALL b_open_event, 0xB0, 0x08
    KCALL b_close_event, 0xB0, 0x09
    KCALL b_wait_event, 0xB0, 0x0A
    KCALL b_test_event, 0xB0, 0x0B
    KCALL b_enable_event, 0xB0, 0x0C
    KCALL b_disable_event, 0xB0, 0x0D
    KCALL b_open_th, 0xB0, 0x0E
    KCALL b_close_th, 0xB0, 0x0F
    KCALL b_change_th, 0xB0, 0x10
    KCALL b_init_pad, 0xB0, 0x12
    KCALL b_start_pad, 0xB0, 0x13
    KCALL b_stop_pad, 0xB0, 0x14
    KCALL b_return_from_exception, 0xB0, 0x17
    KCALL b_set_default_exit, 0xB0, 0x18
    KCALL b_set_custom_exit, 0xB0, 0x19
    KCALL b_undeliver_event, 0xB0, 0x20
    KCALL b_file_open, 0xB0, 0x32
    KCALL b_firstfile, 0xB0, 0x42
    KCALL b_get_c0_table, 0xB0, 0x56
    KCALL b_get_b0_table, 0xB0, 0x57
    KCALL b_change_clear_pad, 0xB0, 0x5B

    KCALL c_enqueue_timer, 0xC0, 0x00
    KCALL c_enqueue_syscall, 0xC0, 0x01
    KCALL c_sys_init_memory, 0xC0, 0x08
    KCALL c_init_def_int, 0xC0, 0x0C
    KCALL c_sys_enq_int_rp, 0xC0, 0x02
    KCALL c_sys_deq_int_rp, 0xC0, 0x03
    KCALL c_change_clear_rcnt, 0xC0, 0x0A
    KCALL c_set_irq_auto_ack, 0xC0, 0x0D

    .section .text.syscalls, "ax"
    .global enter_critical_section
enter_critical_section:
    li      $a0, 1
    syscall 0
    jr      $ra
    nop
    .global exit_critical_section
exit_critical_section:
    li      $a0, 2
    syscall 0
    jr      $ra
    nop
    .global raw_syscall
raw_syscall:
    syscall 0
    jr      $ra
    nop
    .global get_sp
get_sp:
    jr      $ra
    move    $v0, $sp
    .global get_gp
get_gp:
    jr      $ra
    move    $v0, $gp
    # gp_memmove(dst, src, len, gp): A(2Ch) memmove called with $gp =
    # the 4th argument; returns $gp as seen after the call.
    .global gp_memmove
gp_memmove:
    addiu   $sp, $sp, -24
    sw      $ra, 16($sp)
    sw      $gp, 20($sp)
    move    $gp, $a3
    li      $t2, 0xA0
    jalr    $t2
    li      $t1, 0x2C
    move    $v0, $gp
    lw      $ra, 16($sp)
    lw      $gp, 20($sp)
    jr      $ra
    addiu   $sp, $sp, 24
    # gp_qsort(base, nel, width, gp): A(31h) qsort with $gp set and the
    # comparator cmp_gp, which records the $gp it is called with.
    .global gp_qsort
gp_qsort:
    addiu   $sp, $sp, -24
    sw      $ra, 16($sp)
    sw      $gp, 20($sp)
    move    $gp, $a3
    la      $a3, cmp_gp
    li      $t2, 0xA0
    jalr    $t2
    li      $t1, 0x31
    move    $v0, $gp
    lw      $ra, 16($sp)
    lw      $gp, 20($sp)
    jr      $ra
    addiu   $sp, $sp, 24
cmp_gp:
    lui     $t0, %hi(SEEN_GP)
    sw      $gp, %lo(SEEN_GP)($t0)
    lw      $v0, 0($a0)
    lw      $t1, 0($a1)
    nop
    jr      $ra
    subu    $v0, $v0, $t1
    .global get_sr
get_sr:
    mfc0    $v0, $12
    jr      $ra
    nop
"#
);

unsafe extern "C" {
    pub fn a_todigit(c: u32) -> u32;
    pub fn a_strtoul(s: *const u8, end: *mut *const u8, base: u32) -> u32;
    pub fn a_strtol(s: *const u8, end: *mut *const u8, base: u32) -> i32;
    pub fn a_abs(v: i32) -> i32;
    pub fn a_atoi(s: *const u8) -> i32;
    pub fn a_atol(s: *const u8) -> i32;
    pub fn a_setjmp(buf: *mut u32) -> u32;
    pub fn a_longjmp(buf: *mut u32, v: u32) -> !;
    pub fn a_strcat(d: *mut u8, s: *const u8) -> *mut u8;
    pub fn a_strncat(d: *mut u8, s: *const u8, n: u32) -> *mut u8;
    pub fn a_strcmp(a: *const u8, b: *const u8) -> i32;
    pub fn a_strncmp(a: *const u8, b: *const u8, n: u32) -> i32;
    pub fn a_strcpy(d: *mut u8, s: *const u8) -> *mut u8;
    pub fn a_strncpy(d: *mut u8, s: *const u8, n: u32) -> *mut u8;
    pub fn a_strlen(s: *const u8) -> u32;
    pub fn a_index(s: *const u8, c: u32) -> *const u8;
    pub fn a_rindex(s: *const u8, c: u32) -> *const u8;
    pub fn a_strpbrk(s: *const u8, l: *const u8) -> *const u8;
    pub fn a_strspn(s: *const u8, l: *const u8) -> u32;
    pub fn a_strcspn(s: *const u8, l: *const u8) -> u32;
    pub fn a_strtok(s: *mut u8, l: *const u8) -> *mut u8;
    pub fn a_strstr(s: *const u8, l: *const u8) -> *const u8;
    pub fn a_toupper(c: u32) -> u32;
    pub fn a_tolower(c: u32) -> u32;
    pub fn a_bcopy(s: *const u8, d: *mut u8, n: u32);
    pub fn a_bzero(d: *mut u8, n: u32);
    pub fn a_bcmp(a: *const u8, b: *const u8, n: u32) -> i32;
    pub fn a_memcpy(d: *mut u8, s: *const u8, n: u32) -> *mut u8;
    pub fn a_memset(d: *mut u8, c: u32, n: u32) -> *mut u8;
    pub fn a_memmove(d: *mut u8, s: *const u8, n: u32) -> *mut u8;
    pub fn a_memcmp(a: *const u8, b: *const u8, n: u32) -> i32;
    pub fn a_memchr(s: *const u8, c: u32, n: u32) -> *const u8;
    pub fn a_rand() -> u32;
    pub fn a_srand(seed: u32);
    pub fn a_qsort(
        base: *mut u8,
        nel: u32,
        width: u32,
        f: extern "C" fn(*const u8, *const u8) -> i32,
    );
    pub fn a_malloc(n: u32) -> *mut u8;
    pub fn a_free(p: *mut u8);
    pub fn a_bsearch(
        key: *const u8,
        base: *const u8,
        nel: u32,
        width: u32,
        f: extern "C" fn(*const u8, *const u8) -> i32,
    ) -> *const u8;
    pub fn a_calloc(a: u32, b: u32) -> *mut u8;
    pub fn a_realloc(p: *mut u8, n: u32) -> *mut u8;
    pub fn a_init_heap(addr: *mut u8, size: u32);
    pub fn a_putchar(c: u32) -> u32;
    pub fn a_puts(s: *const u8);
    pub fn a_printf(fmt: *const u8, ...) -> i32;
    pub fn a_exec(header: u32, argc: u32, argv: u32) -> u32;
    pub fn a_flush_cache();
    pub fn a_get_gpu_status() -> u32;
    pub fn a_get_conf(ev: *mut u32, tcb: *mut u32, stack: *mut u32);
    pub fn a_get_system_info(i: u32) -> u32;
    pub fn a_unknown() -> u32;

    pub fn b_alloc_kernel_memory(n: u32) -> u32;
    pub fn b_set_rcnt(t: u32, target: u32, flag: u32) -> u32;
    pub fn b_get_rcnt(t: u32) -> u32;
    pub fn b_start_rcnt(t: u32) -> u32;
    pub fn b_stop_rcnt(t: u32) -> u32;
    pub fn b_deliver_event(class: u32, spec: u32);
    pub fn b_open_event(class: u32, spec: u32, mode: u32, func: u32) -> u32;
    pub fn b_close_event(e: u32) -> u32;
    pub fn b_wait_event(e: u32) -> u32;
    pub fn b_test_event(e: u32) -> u32;
    pub fn b_enable_event(e: u32) -> u32;
    pub fn b_disable_event(e: u32) -> u32;
    pub fn b_open_th(pc: u32, sp: u32, gp: u32) -> u32;
    pub fn b_close_th(h: u32) -> u32;
    pub fn b_change_th(h: u32) -> u32;
    pub fn b_init_pad(b1: *mut u8, s1: u32, b2: *mut u8, s2: u32) -> u32;
    pub fn b_start_pad() -> u32;
    pub fn b_stop_pad() -> u32;
    pub fn b_return_from_exception() -> !;
    pub fn b_set_default_exit();
    pub fn b_set_custom_exit(buf: *mut u32);
    pub fn b_undeliver_event(class: u32, spec: u32);
    pub fn b_file_open(name: *const u8, mode: u32) -> i32;
    pub fn b_firstfile(name: *const u8, dirent: *mut u8) -> u32;
    pub fn b_get_c0_table() -> *mut u32;
    pub fn b_get_b0_table() -> *mut u32;
    pub fn b_change_clear_pad(flag: u32) -> u32;

    pub fn c_enqueue_timer(prio: u32) -> u32;
    pub fn c_enqueue_syscall(prio: u32) -> u32;
    pub fn c_sys_init_memory(addr: u32, size: u32) -> u32;
    pub fn c_init_def_int(prio: u32) -> u32;
    pub fn c_sys_enq_int_rp(prio: u32, e: *mut IntRp) -> u32;
    pub fn c_sys_deq_int_rp(prio: u32, e: *mut IntRp) -> u32;
    pub fn c_change_clear_rcnt(t: u32, flag: u32) -> u32;
    pub fn c_set_irq_auto_ack(irq: u32, flag: u32) -> u32;

    pub fn enter_critical_section() -> u32;
    pub fn exit_critical_section();
    pub fn raw_syscall(n: u32) -> u32;
    pub fn get_sp() -> u32;
    pub fn get_gp() -> u32;
    pub fn get_sr() -> u32;
    pub fn gp_memmove(d: *mut u8, s: *const u8, n: u32, gp: u32) -> u32;
    pub fn gp_qsort(base: *mut u32, nel: u32, width: u32, gp: u32) -> u32;
}

/// $gp seen by the qsort comparator of `gp_qsort`.
#[unsafe(no_mangle)]
pub static mut SEEN_GP: u32 = 0;

#[repr(C)]
pub struct IntRp {
    pub next: *mut IntRp,
    pub handler: u32,
    pub verifier: u32,
    pub unused: u32,
}

/// Define the program entry: clear BSS, run `main`, then idle.
#[macro_export]
macro_rules! entry {
    ($main:path) => {
        core::arch::global_asm!(
            r#"
            .section .text.start, "ax"
            .set noreorder
            .global _start
        _start:
            la      $t0, __bss_start
            la      $t1, __bss_end
        1:  beq     $t0, $t1, 2f
            nop
            sw      $zero, 0($t0)
            b       1b
            addiu   $t0, $t0, 4
        2:  j       {main}
            nop
        "#,
            main = sym $main,
        );
    };
}

pub fn putc(c: u8) {
    unsafe { core::ptr::write_volatile(0x1F80_2023 as *mut u8, c) }
}

pub fn print(s: &str) {
    for b in s.bytes() {
        putc(b);
    }
}

pub fn print_hex(v: u32) {
    for i in (0..8).rev() {
        let d = ((v >> (i * 4)) & 15) as u8;
        putc(if d < 10 { b'0' + d } else { b'A' - 10 + d });
    }
}

pub fn print_dec(v: u32) {
    let mut buf = [0u8; 10];
    let mut n = 0;
    let mut v = v;
    loop {
        buf[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while n > 0 {
        n -= 1;
        putc(buf[n]);
    }
}

pub static mut PASS: u32 = 0;
pub static mut FAIL: u32 = 0;

/// Record one check: prints "FAIL <name> (<value>)" on failure.
pub fn check(name: &str, ok: bool, value: u32) {
    unsafe {
        if ok {
            PASS += 1;
        } else {
            FAIL += 1;
            print("FAIL ");
            print(name);
            print(" (");
            print_hex(value);
            print(")\n");
        }
    }
}

pub fn read(addr: u32) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

pub fn write(addr: u32, v: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, v) }
}

/// C string literal helper.
#[macro_export]
macro_rules! c {
    ($s:expr) => {
        concat!($s, "\0").as_ptr()
    };
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    print("test panic\n");
    loop {}
}
