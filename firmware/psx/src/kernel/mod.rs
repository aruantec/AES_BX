//! The kernel: exception handling, the A0/B0/C0 function tables, events,
//! threads, interrupt queues, root counters, the heap and libc functions.
//!
//! This module's `pub` API below is the contract the device drivers
//! (`crate::devices`) build on — keep the signatures.
//!
//! Low RAM layout written by [`install`] (the documented kernel area):
//! 0x060 RAM size, 0x080 exception vector, 0x0A0/0x0B0/0x0C0 call
//! vectors, 0x100 table of tables, 0x180 boot argument, 0x200 the A0h
//! function table (0xC0 entries). The B0h / C0h tables, the control
//! blocks and the exception stack live in the kernel's own data.

mod asm;
mod event;
mod exc;
mod gpu;
mod heap;
mod libc;
mod loader;
mod stdio;
mod tables;

use crate::hw;

/// A kernel table entry: the MIPS O32 call with arguments in $a0-$a3
/// (more on the caller's stack) and the result in $v0.
pub type KFn = unsafe extern "C" fn(u32, u32, u32, u32) -> u32;

/// An interrupt-queue entry as games build them for SysEnqIntRP: next
/// pointer, second-level handler (runs with the IRQ acknowledged),
/// verifier (returns non-zero when its device raised the interrupt),
/// unused word.
#[repr(C)]
pub struct IntRp {
    pub next: *mut IntRp,
    pub handler: u32,
    pub verifier: u32,
    pub unused: u32,
}

/// Thread control block (0xC0 bytes, the documented layout).
#[repr(C)]
pub struct Tcb {
    pub status: u32,
    pub mode: u32,
    /// r0..r31 as saved on exception entry.
    pub regs: [u32; 32],
    pub epc: u32,
    pub hi: u32,
    pub lo: u32,
    pub sr: u32,
    pub cause: u32,
    pub unused: [u32; 9],
}

/// Event control block (0x1C bytes, the documented layout).
#[repr(C)]
pub struct EvCb {
    pub class: u32,
    pub status: u32,
    pub spec: u32,
    pub mode: u32,
    pub func: u32,
    pub unused: [u32; 2],
}

/// TCB status values.
pub const TCB_FREE: u32 = 0x1000;
pub const TCB_USED: u32 = 0x4000;
/// EvCB status values.
pub const EV_FREE: u32 = 0;
pub const EV_DISABLED: u32 = 0x1000;
pub const EV_ENABLED: u32 = 0x2000;
pub const EV_READY: u32 = 0x4000;
/// EvCB modes: run the callback / mark the event ready.
pub const EV_MODE_CALLBACK: u32 = 0x1000;
pub const EV_MODE_READY: u32 = 0x2000;

pub const I_STAT: u32 = 0x1F80_1070;
pub const I_MASK: u32 = 0x1F80_1074;

/// Low-RAM addresses (KSEG0).
pub const A_TABLE: u32 = 0x8000_0200;
pub const A_LEN: usize = 0xC0;
pub const B_LEN: usize = 0x60;
pub const C_LEN: usize = 0x20;
const TOT: u32 = 0x8000_0100;
/// Cache control register (KSEG2).
pub const CACHE_CONTROL: u32 = 0xFFFE_0130;

/// Upper bounds for SetConf (SYSTEM.CNF EVENT / TCB).
pub const MAX_EVCB: usize = 64;
pub const MAX_TCB: usize = 16;
const FCB_SIZE: usize = 0x2C;
const FCB_COUNT: usize = 16;
const DCB_SIZE: usize = 0x50;
const DCB_COUNT: usize = 10;
/// Default stack top for a booted program (SYSTEM.CNF STACK default).
pub const DEFAULT_STACK: u32 = 0x801F_FF00;

/// The kernel heap (SysInitMemory at boot): the documented free kernel
/// RAM. The control blocks (ExCB, PCB, TCBs, EvCBs, FCBs, DCBs) are
/// allocated there and found only through the table of tables, the way
/// games see (and sometimes rebuild) them: library code re-creates them
/// with SysInitMemory + alloc_kernel_memory inside this same area.
pub const KERNEL_HEAP: u32 = 0x8000_E000;
pub const KERNEL_HEAP_SIZE: u32 = 0x2000;

