//! Exception dispatch: the four priority chains (SysEnqIntRP /
//! SysDeqIntRP), the syscall handler, the root-counter / VBlank handler,
//! the default interrupt handler and the exit-from-exception hook.

use super::asm::{self, k_longjmp, k_return_from_exception};
use super::{I_MASK, I_STAT, IntRp, Tcb, cur_tcb, event, excb, r, set_cur_tcb, stdio, w};

/// Exit hook buffer (setjmp layout: ra, sp, fp, s0..s7, gp).
static mut DEFAULT_EXIT: [u32; 12] = [0; 12];
static mut EXIT_HOOK: u32 = 0;

/// ChangeClearRCnt flags (RCnt0..2, VBlank) and ChangeClearPad.
/// (Set by `reset_flags`: the kernel keeps no initialised data.)
static mut CLEAR_RCNT: [u32; 4] = [0; 4];
static mut CLEAR_PAD: u32 = 0;
/// SetIrqAutoAck mask for the default interrupt handler.
static mut AUTO_ACK: u32 = 0;

static mut SYSCALL_RP: IntRp = IntRp::empty();
static mut RCNT_RP: IntRp = IntRp::empty();
static mut DEFINT_RP: IntRp = IntRp::empty();

impl IntRp {
    const fn empty() -> Self {
        IntRp {
            next: core::ptr::null_mut(),
            handler: 0,
            verifier: 0,
            unused: 0,
        }
    }
}

#[inline(always)]
unsafe fn call0(f: u32) -> u32 {
    asm::call_user(f, 0, 0)
}

#[inline(always)]
unsafe fn call1(f: u32, a: u32) -> u32 {
    asm::call_user(f, a, 0)
}

/// Called by the exception entry with the context saved in the current
/// TCB, on the exception stack.
#[unsafe(no_mangle)]
unsafe extern "C" fn k_exception_main() -> ! {
    unsafe {
        let t = cur_tcb();
        let cause = (*t).cause;
        let code = (cause >> 2) & 0x1F;
        asm::K_USER_GP = (*t).regs[28];
        if code == 0 && cause & 0x8000_0000 == 0 {
            // A GTE command at EPC was already issued when the interrupt
            // was taken: resume after it.
            let op = core::ptr::read_volatile((*t).epc as *const u32);
            if op >> 25 == 0x25 {
                (*t).epc = (*t).epc.wrapping_add(4);
            }
        }
        let chains = excb();
        for prio in 0..4 {
            let mut e = core::ptr::read_volatile(chains.add(prio * 2)) as *mut IntRp;
            while !e.is_null() {
                let next = core::ptr::read_volatile(&raw const (*e).next);
                let verifier = (*e).verifier;
                if verifier != 0 {
                    let v = call0(verifier);
                    let handler = (*e).handler;
                    if v != 0 && handler != 0 {
                        call1(handler, v);
                    }
                }
                e = next;
            }
        }
        if code != 0 {
            let t = cur_tcb();
            match code {
                // Syscall without the syscall handler, or BREAK: skip it.
                8 | 9 => (*t).epc = (*t).epc.wrapping_add(4),
                _ => unresolved(),
            }
            k_return_from_exception();
        }
        k_longjmp(core::ptr::read_volatile(&raw const EXIT_HOOK), 1)
    }
}

/// SystemErrorUnresolvedException: report the exception and halt.
pub fn unresolved() -> ! {
    let t = cur_tcb();
    unsafe {
        stdio::puts_str("AES-PSX: unresolved exception cause=");
        stdio::put_hex((*t).cause);
        stdio::puts_str(" epc=");
        stdio::put_hex((*t).epc);
        stdio::puts_str("\n");
    }
    loop {}
}

pub unsafe extern "C" fn a_unresolved(_: u32, _: u32, _: u32, _: u32) -> u32 {
    unresolved()
}

