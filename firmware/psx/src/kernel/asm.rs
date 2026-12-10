//! The kernel's assembly: vector templates, table dispatchers, exception
//! entry / return, setjmp / longjmp, syscall, the Exec trampoline, the
//! cache flush and the printf argument spill.
//!
//! TCB register area: r0..r31 at +0x08, EPC +0x88, hi +0x8C, lo +0x90,
//! SR +0x94, CAUSE +0x98. The current TCB is found through the table of
//! tables (0x108 → PCB → TCB), the way games read it.

use super::B_LEN;
use super::C_LEN;

/// The block B0h:5Bh (ChangeClearPad) points at. Game libraries locate
/// pad / card code by fixed offsets from that entry and patch or call
/// it (documented "BIOS patches"): they write at +3D8h..+4E3h,
/// +594h..+5BFh, +62Ch..+64Fh, +9C4h..+9CBh and +1988h, and call
/// +7A0h (SetPadOutput), +884h (SetPadEnableFlag), +894h
/// (ClearPadEnableFlag). The block keeps those offsets: stubs at the
/// called ones, padding at the written ones, and the kernel's exception
/// stack in +8A4h..+1980h (only written there while no exception runs).
pub const PAD_BLOCK_BYTES: usize = 0x1990;
pub const PAD_SET_OUTPUT: usize = 0x7A0;
pub const PAD_SET_ENABLE: usize = 0x884;
pub const PAD_CLEAR_ENABLE: usize = 0x894;
/// Words zeroed by the "no pad/card auto-acknowledge" patch.
pub const PAD_AUTO_ACK: usize = 0x62C;
/// The B0h and C0h function tables sit in the block's unused head
/// (+10h..+20Fh, below every patched offset).
pub const PAD_B_TABLE: usize = 0x10;
pub const PAD_C_TABLE: usize = PAD_B_TABLE + B_LEN * 4;
const _: () = assert!(PAD_C_TABLE + C_LEN * 4 <= 0x3D8);
const EXC_STACK_TOP: usize = 0x1980;

#[unsafe(no_mangle)]
static mut K_PAD_BLOCK: [u32; PAD_BLOCK_BYTES / 4] = [0; PAD_BLOCK_BYTES / 4];

#[inline(always)]
pub fn pad_block() -> *mut u32 {
    (&raw mut K_PAD_BLOCK).cast()
}

pub fn exc_stack_top() -> u32 {
    pad_block() as u32 + EXC_STACK_TOP as u32
}

unsafe extern "C" {
    pub static k_vec_templates: [u32; 16];
    pub fn k_exception_entry();
    pub fn k_return_from_exception() -> !;
    pub fn k_ret_zero() -> u32;
    pub fn k_setjmp(buf: u32) -> u32;
    pub fn k_longjmp(buf: u32, v: u32) -> !;
    pub fn k_syscall(n: u32, arg: u32) -> u32;
    pub fn k_exec_call(header: u32, argc: u32, argv: u32) -> u32;
    pub fn k_flush_cache();
    pub fn k_printf();
    pub fn k_get_conf();
    pub fn k_call_user(f: u32, a: u32, b: u32, c: u32) -> u32;
}

/// The game's $gp for callbacks: the caller's on table calls, the
/// interrupted context's in exception handling.
#[unsafe(no_mangle)]
pub static mut K_USER_GP: u32 = 0;

/// Call game code `f(a, b)` with the game's $gp.
#[inline(always)]
pub fn call_user(f: u32, a: u32, b: u32) -> u32 {
    unsafe { k_call_user(f, a, b, 0) }
}

/// Call game code `f(a, b, c)` with the game's $gp.
#[inline(always)]
pub fn call_user3(f: u32, a: u32, b: u32, c: u32) -> u32 {
    unsafe { k_call_user(f, a, b, c) }
}