// The kernel keeps no initialised data (everything is set up by
// install), so nothing depends on the ROM copy of .data.
/// SetConf values: number of TCBs, number of EvCBs, stack top (this
/// order: a documented library patch writes them directly, found
/// through GetConf's code).
#[unsafe(no_mangle)]
static mut K_CNF: [u32; 3] = [0; 3];
/// SetPadEnableFlag / ClearPadEnableFlag (pad block +884h / +894h).
#[unsafe(no_mangle)]
static mut K_PAD_ENABLE: u32 = 0;

#[inline(always)]
fn w(addr: u32, v: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, v) }
}

#[inline(always)]
fn r(addr: u32) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// COP0 status register.
#[inline(always)]
pub fn get_sr() -> u32 {
    let v: u32;
    unsafe { core::arch::asm!("mfc0 {0}, $12", "nop", out(reg) v) };
    v
}

#[inline(always)]
pub fn set_sr(v: u32) {
    unsafe { core::arch::asm!("mtc0 {0}, $12", "nop", "nop", in(reg) v) }
}

/// The current thread's TCB (through the PCB, as games see it).
#[inline(always)]
pub fn cur_tcb() -> *mut Tcb {
    r(r(TOT + 0x08)) as *mut Tcb
}

pub(crate) fn tcb_base() -> *mut Tcb {
    r(TOT + 0x10) as *mut Tcb
}

pub(crate) fn tcb_count() -> usize {
    (r(TOT + 0x14) / 0xC0) as usize
}

pub(crate) fn evcb_base() -> *mut EvCb {
    r(TOT + 0x20) as *mut EvCb
}

pub(crate) fn evcb_count() -> usize {
    (r(TOT + 0x24) / 0x1C) as usize
}

pub(crate) fn set_cur_tcb(t: u32) {
    w(r(TOT + 0x08), t)
}

/// File control blocks (16 x 0x2C bytes) the table of tables points at.
#[allow(dead_code)]
pub fn fcb_table() -> *mut u8 {
    r(TOT + 0x40) as *mut u8
}

/// Device control blocks (10 x 0x50 bytes) the table of tables points at.
#[allow(dead_code)]
pub fn dcb_table() -> *mut u8 {
    r(TOT + 0x50) as *mut u8
}

/// The B0h / C0h tables live in the pad block's free head (see asm).
pub(crate) fn b_table() -> *mut u32 {
    unsafe { asm::pad_block().add(asm::PAD_B_TABLE / 4) }
}

pub(crate) fn c_table() -> *mut u32 {
    unsafe { asm::pad_block().add(asm::PAD_C_TABLE / 4) }
}

/// Calls from the ROM-resident boot code into the RAM kernel (and back)
/// cannot use `jal` (it keeps the caller's upper address bits), so the
/// public entry points are inline shims that call through a pointer.
#[inline(always)]
fn far<T: Copy>(f: T) -> T {
    unsafe { core::ptr::read_volatile(&f) }
}

pub(crate) fn excb() -> *mut u32 {
    r(TOT) as *mut u32
}

/// Install the vectors and tables into low RAM.
#[inline(always)]
pub fn install() {
    far(install_impl as fn())()
}

fn install_impl() {
    set_sr(get_sr() & !1);
    let mut a = 0x8000_0000u32;
    while a < 0x8000_0200 {
        w(a, 0);
        a += 4;
    }
    w(0x8000_0060, 2);
    w(0x8000_0064, 0);
    if heap::kernel_data_end() > KERNEL_HEAP {
        hw::tty(
            "AES-PSX: kernel data overlaps the kernel heap
",
        );
    }
    unsafe {
        K_CNF = [4, 16, DEFAULT_STACK];
        K_PAD_ENABLE = 1;
    }
    exc::reset_flags();
    libc::reset_seed();
    init_pad_block();
    far(tables::fill_defaults as fn())();
    tables::write_vectors();
    init_kernel_variables(false);
    exc::set_default_exit();
    exc::enqueue_syscall_handler(0);
    exc::enqueue_timer_and_vblank(1);
    exc::init_def_int(3);
    w(I_MASK, 0);
    w(I_STAT, 0);
    // Cache control (BIU): instruction cache and scratchpad on, the
    // documented normal setting. Without it all code runs uncached.
    w(CACHE_CONTROL, 0x0001_E988);
    loader::flush_cache();
    // Leave the boot exception vector, enable IRQs (all still masked
    // in I_MASK) with COP2 usable.
    set_sr((get_sr() & !(1 << 22)) | 0x4000_0401);
    // Documented marker, written last: the kernel is in place.
    w(0x8000_0068, 0xFF);
}