/// SysEnqIntRP(priority, entry): insert at the head of the chain.
pub fn enqueue(priority: u32, e: *mut IntRp) {
    if priority > 3 || e.is_null() {
        return;
    }
    unsafe {
        let head = excb().add(priority as usize * 2);
        dequeue(priority, e);
        (*e).next = core::ptr::read_volatile(head) as *mut IntRp;
        core::ptr::write_volatile(head, e as u32);
    }
}

/// SysDeqIntRP(priority, entry): unlink the entry if present.
pub fn dequeue(priority: u32, e: *mut IntRp) {
    if priority > 3 || e.is_null() {
        return;
    }
    unsafe {
        let mut link = excb().add(priority as usize * 2) as *mut *mut IntRp;
        loop {
            let cur = core::ptr::read_volatile(link);
            if cur.is_null() {
                return;
            }
            if cur == e {
                core::ptr::write_volatile(link, (*cur).next);
                return;
            }
            link = &raw mut (*cur).next;
        }
    }
}

pub unsafe extern "C" fn c_enq_int_rp(p: u32, e: u32, _: u32, _: u32) -> u32 {
    enqueue(p, e as *mut IntRp);
    0
}

pub unsafe extern "C" fn c_deq_int_rp(p: u32, e: u32, _: u32, _: u32) -> u32 {
    dequeue(p, e as *mut IntRp);
    0
}

/// Boot defaults: the timer / VBlank handler and the pad driver both
/// acknowledge their interrupts; no automatic acknowledge in DefInt.
pub fn reset_flags() {
    unsafe {
        CLEAR_RCNT = [1; 4];
        CLEAR_PAD = 1;
        AUTO_ACK = 0;
    }
}

// ---- exit hook ----

pub fn set_default_exit() {
    unsafe {
        let b = &raw mut DEFAULT_EXIT as *mut u32;
        core::ptr::write_bytes(b, 0, 12);
        *b = k_return_from_exception as *const () as usize as u32;
        *b.add(1) = asm::exc_stack_top();
        *b.add(2) = asm::exc_stack_top();
        core::ptr::write_volatile(&raw mut EXIT_HOOK, b as u32);
    }
}

pub unsafe extern "C" fn b_set_default_exit(_: u32, _: u32, _: u32, _: u32) -> u32 {
    set_default_exit();
    0
}

pub unsafe extern "C" fn b_set_custom_exit(buf: u32, _: u32, _: u32, _: u32) -> u32 {
    if buf == 0 {
        set_default_exit();
    } else {
        unsafe { core::ptr::write_volatile(&raw mut EXIT_HOOK, buf) };
    }
    0
}

// ---- syscall handler (priority 0) ----

unsafe extern "C" fn sys_verify() -> u32 {
    let t = cur_tcb();
    unsafe { (((*t).cause >> 2) & 0x1F == 8) as u32 }
}

unsafe extern "C" fn sys_handle(_: u32) -> u32 {
    unsafe {
        let t: *mut Tcb = cur_tcb();
        (*t).epc = (*t).epc.wrapping_add(4);
        match (*t).regs[4] {
            0 => {}
            1 => {
                // EnterCriticalSection: returns whether IRQs were on.
                (*t).regs[2] = ((*t).sr & 0x404 == 0x404) as u32;
                (*t).sr &= !0x404;
            }
            2 => (*t).sr |= 0x404,
            3 => {
                // ChangeThreadSubFunction(tcb): the old thread resumes
                // with 1 when it is switched back to.
                let new = (*t).regs[5];
                (*t).regs[2] = 1;
                if new != 0 {
                    set_cur_tcb(new);
                }
            }
            _ => event::deliver(0xF000_0010, 0x4000),
        }
        k_return_from_exception()
    }
}

pub fn enqueue_syscall_handler(prio: u32) {
    unsafe {
        let e = &raw mut SYSCALL_RP;
        (*e).verifier = sys_verify as *const () as usize as u32;
        (*e).handler = sys_handle as *const () as usize as u32;
        enqueue(prio, e);
    }
}

