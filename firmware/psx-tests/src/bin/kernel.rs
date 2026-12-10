//! Kernel test program: exercises the A0h/B0h/C0h tables, SYSCALLs,
//! events, threads, interrupt chains and Exec, reporting on the TTY.
//! The host test side-loads it right after the kernel's install().

#![no_std]
#![no_main]
#![feature(asm_experimental_arch)]

use aruanbx_psx_tests::*;

entry!(main);

const I_STAT: u32 = 0x1F80_1070;
const I_MASK: u32 = 0x1F80_1074;
const VBLANK: u32 = 0xF200_0003;
const RCNT2: u32 = 0xF200_0002;
const EV_READY_MODE: u32 = 0x2000;
const EV_CALLBACK_MODE: u32 = 0x1000;
/// Where the host test placed the child program's PS-X EXE header.
const CHILD_HEADER: u32 = 0x801F_0000;
/// The child's report: argc, argv, OR of its BSS probe, its sp.
const MAILBOX: u32 = 0x801E_FF00;

fn s(p: *const u8) -> &'static [u8] {
    unsafe { core::slice::from_raw_parts(p, a_strlen(p) as usize) }
}

fn libc() {
    unsafe {
        check("strlen", a_strlen(c!("hello")) == 5, 0);
        check("strcmp eq", a_strcmp(c!("abc"), c!("abc")) == 0, 0);
        check("strcmp lt", a_strcmp(c!("abc"), c!("abd")) < 0, 0);
        check("strcmp gt", a_strcmp(c!("b"), c!("abc")) > 0, 0);
        check("strncmp", a_strncmp(c!("abcX"), c!("abcY"), 3) == 0, 0);
        let mut buf = [0u8; 64];
        let b = buf.as_mut_ptr();
        a_strcpy(b, c!("foo"));
        a_strcat(b, c!("bar"));
        check("strcpy/strcat", s(b) == b"foobar", 0);
        a_strncat(b, c!("bazqux"), 3);
        check("strncat", s(b) == b"foobarbaz", 0);
        a_memset(b, 0x55, 16);
        a_strncpy(b, c!("ab"), 5);
        check(
            "strncpy pads",
            buf[0] == b'a' && buf[2] == 0 && buf[4] == 0 && buf[5] == 0x55,
            buf[5] as u32,
        );
        let t = c!("a,b;c,d");
        check("index", a_index(t, b',' as u32) == t.add(1), 0);
        check("rindex", a_rindex(t, b',' as u32) == t.add(5), 0);
        check("index miss", a_index(t, b'z' as u32).is_null(), 0);
        check("strpbrk", a_strpbrk(t, c!(";")) == t.add(3), 0);
        check("strspn", a_strspn(c!("aabbc"), c!("ab")) == 4, 0);
        check("strcspn", a_strcspn(c!("hello world"), c!(" ")) == 5, 0);
        check(
            "strstr",
            a_strstr(c!("haystack needle"), c!("needle")) == c!("haystack needle").add(9),
            0,
        );
        check("strstr miss", a_strstr(c!("abc"), c!("abd")).is_null(), 0);
        a_strcpy(b, c!(" one  two,three "));
        let t1 = a_strtok(b, c!(" ,"));
        let t2 = a_strtok(core::ptr::null_mut(), c!(" ,"));
        let t3 = a_strtok(core::ptr::null_mut(), c!(" ,"));
        let t4 = a_strtok(core::ptr::null_mut(), c!(" ,"));
        check(
            "strtok",
            s(t1) == b"one" && s(t2) == b"two" && s(t3) == b"three" && t4.is_null(),
            0,
        );
        check(
            "toupper",
            a_toupper(b'q' as u32) == b'Q' as u32 && a_toupper(b'1' as u32) == b'1' as u32,
            0,
        );
        check("tolower", a_tolower(b'Q' as u32) == b'q' as u32, 0);
        let mut m = [1u8, 2, 3, 4, 5, 6, 7, 8];
        a_memmove(m.as_mut_ptr().add(2), m.as_ptr(), 5);
        check(
            "memmove overlap",
            m == [1, 2, 1, 2, 3, 4, 5, 8],
            m[7] as u32,
        );
        let mut d = [0u8; 8];
        a_memcpy(d.as_mut_ptr(), m.as_ptr(), 8);
        check("memcpy", d == m, 0);
        check("memcmp eq", a_memcmp(d.as_ptr(), m.as_ptr(), 8) == 0, 0);
        d[3] = 9;
        check("memcmp ne", a_memcmp(d.as_ptr(), m.as_ptr(), 8) > 0, 0);
        check("bcmp", a_bcmp(d.as_ptr(), m.as_ptr(), 3) == 0, 0);
        check("memchr", a_memchr(m.as_ptr(), 4, 8) == m.as_ptr().add(5), 0);
        a_bzero(d.as_mut_ptr(), 4);
        check("bzero", d[0] == 0 && d[3] == 0 && d[4] == m[4], 0);
        a_bcopy(m.as_ptr(), d.as_mut_ptr(), 2);
        check("bcopy", d[0] == 1 && d[1] == 2, 0);
        check(
            "atoi",
            a_atoi(c!("  -1234xyz")) == -1234,
            a_atoi(c!("  -1234xyz")) as u32,
        );
        check("atol", a_atol(c!("+77")) == 77, 0);
        let mut end: *const u8 = core::ptr::null();
        let src = c!("0x1fZ");
        check(
            "strtol hex",
            a_strtol(src, &mut end, 0) == 0x1F && end == src.add(4),
            0,
        );
        check(
            "strtol oct",
            a_strtol(c!("017"), core::ptr::null_mut(), 0) == 15,
            0,
        );
        check(
            "strtoul b2",
            a_strtoul(c!("1011"), core::ptr::null_mut(), 2) == 11,
            0,
        );
        check("abs", a_abs(-9) == 9 && a_abs(4) == 4, 0);
        check(
            "todigit",
            a_todigit(b'7' as u32) == 7 && a_todigit(b'f' as u32) == 15,
            0,
        );
        check("todigit bad", a_todigit(b'#' as u32) == 9_999_999, 0);
        a_srand(1);
        let r1 = a_rand();
        let r2 = a_rand();
        check("rand", r1 == 16838 && r2 == 5758, r1);
        let mut v = [5u32, 3, 9, 1, 7, 2, 8];
        a_qsort(v.as_mut_ptr().cast(), 7, 4, cmp_u32);
        check("qsort", v == [1, 2, 3, 5, 7, 8, 9], v[0]);
        let key = 7u32;
        let hit = a_bsearch((&raw const key).cast(), v.as_ptr().cast(), 7, 4, cmp_u32);
        check("bsearch", hit == v.as_ptr().add(4).cast(), hit as u32);
        let miss = 4u32;
        check(
            "bsearch miss",
            a_bsearch((&raw const miss).cast(), v.as_ptr().cast(), 7, 4, cmp_u32).is_null(),
            0,
        );
    }
}