/// SysInitMemory + SysInitKernelVariables: re-create the kernel heap
/// and allocate the control blocks for the SetConf counts (thread 0 is
/// the running one), then point the table of tables at them. With
/// `keep_chains` the installed interrupt / exception handlers survive.
pub(crate) fn init_kernel_variables(keep_chains: bool) {
    let mut chains = [0u32; 8];
    let old = excb();
    if keep_chains && !old.is_null() {
        for (i, c) in chains.iter_mut().enumerate() {
            *c = unsafe { old.add(i).read_volatile() };
        }
    }
    // The device control blocks the drivers filled in survive too.
    let mut dcbs = [0u32; DCB_SIZE * DCB_COUNT / 4];
    let old_dcb = dcb_table() as *const u32;
    if keep_chains && !old_dcb.is_null() {
        for (i, d) in dcbs.iter_mut().enumerate() {
            *d = unsafe { old_dcb.add(i).read_volatile() };
        }
    }
    let (n_tcb, n_ev) = unsafe {
        (
            K_CNF[0].clamp(1, MAX_TCB as u32),
            K_CNF[1].clamp(1, MAX_EVCB as u32),
        )
    };
    heap::init_kernel_heap();
    let blocks = [
        (0x00, 0x20),
        (0x08, 4),
        (0x10, n_tcb * 0xC0),
        (0x20, n_ev * 0x1C),
        (0x40, (FCB_SIZE * FCB_COUNT) as u32),
        (0x50, (DCB_SIZE * DCB_COUNT) as u32),
    ];
    let mut o = 0;
    while o < 0x58 {
        w(TOT + o, 0);
        o += 4;
    }
    for (slot, size) in blocks {
        let p = heap::kalloc(size);
        unsafe { core::ptr::write_bytes(p as *mut u8, 0, size as usize) };
        w(TOT + slot, p);
        w(TOT + slot + 4, size);
    }
    let dcb = dcb_table() as *mut u32;
    for (i, d) in dcbs.iter().enumerate() {
        unsafe { dcb.add(i).write_volatile(*d) };
    }
    let ex = excb();
    for (i, c) in chains.iter().enumerate() {
        unsafe { ex.add(i).write_volatile(*c) };
    }
    let t = tcb_base();
    for i in 0..n_tcb as usize {
        unsafe { (*t.add(i)).status = TCB_FREE };
    }
    unsafe {
        (*t).status = TCB_USED;
        (*t).sr = 0x4000_0404;
    }
    w(r(TOT + 0x08), t as u32);
}

/// Put `f` into slot `n` of the A0h / B0h / C0h function table.
#[inline(always)]
pub fn set_a(n: usize, f: KFn) {
    far(set_a_impl as fn(usize, KFn))(n, f)
}

fn set_a_impl(n: usize, f: KFn) {
    if n < A_LEN {
        w(A_TABLE + 4 * n as u32, f as usize as u32);
    }
}

#[inline(always)]
pub fn set_b(n: usize, f: KFn) {
    far(set_b_impl as fn(usize, KFn))(n, f)
}

fn set_b_impl(n: usize, f: KFn) {
    if n < B_LEN {
        unsafe { b_table().add(n).write_volatile(f as usize as u32) }
    }
}

#[inline(always)]
pub fn set_c(n: usize, f: KFn) {
    far(set_c_impl as fn(usize, KFn))(n, f)
}

fn set_c_impl(n: usize, f: KFn) {
    if n < C_LEN {
        unsafe { c_table().add(n).write_volatile(f as usize as u32) }
    }
}

/// Read back a table slot (the address currently installed).
#[allow(dead_code)]
pub fn get_a(n: usize) -> u32 {
    if n < A_LEN {
        r(A_TABLE + 4 * n as u32)
    } else {
        0
    }
}

pub fn get_b(n: usize) -> u32 {
    if n < B_LEN {
        unsafe { b_table().add(n).read_volatile() }
    } else {
        0
    }
}

