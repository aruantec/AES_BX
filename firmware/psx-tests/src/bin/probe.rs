//! Behaviour probe: prints kernel observations ("P name=value") so the
//! same program can be compared on different BIOSes (black box).

#![no_std]
#![no_main]
#![feature(asm_experimental_arch)]

use aruanbx_psx_tests::*;

entry!(main);

const I_STAT: u32 = 0x1F80_1070;
const I_MASK: u32 = 0x1F80_1074;

fn p(name: &str, v: u32) {
    print("P ");
    print(name);
    print("=");
    print_hex(v);
    print("\n");
}

static mut HOOK_BUF: [u32; 12] = [0; 12];
static mut HOOK_STACK: [u32; 256] = [0; 256];
static mut HOOK_HITS: u32 = 0;

extern "C" fn exit_hook() -> ! {
    unsafe {
        core::ptr::write_volatile(&raw mut HOOK_HITS, HOOK_HITS + 1);
        if HOOK_ACKS != 0 {
            write(I_STAT, !1);
        }
        b_return_from_exception()
    }
}

static mut CB_HITS: u32 = 0;
static mut ORIG_FIRSTFILE: u32 = 0;
static mut HOOK_FF: u32 = 0;
static mut CARD_EVENTS: u32 = 0;

extern "C" fn hook_firstfile(fcb: u32, path: u32, de: u32) -> u32 {
    unsafe {
        HOOK_FF += 1;
        let f: extern "C" fn(u32, u32, u32) -> u32 = core::mem::transmute(ORIG_FIRSTFILE as usize);
        f(fcb, path, de)
    }
}

extern "C" fn card_cb() -> u32 {
    unsafe { CARD_EVENTS += 1 };
    0
}
static mut TH_STACK: [u32; 256] = [0; 256];
static mut TH_SR: u32 = 0;

extern "C" fn thread_main() -> ! {
    loop {
        unsafe {
            TH_SR = get_sr();
            b_change_th(0xFF00_0000);
        }
    }
}
static mut HOOK_ACKS: u32 = 0;
static mut RP_CALLS: u32 = 0;
static mut RP2_CALLS: u32 = 0;
static mut RP3: IntRp = IntRp {
    next: core::ptr::null_mut(),
    handler: 0,
    verifier: 0,
    unused: 0,
};
static mut RP2: IntRp = IntRp {
    next: core::ptr::null_mut(),
    handler: 0,
    verifier: 0,
    unused: 0,
};

extern "C" fn rp_verify() -> u32 {
    unsafe { core::ptr::write_volatile(&raw mut RP_CALLS, RP_CALLS + 1) };
    0
}

extern "C" fn rp_verify2() -> u32 {
    unsafe { core::ptr::write_volatile(&raw mut RP2_CALLS, RP2_CALLS + 1) };
    0
}

extern "C" fn rp_handle(_: u32) -> u32 {
    0
}

extern "C" fn cb_fn(a: u32) -> u32 {
    unsafe { CB_HITS += 1 + (a << 8) };
    0
}

fn spin(n: u32) {
    for i in 0..n {
        unsafe { core::ptr::read_volatile(&i) };
    }
}