extern "C" fn cmp_u32(a: *const u8, b: *const u8) -> i32 {
    let (a, b) = unsafe { (*(a as *const u32), *(b as *const u32)) };
    (a as i32) - (b as i32)
}

static mut JB: [u32; 12] = [0; 12];

#[inline(never)]
fn jump() {
    unsafe {
        let r = a_setjmp(&raw mut JB as *mut u32);
        if r == 0 {
            a_longjmp(&raw mut JB as *mut u32, 77);
        }
        check("setjmp/longjmp", r == 77, r);
    }
}

fn heap() {
    unsafe {
        let base = 0x8018_0000 as *mut u8;
        a_memset(base, 0xFF, 0x8000);
        a_init_heap(base, 0x8000);
        let p1 = a_malloc(100);
        let p2 = a_malloc(200);
        check(
            "malloc",
            !p1.is_null() && !p2.is_null() && p2 as u32 >= p1 as u32 + 100,
            p2 as u32,
        );
        check(
            "malloc in heap",
            p1 as u32 >= 0x8018_0000 && (p2 as u32) < 0x8018_8000,
            p1 as u32,
        );
        a_free(p1);
        let p3 = a_malloc(50);
        check("free reuse", p3 == p1, p3 as u32);
        let z = a_calloc(10, 10);
        let mut zero = true;
        for i in 0..100 {
            zero &= *z.add(i) == 0;
        }
        check("calloc", !z.is_null() && zero, z as u32);
        for i in 0..200 {
            *p2.add(i) = i as u8;
        }
        let p4 = a_realloc(p2, 1000);
        let mut same = !p4.is_null();
        for i in 0..200 {
            same &= *p4.add(i) == i as u8;
        }
        check("realloc", same, p4 as u32);
        check("malloc too big", a_malloc(0x10000).is_null(), 0);
        let k = b_alloc_kernel_memory(64);
        check("alloc_kernel_memory", k != 0 && k < 0x8001_0000, k);
    }
}

