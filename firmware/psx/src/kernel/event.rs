//! Events (EvCB), threads (TCB) and the root counters.

use super::*;

#[inline(always)]
fn ev(i: usize) -> *mut EvCb {
    unsafe { evcb_base().add(i) }
}

#[inline(always)]
fn status(e: *mut EvCb) -> u32 {
    unsafe { core::ptr::read_volatile(&raw const (*e).status) }
}

#[inline(always)]
fn set_status(e: *mut EvCb, v: u32) {
    unsafe { core::ptr::write_volatile(&raw mut (*e).status, v) }
}

/// Event descriptor (F1000000h + index) → EvCB.
fn lookup(desc: u32) -> Option<*mut EvCb> {
    let i = (desc & 0xFFFF) as usize;
    if desc & 0xFFFF_0000 != 0xF100_0000 && desc >> 16 != 0 {
        return None;
    }
    if i < evcb_count() { Some(ev(i)) } else { None }
}

/// DeliverEvent(class, spec).
pub fn deliver(class: u32, spec: u32) {
    for i in 0..evcb_count() {
        let e = ev(i);
        unsafe {
            if status(e) != EV_ENABLED || (*e).class != class || (*e).spec != spec {
                continue;
            }
            match (*e).mode {
                EV_MODE_READY => set_status(e, EV_READY),
                EV_MODE_CALLBACK => {
                    let f = (*e).func;
                    if f != 0 {
                        asm::call_user(f, 0, 0);
                    }
                }
                _ => {}
            }
        }
    }
}

pub unsafe extern "C" fn b_deliver_event(class: u32, spec: u32, _: u32, _: u32) -> u32 {
    deliver(class, spec);
    0
}

/// UnDeliverEvent(class, spec): ready events go back to enabled.
pub unsafe extern "C" fn b_undeliver_event(class: u32, spec: u32, _: u32, _: u32) -> u32 {
    for i in 0..evcb_count() {
        let e = ev(i);
        unsafe {
            if status(e) == EV_READY
                && (*e).mode == EV_MODE_READY
                && (*e).class == class
                && (*e).spec == spec
            {
                set_status(e, EV_ENABLED);
            }
        }
    }
    0
}

pub fn free_evcb_slot() -> Option<usize> {
    (0..evcb_count()).find(|&i| status(ev(i)) == EV_FREE)
}

pub unsafe extern "C" fn c_free_evcb_slot(_: u32, _: u32, _: u32, _: u32) -> u32 {
    free_evcb_slot().map_or(0xFFFF_FFFF, |i| i as u32)
}

/// OpenEvent(class, spec, mode, func) → F1000000h + index, or -1.
pub unsafe extern "C" fn b_open_event(class: u32, spec: u32, mode: u32, func: u32) -> u32 {
    let Some(i) = free_evcb_slot() else {
        return 0xFFFF_FFFF;
    };
    let e = ev(i);
    unsafe {
        (*e).class = class;
        (*e).spec = spec;
        (*e).mode = mode;
        (*e).func = func;
        (*e).unused = [0; 2];
    }
    set_status(e, EV_DISABLED);
    0xF100_0000 | i as u32
}

pub unsafe extern "C" fn b_close_event(d: u32, _: u32, _: u32, _: u32) -> u32 {
    match lookup(d) {
        Some(e) => {
            set_status(e, EV_FREE);
            1
        }
        None => 0,
    }
}

/// WaitEvent: wait for ready, then mark busy again. 0 when disabled.
pub unsafe extern "C" fn b_wait_event(d: u32, _: u32, _: u32, _: u32) -> u32 {
    let Some(e) = lookup(d) else { return 0 };
    loop {
        match status(e) {
            EV_READY => {
                set_status(e, EV_ENABLED);
                return 1;
            }
            EV_ENABLED => {}
            _ => return 0,
        }
    }
}

pub unsafe extern "C" fn b_test_event(d: u32, _: u32, _: u32, _: u32) -> u32 {
    let Some(e) = lookup(d) else { return 0 };
    if status(e) == EV_READY {
        set_status(e, EV_ENABLED);
        1
    } else {
        0
    }
}

pub unsafe extern "C" fn b_enable_event(d: u32, _: u32, _: u32, _: u32) -> u32 {
    let Some(e) = lookup(d) else { return 0 };
    if status(e) != EV_FREE {
        set_status(e, EV_ENABLED);
    }
    1
}