extern "C" fn main() -> ! {
    unsafe {
        enter_critical_section();
        p("imask_at_start", read(I_MASK));
        let excb = read(0x8000_0100);
        for prio in 0..4 {
            let mut n = 0;
            let mut e = read(excb + prio * 8);
            while e != 0 && n < 10 {
                n += 1;
                e = read(e);
            }
            p("chain_len", n);
        }
        for t in 0..4 {
            p("clear_rcnt_old", c_change_clear_rcnt(t, 1));
        }
        p("clear_pad_old", b_change_clear_pad(1));
        for irq in 0..11 {
            p("autoack_old", c_set_irq_auto_ack(irq, 0));
        }
        // Root counter 2 IRQ with an event: who acknowledges?
        let ev = b_open_event(0xF200_0002, 2, 0x2000, 0);
        b_enable_event(ev);
        b_set_rcnt(0xF200_0002, 0x4000, 0x1000);
        p("rcnt2_mode", read(0x1F80_1124));
        b_start_rcnt(0xF200_0002);
        write(I_STAT, !0x40);
        exit_critical_section();
        let w = b_wait_event(ev);
        p("rcnt2_wait", w);
        enter_critical_section();
        p("istat_after_rcnt2", read(I_STAT) & 0x7F);
        b_stop_rcnt(0xF200_0002);
        b_close_event(ev);
        let ev = b_open_event(0xF200_0003, 2, 0x2000, 0);
        b_enable_event(ev);
        b_start_rcnt(0xF200_0003);
        // Callback-mode events: ready state / TestEvent after delivery.
        let cb = b_open_event(0xF400_0001, 0x10, 0x1000, cb_fn as *const () as u32);
        b_enable_event(cb);
        b_deliver_event(0xF400_0001, 0x10);
        p("cb_hits", CB_HITS);
        p(
            "cb_status",
            read(read(0x8000_0120) + (cb & 0xFFFF) * 0x1C + 4),
        );
        p("cb_test", b_test_event(cb));
        b_close_event(cb);
        let r = b_open_event(0xF400_0001, 0x10, 0x2000, 0);
        p("ready_desc", r);
        p(
            "ready_status_new",
            read(read(0x8000_0120) + (r & 0xFFFF) * 0x1C + 4),
        );
        b_enable_event(r);
        b_deliver_event(0xF400_0001, 0x10);
        p(
            "ready_status",
            read(read(0x8000_0120) + (r & 0xFFFF) * 0x1C + 4),
        );
        p("ready_test", b_test_event(r));
        p(
            "ready_status2",
            read(read(0x8000_0120) + (r & 0xFFFF) * 0x1C + 4),
        );
        b_deliver_event(0xF400_0001, 0x10);
        b_disable_event(r);
        p(
            "disabled_status",
            read(read(0x8000_0120) + (r & 0xFFFF) * 0x1C + 4),
        );
        p("disabled_test", b_test_event(r));
        b_enable_event(r);
        p(
            "reenabled_status",
            read(read(0x8000_0120) + (r & 0xFFFF) * 0x1C + 4),
        );
        b_close_event(r);
        // Exit hook: syscalls / IRQs, with and without the kernel's ack.
        let hb = &raw mut HOOK_BUF as *mut u32;
        *hb = exit_hook as *const () as u32;
        *hb.add(1) = (&raw mut HOOK_STACK as u32) + 256 * 4 - 16;
        *hb.add(2) = *hb.add(1);
        b_set_custom_exit(hb);
        enter_critical_section();
        enter_critical_section();
        p("hook_on_syscall", HOOK_HITS);
        let rp3 = &raw mut RP3;
        (*rp3).verifier = rp_verify as *const () as u32;
        (*rp3).handler = rp_handle as *const () as u32;
        c_sys_enq_int_rp(3, rp3);
        let rp2 = &raw mut RP2;
        (*rp2).verifier = rp_verify2 as *const () as u32;
        (*rp2).handler = rp_handle as *const () as u32;
        c_sys_enq_int_rp(2, rp2);
        exit_critical_section();
        spin(300_000);
        enter_critical_section();
        p("acked_hook", HOOK_HITS);
        p("acked_prio3_calls", RP_CALLS);
        p("acked_prio2_calls", RP2_CALLS);
        p("acked_event", b_test_event(ev));
        HOOK_HITS = 0;
        RP_CALLS = 0;
        RP2_CALLS = 0;
        HOOK_ACKS = 1;
        c_change_clear_rcnt(3, 0);
        exit_critical_section();
        spin(300_000);
        enter_critical_section();
        p("noack_hook", HOOK_HITS);
        p("noack_prio3_calls", RP_CALLS);
        p("noack_prio2_calls", RP2_CALLS);
        p("noack_event", b_test_event(ev));
        c_change_clear_rcnt(3, 1);
        c_sys_deq_int_rp(3, rp3);
        c_sys_deq_int_rp(2, rp2);
        b_set_default_exit();
        b_stop_rcnt(0xF200_0003);
        b_close_event(ev);
        static mut PADBUF: [u8; 0x44] = [0; 0x44];
        let pb = &raw mut PADBUF as *mut u8;
        c_change_clear_rcnt(3, 1);
        b_change_clear_pad(1);
        b_init_pad(pb, 0x22, pb.add(0x22), 0x22);
        p("after_initpad_rcnt3", c_change_clear_rcnt(3, 1));
        p("after_initpad_pad", b_change_clear_pad(1));
        b_start_pad();
        p("after_startpad_rcnt3", c_change_clear_rcnt(3, 1));
        p("after_startpad_pad", b_change_clear_pad(1));
        p("startpad_imask", read(I_MASK));
        let excb = read(0x8000_0100);
        for prio in 0..4 {
            let mut n = 0;
            let mut e = read(excb + prio * 8);
            while e != 0 && n < 10 {
                n += 1;
                e = read(e);
            }
            p("chain_len_pad", n);
        }
        HOOK_HITS = 0;
        HOOK_ACKS = 0;
        b_set_custom_exit(&raw mut HOOK_BUF as *mut u32);
        exit_critical_section();
        spin(300_000);
        enter_critical_section();
        p("pad_hook_clearpad1", HOOK_HITS);
        p("pad_buf0", *(pb as *const u32));
        HOOK_HITS = 0;
        HOOK_ACKS = 1;
        b_change_clear_pad(0);
        exit_critical_section();
        spin(300_000);
        enter_critical_section();
        p("pad_hook_clearpad0", HOOK_HITS);
        b_change_clear_pad(1);
        b_set_default_exit();
        c_change_clear_rcnt(3, 0);
        b_stop_pad();
        p("after_stoppad_rcnt3", c_change_clear_rcnt(3, 1));
        // Threads: what OpenTh writes, what a switch leaves behind.
        let top = (&raw mut TH_STACK as u32) + 1024 - 16;
        let h = b_open_th(thread_main as *const () as u32, top, 0x1234_5678);
        p("openth", h);
        let t = read(0x8000_0110) + (h & 0xFFFF) * 0xC0;
        for i in 0..48 {
            let v = read(t + i * 4);
            if v != 0 {
                print("P tcb_new[");
                print_hex(i * 4);
                print("]=");
                print_hex(v);
                print(
                    "
",
                );
            }
        }
        exit_critical_section();
        p("changeth_ret", b_change_th(h));
        p("thread_sr", TH_SR);
        let t0 = read(0x8000_0110);
        p("main_tcb_sr", read(t0 + 0x94));
        p("thread_tcb_sr_saved", read(t + 0x94));
        p("thread_tcb_status", read(t));
        p("thread_tcb_mode", read(t + 4));
        p("main_tcb_mode", read(t0 + 4));
        p("main_tcb_v0", read(t0 + 0x10));
        p("thread_tcb_epc", read(t + 0x88));
        enter_critical_section();
        p("closeth", b_close_th(h));
        p("thread_status_closed", read(t));
        // Device control blocks: find "bu" by name, hook its firstfile
        // (as libraries do) and list the card through B(42h).
        let dcb = read(0x8000_0150);
        let mut bu = 0;
        for i in 0..(read(0x8000_0154) / 0x50) {
            let d = dcb + i * 0x50;
            let name = read(d);
            if name != 0 && a_strcmp(name as *const u8, c!("bu")) == 0 {
                bu = d;
            }
        }
        p("dcb_bu_found", (bu != 0) as u32);
        if bu != 0 {
            p("dcb_bu_ssize", read(bu + 8));
            ORIG_FIRSTFILE = read(bu + 0x34);
            write(bu + 0x34, hook_firstfile as *const () as u32);
            let mut cb = [0u32; 4];
            for (k, spec) in [4u32, 0x100, 0x2000, 0x8000].iter().enumerate() {
                cb[k] = b_open_event(0xF000_0011, *spec, 0x1000, card_cb as *const () as u32);
                b_enable_event(cb[k]);
            }
            let mut de = [0u8; 40];
            b_firstfile(c!("bu00:*"), de.as_mut_ptr());
            write(bu + 0x34, ORIG_FIRSTFILE);
            exit_critical_section();
            spin(300_000);
            enter_critical_section();
            p("dcb_hook_calls", HOOK_FF);
            p("firstfile_hwcard_events", CARD_EVENTS);
            for e in cb {
                b_close_event(e);
            }
        }
        p("tot_tcb_size", read(0x8000_0114));
        p("tot_evcb_size", read(0x8000_0124));
        p("excb", read(0x8000_0100));
        p("tcb0", read(0x8000_0110));
        print("PROBE DONE\n");
    }
    loop {}
}