/// Call the function currently installed in B0h slot `n`.
pub(crate) fn call_b(n: usize, a0: u32, a1: u32, a2: u32, a3: u32) -> u32 {
    let f = get_b(n);
    if f == 0 {
        return 0;
    }
    unsafe { core::mem::transmute::<usize, KFn>(f as usize)(a0, a1, a2, a3) }
}

/// DeliverEvent(class, spec): mark matching enabled events ready / run
/// their handlers (the event classes and specs are the documented ones).
#[inline(always)]
pub fn deliver_event(class: u32, spec: u32) {
    far(deliver_event_impl as fn(u32, u32))(class, spec)
}

fn deliver_event_impl(class: u32, spec: u32) {
    event::deliver(class, spec);
}

/// SysEnqIntRP / SysDeqIntRP for kernel-internal drivers.
#[inline(always)]
pub fn enqueue_int(priority: u32, entry: *mut IntRp) {
    far(enqueue_int_impl as fn(u32, *mut IntRp))(priority, entry)
}

fn enqueue_int_impl(priority: u32, entry: *mut IntRp) {
    exc::enqueue(priority, entry);
}

#[inline(always)]
pub fn dequeue_int(priority: u32, entry: *mut IntRp) {
    far(dequeue_int_impl as fn(u32, *mut IntRp))(priority, entry)
}

fn dequeue_int_impl(priority: u32, entry: *mut IntRp) {
    exc::dequeue(priority, entry);
}

/// EnterCriticalSection / ExitCriticalSection (SYSCALL 1 / 2) for
/// kernel-side code running outside exception context. Returns whether
/// interrupts were enabled before.
#[inline(always)]
pub fn enter_critical() -> bool {
    far(enter_critical_impl as fn() -> bool)()
}

fn enter_critical_impl() -> bool {
    unsafe { asm::k_syscall(1, 0) != 0 }
}

#[allow(dead_code)]
#[inline(always)]
pub fn exit_critical() {
    far(exit_critical_impl as fn())()
}

fn exit_critical_impl() {
    unsafe {
        asm::k_syscall(2, 0);
    }
}

/// Start a loaded program the way Exec (A0h:43h) does: set up its
/// stack / gp / bss as the PS-X EXE header says and jump to it.
/// `header` points at the 0x3C-byte exec header (pc0, gp0, t_addr...).
/// With s_addr = 0 the stack comes from SetConf (SYSTEM.CNF STACK).
#[inline(always)]
pub fn exec(header: u32, argc: u32, argv: u32) -> ! {
    far(exec_impl as fn(u32, u32, u32) -> !)(header, argc, argv)
}

fn exec_impl(header: u32, argc: u32, argv: u32) -> ! {
    set_sr(get_sr() & !1);
    if r(header + 0x20) == 0 {
        w(header + 0x20, unsafe { K_CNF[2] });
        w(header + 0x24, 0);
    }
    w(I_STAT, 0);
    // Programs start inside a critical section (IEc clear); their
    // runtime opens it with ExitCriticalSection.
    set_sr((get_sr() & !(1 << 22) & !1) | 0x4000_0400);
    loader::exec(header, argc, argv);
    hw::tty("AES-PSX: program returned\n");
    loop {}
}

/// Set up the kernel's thread control blocks / event control blocks
/// from SYSTEM.CNF's TCB / EVENT counts (SetConf). Zero keeps the
/// defaults (16 events, 4 threads, stack 0x801FFF00).
#[inline(always)]
pub fn set_conf(events: u32, tcbs: u32, stack: u32) {
    far(set_conf_impl as fn(u32, u32, u32))(events, tcbs, stack)
}

fn set_conf_impl(events: u32, tcbs: u32, stack: u32) {
    unsafe {
        K_CNF = [
            if tcbs == 0 {
                4
            } else {
                tcbs.min(MAX_TCB as u32)
            },
            if events == 0 {
                16
            } else {
                events.min(MAX_EVCB as u32)
            },
            if stack == 0 { DEFAULT_STACK } else { stack },
        ];
    }
    init_kernel_variables(true);
}

/// GetConf: the values SetConf stored (events, threads, stack top).
#[allow(dead_code)]
#[inline(always)]
pub fn get_conf() -> (u32, u32, u32) {
    far(get_conf_impl as fn() -> (u32, u32, u32))()
}