fn tables() {
    unsafe {
        let b0 = b_get_b0_table();
        let c0 = b_get_c0_table();
        let f: extern "C" fn() -> u32 = core::mem::transmute(*b0.add(0x57) as usize);
        check("GetB0Table", f() == b0 as u32, b0 as u32);
        let f: extern "C" fn() -> u32 = core::mem::transmute(*b0.add(0x56) as usize);
        check("GetC0Table", f() == c0 as u32 && *c0.add(6) != 0, c0 as u32);
        check(
            "ToT ExCB",
            read(0x8000_0100) != 0 && read(0x8000_0104) == 0x20,
            read(0x8000_0104),
        );
        let pcb = read(0x8000_0108);
        check("ToT PCB", read(pcb) == read(0x8000_0110), read(pcb));
        check(
            "ToT TCB size",
            read(0x8000_0114) == 4 * 0xC0,
            read(0x8000_0114),
        );
        check(
            "ToT EvCB size",
            read(0x8000_0124) == 16 * 0x1C,
            read(0x8000_0124),
        );
        check("TCB0 used", read(read(0x8000_0110)) == 0x4000, 0);
        check("A table", read(0x8000_0200 + 0x1B * 4) != 0, 0);
        check("RAM size", read(0x8000_0060) == 2, read(0x8000_0060));
        check("unknown slot", a_unknown() == 0, 0);
        check("file default", b_file_open(c!("cdrom:\\X"), 1) == -1, 0);
        let (mut e, mut t, mut st) = (0, 0, 0);
        a_get_conf(&mut e, &mut t, &mut st);
        check("GetConf", e == 16 && t == 4 && st == 0x801F_FF00, st);
        check("GetSystemInfo", a_get_system_info(2) == 2048, 0);
        check("GPU status", a_get_gpu_status() != 0, 0);
        // Instruction cache + scratchpad on (without it code runs
        // uncached and games starve).
        check(
            "cache control",
            read(0xFFFE_0130) == 0x0001_E988,
            read(0xFFFE_0130),
        );
        a_flush_cache();
        static mut AFTER: u32 = 0;
        core::ptr::write_volatile(&raw mut AFTER, 0x1234);
        check(
            "FlushCache",
            core::ptr::read_volatile(&raw const AFTER) == 0x1234,
            0,
        );
    }
}

fn critical() {
    unsafe {
        exit_critical_section();
        check("IRQs on", get_sr() & 0x401 == 0x401, get_sr());
        let a = enter_critical_section();
        check(
            "EnterCriticalSection",
            a == 1 && get_sr() & 1 == 0,
            get_sr(),
        );
        let b = enter_critical_section();
        check("EnterCriticalSection nested", b == 0, b);
        exit_critical_section();
        check("ExitCriticalSection", get_sr() & 0x401 == 0x401, get_sr());
    }
}

fn soft_events() {
    unsafe {
        let ev = b_open_event(0xF400_0001, 0x0100, EV_READY_MODE, 0);
        check("OpenEvent", ev & 0xFFFF_0000 == 0xF100_0000, ev);
        let evcb = read(0x8000_0120) + (ev & 0xFFFF) * 0x1C;
        check(
            "EvCB layout",
            read(evcb) == 0xF400_0001 && read(evcb + 4) == 0x1000 && read(evcb + 8) == 0x100,
            read(evcb + 4),
        );
        b_deliver_event(0xF400_0001, 0x0100);
        check("disabled ignores", b_test_event(ev) == 0, 0);
        b_enable_event(ev);
        check("EvCB enabled", read(evcb + 4) == 0x2000, read(evcb + 4));
        b_deliver_event(0xF400_0001, 0x0200);
        check("spec mismatch", b_test_event(ev) == 0, 0);
        b_deliver_event(0xF400_0001, 0x0100);
        check("EvCB ready", read(evcb + 4) == 0x4000, read(evcb + 4));
        check(
            "TestEvent",
            b_test_event(ev) == 1 && b_test_event(ev) == 0,
            0,
        );
        b_deliver_event(0xF400_0001, 0x0100);
        b_undeliver_event(0xF400_0001, 0x0100);
        check("UnDeliverEvent", b_test_event(ev) == 0, 0);
        b_deliver_event(0xF400_0001, 0x0100);
        check("WaitEvent ready", b_wait_event(ev) == 1, 0);
        b_disable_event(ev);
        check("WaitEvent disabled", b_wait_event(ev) == 0, 0);
        check(
            "CloseEvent",
            b_close_event(ev) == 1 && read(evcb + 4) == 0,
            0,
        );
        // SYSCALL numbers above 3 deliver F0000010h / 4000h.
        let sev = b_open_event(0xF000_0010, 0x4000, EV_READY_MODE, 0);
        b_enable_event(sev);
        raw_syscall(9);
        check("unknown SYSCALL event", b_test_event(sev) == 1, 0);
        b_close_event(sev);
    }
}