pub unsafe extern "C" fn c_enqueue_syscall(p: u32, _: u32, _: u32, _: u32) -> u32 {
    enqueue_syscall_handler(p);
    0
}

// ---- root counters / VBlank (priority 1) ----

const RCNT_BITS: [u32; 4] = [0x10, 0x20, 0x40, 0x01];

unsafe extern "C" fn rcnt_verify() -> u32 {
    r(I_STAT) & r(I_MASK) & 0x71
}

/// Delivers the counter's event. A counter interrupt the kernel
/// acknowledges (ChangeClearRCnt flag set) ends the exception there:
/// lower priorities and the exit hook don't see it (as observed on the
/// original kernel); unacknowledged ones go on down the chain.
unsafe extern "C" fn rcnt_handle(bits: u32) -> u32 {
    let mut acked = false;
    for n in 0..4 {
        let bit = RCNT_BITS[n];
        if bits & bit != 0 {
            event::deliver(0xF200_0000 + n as u32, 0x0002);
            if unsafe { CLEAR_RCNT[n] } != 0 {
                w(I_STAT, !bit);
                acked = true;
            }
        }
    }
    if acked {
        unsafe { k_return_from_exception() }
    }
    0
}

pub fn enqueue_timer_and_vblank(prio: u32) {
    unsafe {
        let e = &raw mut RCNT_RP;
        (*e).verifier = rcnt_verify as *const () as usize as u32;
        (*e).handler = rcnt_handle as *const () as usize as u32;
        enqueue(prio, e);
    }
}

pub unsafe extern "C" fn c_enqueue_timer(p: u32, _: u32, _: u32, _: u32) -> u32 {
    enqueue_timer_and_vblank(p);
    0
}

/// ChangeClearRCnt(t, flag): returns the previous flag.
pub unsafe extern "C" fn c_change_clear_rcnt(t: u32, flag: u32, _: u32, _: u32) -> u32 {
    let n = (t & 3) as usize;
    unsafe {
        let old = CLEAR_RCNT[n];
        CLEAR_RCNT[n] = flag;
        old
    }
}

/// ChangeClearPad(flag).
pub unsafe extern "C" fn b_change_clear_pad(flag: u32, _: u32, _: u32, _: u32) -> u32 {
    unsafe {
        let old = CLEAR_PAD;
        CLEAR_PAD = flag;
        old
    }
}

pub fn clear_pad() -> bool {
    unsafe { core::ptr::read_volatile(&raw const CLEAR_PAD) != 0 }
}

// ---- default interrupt handler (priority 3) ----

unsafe extern "C" fn defint_verify() -> u32 {
    r(I_STAT) & r(I_MASK) & unsafe { AUTO_ACK }
}

unsafe extern "C" fn defint_handle(bits: u32) -> u32 {
    w(I_STAT, !bits);
    0
}

pub fn init_def_int(prio: u32) {
    unsafe {
        let e = &raw mut DEFINT_RP;
        (*e).verifier = defint_verify as *const () as usize as u32;
        (*e).handler = defint_handle as *const () as usize as u32;
        enqueue(prio, e);
    }
}

pub unsafe extern "C" fn c_init_def_int(p: u32, _: u32, _: u32, _: u32) -> u32 {
    init_def_int(p);
    0
}

/// SetIrqAutoAck(irq, flag): returns the previous flag.
pub unsafe extern "C" fn c_set_irq_auto_ack(irq: u32, flag: u32, _: u32, _: u32) -> u32 {
    let bit = 1u32 << (irq & 15);
    unsafe {
        let old = (AUTO_ACK & bit != 0) as u32;
        if flag != 0 {
            AUTO_ACK |= bit;
        } else {
            AUTO_ACK &= !bit;
        }
        old
    }
}