core::arch::global_asm!(
    r#"
    .section .text.k_asm, "ax"
    .set noreorder
    .set noat

    # Copied to 0x80 / 0xA0 / 0xB0 / 0xC0 by install (4 words each).
    .global k_vec_templates
k_vec_templates:
    lui     $k0, %hi(k_exception_entry)
    addiu   $k0, $k0, %lo(k_exception_entry)
    jr      $k0
    nop
    lui     $t0, %hi(k_dispatch_a)
    addiu   $t0, $t0, %lo(k_dispatch_a)
    jr      $t0
    nop
    lui     $t0, %hi(k_dispatch_b)
    addiu   $t0, $t0, %lo(k_dispatch_b)
    jr      $t0
    nop
    lui     $t0, %hi(k_dispatch_c)
    addiu   $t0, $t0, %lo(k_dispatch_c)
    jr      $t0
    nop

    # Table dispatch by $t1; out-of-range numbers return 0.
k_dispatch_a:
    sltiu   $t0, $t1, 0xC0
    beqz    $t0, k_ret_zero
    sll     $t1, $t1, 2
    lui     $t0, 0x8000
    addu    $t0, $t0, $t1
    lw      $t0, 0x200($t0)
    # setjmp / longjmp work on the caller's own frame: no wrapper.
    addiu   $t2, $t1, -0x13 * 4
    sltiu   $t2, $t2, 5
    bnez    $t2, k_jump
    nop
    b       k_call_wrapped
    nop

k_dispatch_b:
    sltiu   $t0, $t1, {b_len}
    beqz    $t0, k_ret_zero
    sll     $t1, $t1, 2
    lui     $t0, %hi(K_PAD_BLOCK + {b_table})
    addu    $t0, $t0, $t1
    lw      $t0, %lo(K_PAD_BLOCK + {b_table})($t0)
    b       k_call_wrapped
    nop

k_dispatch_c:
    sltiu   $t0, $t1, {c_len}
    beqz    $t0, k_ret_zero
    sll     $t1, $t1, 2
    lui     $t0, %hi(K_PAD_BLOCK + {c_table})
    addu    $t0, $t0, $t1
    lw      $t0, %lo(K_PAD_BLOCK + {c_table})($t0)
    b       k_call_wrapped
    nop

k_jump:
    jr      $t0
    nop

    # The compiled kernel uses $gp as a scratch register, but games keep
    # their small-data base there: table calls run in a frame that saves
    # $gp / $ra (and records the caller's $gp for callbacks), with the
    # caller's stack arguments (up to 8 more words) copied along.
k_call_wrapped:
    addiu   $sp, $sp, -56
    lw      $t2, 72($sp)
    lw      $t3, 76($sp)
    sw      $t2, 16($sp)
    sw      $t3, 20($sp)
    lw      $t2, 80($sp)
    lw      $t3, 84($sp)
    sw      $t2, 24($sp)
    sw      $t3, 28($sp)
    lw      $t2, 88($sp)
    lw      $t3, 92($sp)
    sw      $t2, 32($sp)
    sw      $t3, 36($sp)
    lw      $t2, 96($sp)
    lw      $t3, 100($sp)
    sw      $t2, 40($sp)
    sw      $t3, 44($sp)
    sw      $ra, 48($sp)
    sw      $gp, 52($sp)
    lui     $t2, %hi(K_USER_GP)
    jalr    $t0
    sw      $gp, %lo(K_USER_GP)($t2)
    lw      $ra, 48($sp)
    lw      $gp, 52($sp)
    jr      $ra
    addiu   $sp, $sp, 56

    # k_call_user(f, a, b, c): call game code with the game's $gp.
    .global k_call_user
k_call_user:
    addiu   $sp, $sp, -24
    sw      $ra, 16($sp)
    move    $t9, $a0
    move    $a0, $a1
    move    $a1, $a2
    move    $a2, $a3
    lui     $t0, %hi(K_USER_GP)
    lw      $gp, %lo(K_USER_GP)($t0)
    jalr    $t9
    nop
    lw      $ra, 16($sp)
    nop
    jr      $ra
    addiu   $sp, $sp, 24

    .global k_ret_zero
k_ret_zero:
    jr      $ra
    move    $v0, $zero

    # Exception entry (C0h:06h and the 0x80 vector). Its first 14 words
    # follow the documented kernel layout because libraries rewrite them
    # in place ("missing cop0r13" patch) with the same sequence: $k0 =
    # TCB register area (TCB+8), $at/$v0/$v1/$ra saved, $v0 = CAUSE.
    # +6Ch..+9Fh is a data area other patches write to.
    .global k_exception_entry
    .p2align 4
k_exception_entry:
    nop
    nop
    addiu   $k0, $zero, 0x100
    lw      $k0, 8($k0)
    nop
    lw      $k0, 0($k0)
    nop
    addi    $k0, $k0, 8
    sw      $1, 4($k0)
    sw      $2, 8($k0)
    sw      $3, 0xC($k0)
    sw      $31, 0x7C($k0)
    mfc0    $2, $13
    nop
    j       k_exception_save
    nop
    .space  0x60
k_exception_save:
    sw      $4, 0x10($k0)
    sw      $5, 0x14($k0)
    sw      $6, 0x18($k0)
    sw      $7, 0x1C($k0)
    sw      $8, 0x20($k0)
    sw      $9, 0x24($k0)
    sw      $10, 0x28($k0)
    sw      $11, 0x2C($k0)
    sw      $12, 0x30($k0)
    sw      $13, 0x34($k0)
    sw      $14, 0x38($k0)
    sw      $15, 0x3C($k0)
    sw      $16, 0x40($k0)
    sw      $17, 0x44($k0)
    sw      $18, 0x48($k0)
    sw      $19, 0x4C($k0)
    sw      $20, 0x50($k0)
    sw      $21, 0x54($k0)
    sw      $22, 0x58($k0)
    sw      $23, 0x5C($k0)
    sw      $24, 0x60($k0)
    sw      $25, 0x64($k0)
    sw      $28, 0x70($k0)
    sw      $29, 0x74($k0)
    sw      $30, 0x78($k0)
    sw      $zero, 0($k0)
    sw      $2, 0x90($k0)
    mfhi    $k1
    sw      $k1, 0x84($k0)
    mflo    $k1
    sw      $k1, 0x88($k0)
    mfc0    $k1, $12
    nop
    sw      $k1, 0x8C($k0)
    mfc0    $k1, $14
    nop
    sw      $k1, 0x80($k0)
    la      $sp, K_PAD_BLOCK + {stack_top}
    move    $fp, $sp
    jal     k_exception_main
    nop
1:  b       1b
    nop

    # GetConf(ev, tcb, stack). Starts with lui/lw of the SetConf values
    # (+8 = stack top): a documented library patch decodes these two
    # immediates to find the values (num TCB, num EvCB, stack top).
    .global k_get_conf
k_get_conf:
    lui     $t0, %hi(K_CNF + 8)
    lw      $t1, %lo(K_CNF + 8)($t0)
    addiu   $t0, $t0, %lo(K_CNF + 8)
    lw      $t2, -8($t0)
    lw      $t3, -4($t0)
    beqz    $a0, 1f
    nop
    sw      $t3, 0($a0)
1:  beqz    $a1, 1f
    nop
    sw      $t2, 0($a1)
1:  beqz    $a2, 1f
    nop
    sw      $t1, 0($a2)
1:  jr      $ra
    nop

    # ReturnFromException: resume the current TCB's context.
    .global k_return_from_exception
k_return_from_exception:
    mtc0    $zero, $12
    nop
    nop
    lui     $k0, 0x8000
    lw      $k0, 0x108($k0)
    nop
    lw      $k0, 0($k0)
    nop
    lw      $k1, 0x8C($k0)
    nop
    mthi    $k1
    lw      $k1, 0x90($k0)
    nop
    mtlo    $k1
    lw      $1, 0x0C($k0)
    lw      $2, 0x10($k0)
    lw      $3, 0x14($k0)
    lw      $4, 0x18($k0)
    lw      $5, 0x1C($k0)
    lw      $6, 0x20($k0)
    lw      $7, 0x24($k0)
    lw      $8, 0x28($k0)
    lw      $9, 0x2C($k0)
    lw      $10, 0x30($k0)
    lw      $11, 0x34($k0)
    lw      $12, 0x38($k0)
    lw      $13, 0x3C($k0)
    lw      $14, 0x40($k0)
    lw      $15, 0x44($k0)
    lw      $16, 0x48($k0)
    lw      $17, 0x4C($k0)
    lw      $18, 0x50($k0)
    lw      $19, 0x54($k0)
    lw      $20, 0x58($k0)
    lw      $21, 0x5C($k0)
    lw      $22, 0x60($k0)
    lw      $23, 0x64($k0)
    lw      $24, 0x68($k0)
    lw      $25, 0x6C($k0)
    lw      $28, 0x78($k0)
    lw      $29, 0x7C($k0)
    lw      $30, 0x80($k0)
    lw      $31, 0x84($k0)
    lw      $k1, 0x94($k0)
    nop
    mtc0    $k1, $12
    lw      $k0, 0x88($k0)
    nop
    jr      $k0
    .word   0x42000010          # rfe

    # setjmp(buf): ra, sp, fp, s0..s7, gp. Returns 0.
    .global k_setjmp
k_setjmp:
    sw      $ra, 0x00($a0)
    sw      $sp, 0x04($a0)
    sw      $fp, 0x08($a0)
    sw      $s0, 0x0C($a0)
    sw      $s1, 0x10($a0)
    sw      $s2, 0x14($a0)
    sw      $s3, 0x18($a0)
    sw      $s4, 0x1C($a0)
    sw      $s5, 0x20($a0)
    sw      $s6, 0x24($a0)
    sw      $s7, 0x28($a0)
    sw      $gp, 0x2C($a0)
    jr      $ra
    move    $v0, $zero

    # longjmp(buf, value): resume at the setjmp point returning value.
    .global k_longjmp
k_longjmp:
    lw      $ra, 0x00($a0)
    lw      $sp, 0x04($a0)
    lw      $fp, 0x08($a0)
    lw      $s0, 0x0C($a0)
    lw      $s1, 0x10($a0)
    lw      $s2, 0x14($a0)
    lw      $s3, 0x18($a0)
    lw      $s4, 0x1C($a0)
    lw      $s5, 0x20($a0)
    lw      $s6, 0x24($a0)
    lw      $s7, 0x28($a0)
    lw      $gp, 0x2C($a0)
    jr      $ra
    move    $v0, $a1

    .global k_syscall
k_syscall:
    syscall 0
    jr      $ra
    nop

    # Exec trampoline: saves the caller's sp/fp/gp/ra/s0 in the header,
    # runs pc0(argc, argv) on the header's stack and returns 1 when the
    # program returns.
    .global k_exec_call
k_exec_call:
    sw      $sp, 0x28($a0)
    sw      $fp, 0x2C($a0)
    sw      $gp, 0x30($a0)
    sw      $ra, 0x34($a0)
    sw      $s0, 0x38($a0)
    move    $s0, $a0
    lw      $t0, 0x20($s0)
    lw      $t1, 0x24($s0)
    beqz    $t0, 1f
    addu    $t0, $t0, $t1
    move    $sp, $t0
    move    $fp, $t0
1:  lw      $gp, 0x04($s0)
    lw      $t2, 0x00($s0)
    move    $a0, $a1
    jalr    $t2
    move    $a1, $a2
    lw      $ra, 0x34($s0)
    lw      $sp, 0x28($s0)
    lw      $fp, 0x2C($s0)
    lw      $gp, 0x30($s0)
    lw      $s0, 0x38($s0)
    jr      $ra
    li      $v0, 1

    # FlushCache: invalidate the 4 KiB instruction cache with the cache
    # isolated, running uncached (KSEG1), interrupts off.
    .global k_flush_cache
k_flush_cache:
    la      $t0, 2f
    lui     $t1, 0xA000
    or      $t0, $t0, $t1
    jr      $t0
    nop
2:  mfc0    $t3, $12
    nop
    mtc0    $zero, $12
    nop
    nop
    lui     $t4, 0xFFFE
    lw      $t5, 0x130($t4)
    li      $t1, 0x804
    sw      $t1, 0x130($t4)
    lui     $t1, 0x0001
    mtc0    $t1, $12
    nop
    nop
    move    $t0, $zero
    li      $t2, 0x1000
3:  sw      $zero, 0($t0)
    addiu   $t0, $t0, 16
    bne     $t0, $t2, 3b
    nop
    mtc0    $zero, $12
    nop
    nop
    sw      $t5, 0x130($t4)
    mtc0    $t3, $12
    nop
    jr      $ra
    nop

    # printf(fmt, ...): spill $a0-$a3 into the caller's home area so the
    # format arguments are contiguous, then format from there.
    .global k_printf
k_printf:
    sw      $a0, 0x00($sp)
    sw      $a1, 0x04($sp)
    sw      $a2, 0x08($sp)
    sw      $a3, 0x0C($sp)
    j       k_printf_args
    move    $a0, $sp
"#,
    b_len = const B_LEN,
    c_len = const C_LEN,
    stack_top = const EXC_STACK_TOP,
    b_table = const PAD_B_TABLE,
    c_table = const PAD_C_TABLE,
);