static mut CB_HITS: u32 = 0;

extern "C" fn vblank_cb() {
    unsafe { core::ptr::write_volatile(&raw mut CB_HITS, CB_HITS + 1) }
}

static mut RP: IntRp = IntRp {
    next: core::ptr::null_mut(),
    handler: 0,
    verifier: 0,
    unused: 0,
};
static mut RP_HITS: u32 = 0;

extern "C" fn rp_verify() -> u32 {
    (read(I_STAT) & read(I_MASK) & 1 != 0) as u32
}

extern "C" fn rp_handle(v: u32) -> u32 {
    unsafe { core::ptr::write_volatile(&raw mut RP_HITS, RP_HITS + v) };
    0
}

static mut HOOK_BUF: [u32; 12] = [0; 12];
static mut HOOK_STACK: [u32; 256] = [0; 256];
static mut HOOK_HITS: u32 = 0;

static mut LATE_CALLS: u32 = 0;
static mut LATE: IntRp = IntRp {
    next: core::ptr::null_mut(),
    handler: 0,
    verifier: 0,
    unused: 0,
};

/// Priority-3 verifier: counts the exceptions that get past the
/// root-counter handler.
extern "C" fn late_verify() -> u32 {
    unsafe { core::ptr::write_volatile(&raw mut LATE_CALLS, LATE_CALLS + 1) };
    0
}

/// Exit hook: counts calls and acknowledges VBlank (the kernel leaves it
/// alone with ChangeClearRCnt(3, 0)).
extern "C" fn exit_hook() -> ! {
    unsafe {
        core::ptr::write_volatile(&raw mut HOOK_HITS, HOOK_HITS + 1);
        write(I_STAT, !1);
        b_return_from_exception()
    }
}