pub unsafe extern "C" fn b_disable_event(d: u32, _: u32, _: u32, _: u32) -> u32 {
    let Some(e) = lookup(d) else { return 0 };
    if status(e) != EV_FREE {
        set_status(e, EV_DISABLED);
    }
    1
}

// ---- threads ----

fn tcb(i: usize) -> *mut Tcb {
    unsafe { tcb_base().add(i) }
}

pub fn free_tcb_slot() -> Option<usize> {
    (0..tcb_count()).find(|&i| unsafe { (*tcb(i)).status } != TCB_USED)
}

pub unsafe extern "C" fn c_free_tcb_slot(_: u32, _: u32, _: u32, _: u32) -> u32 {
    free_tcb_slot().map_or(0xFFFF_FFFF, |i| i as u32)
}

/// OpenTh(pc, sp_fp, gp) → FF000000h + index, or -1.
pub unsafe extern "C" fn b_open_th(pc: u32, sp: u32, gp: u32, _: u32) -> u32 {
    let Some(i) = free_tcb_slot() else {
        return 0xFFFF_FFFF;
    };
    let t = tcb(i);
    unsafe {
        // As observed on the original kernel, only these fields are
        // written; the rest of the block (SR included) keeps what the slot
        // held, so a reused slot keeps its old SR and a never-used one
        // starts with SR = 0 (interrupts off).
        (*t).status = TCB_USED;
        (*t).mode = 0x1000;
        (*t).epc = pc;
        (*t).regs[28] = gp;
        (*t).regs[29] = sp;
        (*t).regs[30] = sp;
    }
    0xFF00_0000 | i as u32
}

fn thread(h: u32) -> Option<*mut Tcb> {
    let i = (h & 0xFFFF) as usize;
    if i < tcb_count() { Some(tcb(i)) } else { None }
}

pub unsafe extern "C" fn b_close_th(h: u32, _: u32, _: u32, _: u32) -> u32 {
    if let Some(t) = thread(h) {
        unsafe { (*t).status = TCB_FREE };
    }
    1
}

/// ChangeTh(handle): switch through SYSCALL 3; returns 1 when this
/// thread is resumed.
pub unsafe extern "C" fn b_change_th(h: u32, _: u32, _: u32, _: u32) -> u32 {
    match thread(h) {
        Some(t) if unsafe { (*t).status } == TCB_USED => unsafe { asm::k_syscall(3, t as u32) },
        _ => 0,
    }
}

// ---- root counters ----

/// Counter number from a RCnt class (F2000000h + n) or a plain number.
fn rcnt(t: u32) -> u32 {
    t & 0xF
}

const TIMER: u32 = 0x1F80_1100;

/// SetRCnt(class, target, flag).
pub unsafe extern "C" fn b_set_rcnt(t: u32, target: u32, flag: u32, _: u32) -> u32 {
    let n = rcnt(t);
    if n > 2 {
        return 0;
    }
    let base = TIMER + n * 0x10;
    w(base + 4, 0);
    w(base + 8, target);
    let mut mode = if flag & 0x10 == 0 { 0x48 } else { 0x49 };
    if flag & 1 == 0 {
        mode |= 0x100;
    }
    if flag & 0x1000 != 0 {
        mode |= 0x10;
    }
    w(base + 4, mode);
    1
}

pub unsafe extern "C" fn b_get_rcnt(t: u32, _: u32, _: u32, _: u32) -> u32 {
    let n = rcnt(t);
    if n > 2 {
        return 0;
    }
    r(TIMER + n * 0x10) & 0xFFFF
}

fn rcnt_irq_bit(t: u32) -> u32 {
    match rcnt(t) {
        0 => 0x10,
        1 => 0x20,
        2 => 0x40,
        3 => 0x01,
        _ => 0,
    }
}

pub unsafe extern "C" fn b_start_rcnt(t: u32, _: u32, _: u32, _: u32) -> u32 {
    let bit = rcnt_irq_bit(t);
    if bit == 0 {
        return 0;
    }
    w(I_MASK, r(I_MASK) | bit);
    1
}

pub unsafe extern "C" fn b_stop_rcnt(t: u32, _: u32, _: u32, _: u32) -> u32 {
    let bit = rcnt_irq_bit(t);
    if bit == 0 {
        return 0;
    }
    w(I_MASK, r(I_MASK) & !bit);
    1
}

pub unsafe extern "C" fn b_reset_rcnt(t: u32, _: u32, _: u32, _: u32) -> u32 {
    let n = rcnt(t);
    if n > 2 {
        return 0;
    }
    w(TIMER + n * 0x10, 0);
    1
}
