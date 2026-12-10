//! Kernel tests: boot the AES-PSX image until its kernel is installed,
//! then run the PS-X EXE test programs from `firmware/psx-tests`
//! (rebuilt with `cargo xtask build-tests psx`) on top of it.

use aruanpsx::Emulator;

const KERNEL_EXE: &[u8] = include_bytes!("../../firmware/psx-tests/exe/kernel.exe");
const PROBE_EXE: &[u8] = include_bytes!("../../firmware/psx-tests/exe/probe.exe");
const CHILD_EXE: &[u8] = include_bytes!("../../firmware/psx-tests/exe/child.exe");

/// Where the kernel test expects the child program's EXE header.
const CHILD_HEADER: usize = 0x1F_0000;

fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// Run the BIOS from reset until `install()` wrote its completion
/// marker (0xFF at 0x68, the last thing it does), before the device
/// drivers or the intro run.
fn boot_kernel() -> Emulator {
    let mut emu = Emulator::new(aruanbx::psx::IMAGE.to_vec());
    for _ in 0..20_000_000 {
        emu.step();
        if emu.bus.ram[0x68] == 0xFF {
            return emu;
        }
    }
    panic!("kernel install never finished; tty: {:?}", emu.tty());
}

/// Start `exe` in place of the boot flow (the emulator's side-loader
/// runs when the CPU reaches 0x80030000).
fn start(emu: &mut Emulator, exe: &[u8]) {
    emu.set_fast_boot_exe(exe.to_vec());
    emu.cpu.set_pc(0x8003_0000);
}

/// Place the child EXE: text at t_addr, the raw 2 KiB header at
/// CHILD_HEADER, its BSS filled with garbage (Exec must clear it).
fn place_child(emu: &mut Emulator) {
    let t_addr = (le32(CHILD_EXE, 0x18) & 0x1F_FFFF) as usize;
    let t_size = le32(CHILD_EXE, 0x1C) as usize;
    emu.bus.ram[t_addr..t_addr + t_size].copy_from_slice(&CHILD_EXE[0x800..0x800 + t_size]);
    emu.bus.ram[CHILD_HEADER..CHILD_HEADER + 0x800].copy_from_slice(&CHILD_EXE[..0x800]);
    let b_addr = (le32(CHILD_EXE, 0x28) & 0x1F_FFFF) as usize;
    let b_size = le32(CHILD_EXE, 0x2C) as usize;
    assert!(b_size > 0, "child has no BSS to test");
    emu.bus.ram[b_addr..b_addr + b_size].fill(0xAA);
}

fn run_until(emu: &mut Emulator, marker: &str, frames: usize) {
    for _ in 0..frames {
        emu.run_frame();
        if emu.tty().contains(marker) {
            return;
        }
    }
    panic!("no {marker:?} after {frames} frames; tty: {:?}", emu.tty());
}

#[test]
fn kernel_installs_vectors_and_tables() {
    let emu = boot_kernel();
    let ram = &emu.bus.ram;
    // A0/B0/C0 and exception vectors: jr to the kernel.
    for v in [0x80usize, 0xA0, 0xB0, 0xC0] {
        let jr = le32(ram, v + 8);
        assert_eq!(
            jr & 0xFC1F_FFFF,
            0x0000_0008,
            "vector {v:#x} is not a jr: {jr:#010x}"
        );
    }
    // Table of tables: ExCB (0x20 bytes), PCB → TCB array, EvCB array.
    assert_eq!(le32(ram, 0x104), 0x20);
    let pcb = (le32(ram, 0x108) & 0x1F_FFFF) as usize;
    assert_eq!(le32(ram, pcb), le32(ram, 0x110));
    assert_eq!(le32(ram, 0x114), 4 * 0xC0);
    assert_eq!(le32(ram, 0x124), 16 * 0x1C);
    // Default chains: syscall at priority 0, timers at 1, DefInt at 3.
    let excb = (le32(ram, 0x100) & 0x1F_FFFF) as usize;
    for prio in [0, 1, 3] {
        assert_ne!(le32(ram, excb + prio * 8), 0, "priority {prio} chain empty");
    }
    // A0h table lives at 0x200 and points into the kernel.
    for n in [0x1Busize, 0x3F, 0x43] {
        let f = le32(ram, 0x200 + n * 4);
        assert!(
            (0x8000_0500..0x8001_0000).contains(&f),
            "A({n:#x}) = {f:#010x}"
        );
    }
    assert_eq!(le32(ram, 0x60), 2);
}