fn irq_events() {
    unsafe {
        enter_critical_section();
        let ev = b_open_event(VBLANK, 0x0002, EV_READY_MODE, 0);
        let cb = b_open_event(
            VBLANK,
            0x0002,
            EV_CALLBACK_MODE,
            vblank_cb as *const () as u32,
        );
        b_enable_event(ev);
        b_enable_event(cb);
        check(
            "StartRCnt vblank",
            b_start_rcnt(VBLANK) == 1 && read(I_MASK) & 1 != 0,
            read(I_MASK),
        );
        exit_critical_section();
        let mut ok = 0;
        for _ in 0..3 {
            ok += b_wait_event(ev);
        }
        check("VBlank WaitEvent", ok == 3, ok);
        check(
            "VBlank callback",
            core::ptr::read_volatile(&raw const CB_HITS) >= 2,
            CB_HITS,
        );

        // A priority-0 chain entry sees VBlank before the kernel's
        // handler acknowledges it.
        let rp = &raw mut RP;
        (*rp).verifier = rp_verify as *const () as u32;
        (*rp).handler = rp_handle as *const () as u32;
        enter_critical_section();
        c_sys_enq_int_rp(0, rp);
        check(
            "ExCB head",
            read(read(0x8000_0100)) == rp as u32,
            read(read(0x8000_0100)),
        );
        exit_critical_section();
        b_wait_event(ev);
        b_wait_event(ev);
        b_wait_event(ev);
        let hits = core::ptr::read_volatile(&raw const RP_HITS);
        check("SysEnqIntRP", hits >= 2, hits);
        enter_critical_section();
        c_sys_deq_int_rp(0, rp);
        exit_critical_section();
        b_wait_event(ev);
        b_wait_event(ev);
        check(
            "SysDeqIntRP",
            core::ptr::read_volatile(&raw const RP_HITS) == hits,
            RP_HITS,
        );

        // A VBlank the kernel acknowledges ends the exception in the
        // root-counter handler: neither lower priorities nor the exit
        // hook see it (as observed on the original kernel).
        let hb = &raw mut HOOK_BUF as *mut u32;
        *hb = exit_hook as *const () as u32;
        *hb.add(1) = (&raw mut HOOK_STACK as u32) + 256 * 4 - 16;
        *hb.add(2) = *hb.add(1);
        let late = &raw mut LATE;
        (*late).verifier = late_verify as *const () as u32;
        (*late).handler = rp_handle as *const () as u32;
        enter_critical_section();
        c_sys_enq_int_rp(3, late);
        b_set_custom_exit(hb);
        exit_critical_section();
        b_wait_event(ev);
        b_wait_event(ev);
        check(
            "acknowledged VBlank ends the exception",
            core::ptr::read_volatile(&raw const HOOK_HITS) == 0
                && core::ptr::read_volatile(&raw const LATE_CALLS) == 0,
            LATE_CALLS,
        );
        // Exit hook: with ChangeClearRCnt(3, 0) the VBlank goes on to the
        // lower priorities and the hook, which acknowledges it.
        enter_critical_section();
        c_change_clear_rcnt(3, 0);
        exit_critical_section();
        b_wait_event(ev);
        b_wait_event(ev);
        enter_critical_section();
        c_change_clear_rcnt(3, 1);
        c_sys_deq_int_rp(3, late);
        b_set_default_exit();
        exit_critical_section();
        let h = core::ptr::read_volatile(&raw const HOOK_HITS);
        check("SetCustomExitFromException", h >= 2 && LATE_CALLS >= 2, h);
        b_wait_event(ev);
        b_wait_event(ev);
        check(
            "SetDefaultExitFromException",
            core::ptr::read_volatile(&raw const HOOK_HITS) == h,
            HOOK_HITS,
        );

        // ChangeClearRCnt(3, 0): the kernel leaves VBlank to others; our
        // chain entry acknowledges it instead.
        check("ChangeClearRCnt", c_change_clear_rcnt(3, 0) == 1, 0);
        check(
            "ChangeClearPad",
            b_change_clear_pad(0) == 1 && b_change_clear_pad(1) == 0,
            0,
        );
        c_change_clear_rcnt(3, 1);

        // Root counter 2 at sysclk/8 with an IRQ at the target.
        enter_critical_section();
        let rev = b_open_event(RCNT2, 0x0002, EV_READY_MODE, 0);
        b_enable_event(rev);
        check("SetRCnt", b_set_rcnt(RCNT2, 0x2000, 0x1000) == 1, 0);
        check(
            "RCnt2 mode",
            read(0x1F80_1124) & 0x3FF == 0x158,
            read(0x1F80_1124),
        );
        b_start_rcnt(RCNT2);
        exit_critical_section();
        check(
            "RCnt2 WaitEvent",
            b_wait_event(rev) == 1 && b_wait_event(rev) == 1,
            0,
        );
        check("GetRCnt", b_get_rcnt(RCNT2) < 0x2000, b_get_rcnt(RCNT2));
        enter_critical_section();
        b_stop_rcnt(RCNT2);
        check("StopRCnt", read(I_MASK) & 0x40 == 0, read(I_MASK));
        b_close_event(rev);
        b_stop_rcnt(VBLANK);
        b_close_event(ev);
        b_close_event(cb);
        exit_critical_section();
    }
}

static mut TH_STACK: [u32; 512] = [0; 512];
static mut TH_RUNS: u32 = 0;
static mut TH_SR: u32 = 0;

extern "C" fn thread_main() -> ! {
    loop {
        unsafe {
            core::ptr::write_volatile(&raw mut TH_RUNS, TH_RUNS + 1);
            core::ptr::write_volatile(&raw mut TH_SR, get_sr());
            b_change_th(0xFF00_0000);
        }
    }
}