#[allow(dead_code)]
fn get_conf_impl() -> (u32, u32, u32) {
    unsafe { (K_CNF[1], K_CNF[0], K_CNF[2]) }
}

/// ChangeClearRCnt(t, flag) for drivers: whether the root-counter /
/// VBlank handler acknowledges counter `t` (and ends the exception).
/// Returns the previous flag.
#[inline(always)]
pub fn change_clear_rcnt(t: u32, flag: u32) -> u32 {
    far(change_clear_rcnt_impl as fn(u32, u32) -> u32)(t, flag)
}

fn change_clear_rcnt_impl(t: u32, flag: u32) -> u32 {
    unsafe { exc::c_change_clear_rcnt(t, flag, 0, 0) }
}

/// Whether the pad driver should acknowledge VBlank (ChangeClearPad).
#[inline(always)]
pub fn pad_clears_vblank() -> bool {
    far(pad_clears_vblank_impl as fn() -> bool)()
}

fn pad_clears_vblank_impl() -> bool {
    // Libraries that take over the VBlank acknowledge either call
    // ChangeClearPad(0) or zero the pad block's auto-acknowledge code.
    exc::clear_pad() && unsafe { asm::pad_block().add(asm::PAD_AUTO_ACK / 4).read_volatile() } != 0
}

/// Call game code `f(a, b)` (an event / driver callback) with the
/// game's $gp: the compiled kernel uses $gp as a scratch register, while
/// game code addresses its small data through it.
#[allow(dead_code)]
#[inline(always)]
pub fn call_user(f: u32, a: u32, b: u32) -> u32 {
    far(asm::call_user as fn(u32, u32, u32) -> u32)(f, a, b)
}

/// `call_user` with three arguments (device control block functions).
#[inline(always)]
pub fn call_user3(f: u32, a: u32, b: u32, c: u32) -> u32 {
    far(asm::call_user3 as fn(u32, u32, u32, u32) -> u32)(f, a, b, c)
}

/// The pad enable flag games set / clear through the pad block's
/// SetPadEnableFlag (+884h, after StartPad) and ClearPadEnableFlag
/// (+894h, before StopPad). Set at boot.
#[allow(dead_code)]
#[inline(always)]
pub fn pad_enable_flag() -> bool {
    unsafe { core::ptr::read_volatile(&raw const K_PAD_ENABLE) != 0 }
}

/// Fill the pad block: the ChangeClearPad stub, the called helpers and
/// non-zero marker words where the auto-acknowledge patch writes.
fn init_pad_block() {
    let b = asm::pad_block();
    let put = |off: usize, words: &[u32]| {
        for (i, &v) in words.iter().enumerate() {
            unsafe { b.add(off / 4 + i).write_volatile(v) };
        }
    };
    let hi = |a: u32| (a.wrapping_add(0x8000) >> 16) & 0xFFFF;
    let lo = |a: u32| a & 0xFFFF;
    const JR_RA: u32 = 0x03E0_0008;
    const NOP: u32 = 0;
    let ccp = exc::b_change_clear_pad as *const () as u32;
    // lui t0,hi; addiu t0,t0,lo; jr t0; nop
    put(
        0,
        &[
            0x3C08_0000 | hi(ccp),
            0x2508_0000 | lo(ccp),
            0x0100_0008,
            NOP,
        ],
    );
    // SetPadOutput: nothing to drive, returns 0.
    put(asm::PAD_SET_OUTPUT, &[JR_RA, 0x0000_1021]);
    let f = (&raw mut K_PAD_ENABLE) as u32;
    // lui t1,hi; addiu t0,zero,1; jr ra; sw t0,lo(t1)
    put(
        asm::PAD_SET_ENABLE,
        &[0x3C09_0000 | hi(f), 0x2408_0001, JR_RA, 0xAD28_0000 | lo(f)],
    );
    // lui t1,hi; jr ra; sw zero,lo(t1); nop
    put(
        asm::PAD_CLEAR_ENABLE,
        &[0x3C09_0000 | hi(f), JR_RA, 0xAD20_0000 | lo(f), NOP],
    );
    put(asm::PAD_AUTO_ACK, &[1; 9]);
}