#[test]
fn kernel_functions_pass_the_test_program() {
    let mut emu = boot_kernel();
    place_child(&mut emu);
    start(&mut emu, KERNEL_EXE);
    run_until(&mut emu, "unresolved exception", 600);
    let tty = emu.tty().to_string();
    println!("{tty}");
    assert!(!tty.contains("FAIL"), "kernel test failures:\n{tty}");
    assert!(tty.contains(" fail=0"), "{tty}");
    assert!(tty.contains("child running"), "{tty}");
    assert!(tty.contains("puts-line\n"), "{tty}");
    assert!(
        tty.contains("P1 -42 beef str Z 3000000000|   42|ab  |0000001F|%|  q|xy\n"),
        "printf output wrong:\n{tty}"
    );
    // BREAK resumes after the instruction; an address error (AdEL,
    // cause 10h) ends in SystemErrorUnresolvedException.
    assert!(tty.contains("after break\n"), "{tty}");
    assert!(
        tty.contains("unresolved exception cause=00000010 epc="),
        "{tty}"
    );
    assert!(!tty.contains("not reached"), "{tty}");
}

/// Behaviour observed on the original kernel with the same probe program
/// (`firmware/psx-tests/src/bin/probe.rs`, run as a black box): the
/// probe runs after the full boot (device drivers installed).
#[test]
fn kernel_matches_observed_behaviour() {
    let mut emu = Emulator::new(aruanbx::psx::IMAGE.to_vec());
    for _ in 0..3000 {
        emu.run_frame();
        if emu.tty().contains("AES-PSX: no disc") {
            break;
        }
    }
    assert!(emu.tty().contains("AES-PSX: no disc"), "{}", emu.tty());
    start(&mut emu, PROBE_EXE);
    run_until(&mut emu, "PROBE DONE", 3000);
    let tty = emu.tty().to_string();
    for want in [
        // Events.
        "P ready_desc=F1000001",
        "P ready_status_new=00001000",
        "P ready_status=00004000",
        "P ready_test=00000001",
        "P ready_status2=00002000",
        "P disabled_status=00001000",
        "P disabled_test=00000000",
        "P reenabled_status=00002000",
        "P cb_status=00002000",
        "P cb_test=00000000",
        // The exit hook never runs for syscalls; an interrupt the
        // root-counter handler acknowledges ends the exception there.
        "P hook_on_syscall=00000000",
        "P acked_hook=00000000",
        "P acked_prio3_calls=00000000",
        "P acked_prio2_calls=00000000",
        "P acked_event=00000001",
        "P noack_event=00000001",
        // StartPad hands the VBlank acknowledge to the pad handler,
        // StopPad gives it back.
        "P after_startpad_rcnt3=00000000",
        "P after_stoppad_rcnt3=00000001",
        // OpenTh: mode word 1000h, SR 0; the new thread runs with SR 0.
        "P tcb_new[00000004]=00001000",
        "P thread_sr=00000000",
        "P thread_tcb_status=00004000",
        "P main_tcb_v0=00000001",
        "P thread_status_closed=00001000",
        // Device control blocks: "bu" is found by name and firstfile goes
        // through its +34h entry (libraries hook it there).
        "P dcb_bu_found=00000001",
        "P dcb_bu_ssize=00000080",
        "P dcb_hook_calls=00000001",
    ] {
        assert!(
            tty.contains(want),
            "missing {want:?} in:
{tty}"
        );
    }
    assert!(!tty.contains("P tcb_new[00000094]"), "{tty}");
    assert!(!tty.contains("P noack_hook=00000000"), "{tty}");
}