fn threads() {
    unsafe {
        let top = (&raw mut TH_STACK as u32) + 512 * 4 - 16;
        let h = b_open_th(thread_main as *const () as u32, top, get_gp());
        check("OpenTh", h == 0xFF00_0001, h);
        let tcb = read(0x8000_0110) + 0xC0;
        check(
            "TCB layout",
            read(tcb) == 0x4000
                && read(tcb + 4) == 0x1000
                && read(tcb + 0x94) == 0
                && read(tcb + 0x88) == thread_main as *const () as u32
                && read(tcb + 8 + 29 * 4) == top,
            read(tcb),
        );
        let sp = get_sp();
        let r = b_change_th(h);
        check(
            "ChangeTh",
            r == 1 && core::ptr::read_volatile(&raw const TH_RUNS) == 1,
            r,
        );
        // As observed on the original: a new thread starts with SR = 0.
        check("thread starts with SR 0", TH_SR == 0, TH_SR);
        b_change_th(h);
        check(
            "ChangeTh again",
            core::ptr::read_volatile(&raw const TH_RUNS) == 2 && get_sp() == sp,
            TH_RUNS,
        );
        let pcb = read(0x8000_0108);
        check("back on TCB0", read(pcb) == read(0x8000_0110), read(pcb));
        b_close_th(h);
        check("CloseTh", read(tcb) == 0x1000, read(tcb));
    }
}

fn exec_child() {
    unsafe {
        let sp = get_sp();
        let gp = get_gp();
        let r = a_exec(CHILD_HEADER + 0x10, 7, 0x1234);
        check("Exec returns 1", r == 1, r);
        check(
            "Exec keeps sp/gp",
            get_sp() == sp && get_gp() == gp,
            get_sp(),
        );
        check(
            "child argc/argv",
            read(MAILBOX) == 7 && read(MAILBOX + 4) == 0x1234,
            read(MAILBOX),
        );
        check(
            "child BSS cleared",
            read(MAILBOX + 8) == 0,
            read(MAILBOX + 8),
        );
        let csp = read(MAILBOX + 12);
        check(
            "child stack",
            (0x801E_0000..0x801E_1000).contains(&csp),
            csp,
        );
    }
}

/// The documented "missing cop0r13" library patch: the exception
/// handler's first 14 words, as libraries write them over C0h:06h.
const COP0R13_PATCH: [u32; 14] = [
    0,
    0,
    0x241A_0100,
    0x8F5A_0008,
    0,
    0x8F5A_0000,
    0,
    0x235A_0008,
    0xAF41_0004,
    0xAF42_0008,
    0xAF43_000C,
    0xAF5F_007C,
    0x4002_6800,
    0,
];

/// Apply the documented library patches the way games do and check
/// the kernel keeps working (the IRQ / thread tests run afterwards).
fn library_patches() {
    unsafe {
        let eh = *b_get_c0_table().add(6);
        let mut same = true;
        for (i, &w) in COP0R13_PATCH.iter().enumerate() {
            same &= read(eh + i as u32 * 4) == w;
        }
        check("exception prologue layout", same, eh);
        for (i, &w) in COP0R13_PATCH.iter().enumerate() {
            write(eh + i as u32 * 4, w);
        }
        for o in (0x6C..0xA0).step_by(4) {
            write(eh + o, 0);
        }
        let pb = *b_get_b0_table().add(0x5B);
        for o in (0x594..0x5C0).step_by(4) {
            write(pb + o, 0);
        }
        for o in (0x62C..0x650).step_by(4) {
            write(pb + o, 0);
        }
        for o in (0x3D8..0x3E8).step_by(4) {
            write(pb + o, 0x1234_5678);
        }
        for o in (0x4DC..0x4EC).step_by(4) {
            write(pb + o, 0x1234_5678);
        }
        write(pb + 0x9C4, 0x28);
        write(pb + 0x9C8, 0x28);
        write(pb + 0x1988, 0);
        a_flush_cache();
        let f: extern "C" fn() -> u32 = core::mem::transmute((pb + 0x884) as usize);
        f();
        let f: extern "C" fn() -> u32 = core::mem::transmute((pb + 0x894) as usize);
        f();
        let f: extern "C" fn(u32, u32) -> u32 = core::mem::transmute((pb + 0x7A0) as usize);
        check("SetPadOutput", f(0, 0) == 0, 0);
        check(
            "ChangeClearPad after patches",
            b_change_clear_pad(1) == 1,
            0,
        );
        // set_conf_without_realloc: find the SetConf values through
        // GetConf's first two instructions.
        let gc = read(0x8000_0200 + 0x9D * 4);
        let msw = read(gc) & 0xFFFF;
        let lsw = (read(gc + 4) & 0xFFFF) as u16 as i16 as i32 as u32;
        let cnf = (msw << 16).wrapping_sub(8).wrapping_add(lsw);
        write(cnf, 5);
        write(cnf + 4, 20);
        write(cnf + 8, 0x801F_F000);
        let (mut e, mut t, mut st) = (0, 0, 0);
        a_get_conf(&mut e, &mut t, &mut st);
        check(
            "GetConf values found by code",
            e == 20 && t == 5 && st == 0x801F_F000,
            cnf,
        );
        write(cnf, 4);
        write(cnf + 4, 16);
        write(cnf + 8, 0x801F_FF00);
    }
}

/// Table calls keep the caller's $gp; callbacks see it too.
fn gp_kept() {
    unsafe {
        let mut b = [
            1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
        ];
        let gp = gp_memmove(b.as_mut_ptr().add(1), b.as_ptr(), 18, 0x1234_5678);
        check(
            "table call keeps gp",
            gp == 0x1234_5678 && b[1] == 1 && b[18] == 18,
            gp,
        );
        let mut v = [3u32, 1, 2];
        let gp = gp_qsort(v.as_mut_ptr(), 3, 4, 0x1357_9BDF);
        check(
            "callback gets the caller's gp",
            gp == 0x1357_9BDF && SEEN_GP == 0x1357_9BDF && v == [1, 2, 3],
            SEEN_GP,
        );
    }
}

/// Rebuild the control blocks the way library code does (its own
/// SetConf): SysInitMemory in the kernel heap area, alloc_kernel_memory
/// for every block, the table of tables rewritten, handlers re-enqueued.
fn rebuilt_tables() {
    unsafe {
        enter_critical_section();
        c_sys_init_memory(0xA000_E800, 0x1000);
        let ex = b_alloc_kernel_memory(0x20);
        a_bzero(ex as *mut u8, 0x20);
        write(0x8000_0100, ex);
        write(0x8000_0104, 0x20);
        c_enqueue_syscall(0);
        c_init_def_int(3);
        let ev = b_alloc_kernel_memory(16 * 0x1C);
        for i in 0..16 {
            write(ev + i * 0x1C + 4, 0);
        }
        write(0x8000_0120, ev);
        write(0x8000_0124, 16 * 0x1C);
        let pcb = b_alloc_kernel_memory(8);
        let tcb = b_alloc_kernel_memory(4 * 0xC0);
        for i in 0..4 {
            write(tcb + i * 0xC0, 0x1000);
        }
        write(tcb, 0x4000);
        write(pcb, tcb);
        write(0x8000_0108, pcb);
        write(0x8000_0110, tcb);
        write(0x8000_0114, 4 * 0xC0);
        c_enqueue_timer(1);
        exit_critical_section();
        check(
            "rebuilt ExCB used",
            read(ex) != 0 && read(ex + 8) != 0,
            read(ex),
        );
        let a = enter_critical_section();
        check("syscall via rebuilt chains", a == 1, a);
        let e = b_open_event(VBLANK, 0x0002, EV_READY_MODE, 0);
        check(
            "event in rebuilt EvCB",
            e == 0xF100_0000 && read(ev) == VBLANK,
            e,
        );
        b_enable_event(e);
        b_start_rcnt(VBLANK);
        exit_critical_section();
        check(
            "VBlank with rebuilt tables",
            b_wait_event(e) == 1 && b_wait_event(e) == 1,
            0,
        );
        enter_critical_section();
        b_stop_rcnt(VBLANK);
        b_close_event(e);
        exit_critical_section();
    }
}

extern "C" fn main() -> ! {
    print("kernel tests\n");
    libc();
    jump();
    heap();
    tables();
    critical();
    gp_kept();
    library_patches();
    soft_events();
    irq_events();
    threads();
    exec_child();
    rebuilt_tables();
    unsafe {
        a_puts(c!("puts-line"));
        a_printf(
            c!("P1 %d %x %s %c %u|%5d|%-4s|%08X|%%|%3c|%.2s\n"),
            -42i32,
            0xBEEFu32,
            c!("str"),
            b'Z' as u32,
            3_000_000_000u32,
            42u32,
            c!("ab"),
            0x1Fu32,
            b'q' as u32,
            c!("xyz"),
        );
        print("KERNEL TESTS DONE pass=");
        print_dec(PASS);
        print(" fail=");
        print_dec(FAIL);
        print("\n");
        // BREAK is skipped; an address error is unresolved and halts.
        core::arch::asm!("break 0");
        print("after break\n");
        core::ptr::read_volatile(0x8000_0002 as *const u32);
        print("not reached\n");
    }
    loop {}
}
