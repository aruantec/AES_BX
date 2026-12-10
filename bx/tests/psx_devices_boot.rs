//! Disc boot through the AES-PSX device drivers: CD-ROM driver, ISO9660
//! lookup, SYSTEM.CNF parsing and the PS-X EXE loader, checked against
//! real discs in AruanPSX. Tests skip when a disc image is absent.

use aruanpsx::Emulator;
use aruanpsx::disc::Disc;
use std::path::{Path, PathBuf};

const LIBRARY: &str = "F:/Gaming/Games/Consoles/Playstation/PSX";

fn cue(dir: &str) -> Option<PathBuf> {
    let p = Path::new(LIBRARY).join(dir).join(format!("{dir}.cue"));
    if p.exists() {
        Some(p)
    } else {
        eprintln!("skipped: {} not found", p.display());
        None
    }
}

/// Run until the loader reports the jump (or `needle` shows up), at most
/// `secs` emulated seconds. Small steps: the game itself has barely run
/// when this returns.
fn run_until(emu: &mut Emulator, needle: &str, secs: u64) -> bool {
    let steps = secs * 33_868_800 / 20_000;
    for _ in 0..steps {
        emu.run_cycles(20_000);
        if emu.tty().contains(needle) {
            return true;
        }
    }
    false
}

fn le32(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize
}

/// Boot `dir`'s disc; check the SYSTEM.CNF report and that the boot
/// executable's body sits at its load address when the loader hands over.
fn boots(dir: &str, boot_file: &str) {
    let Some(path) = cue(dir) else {
        return;
    };
    let mut emu = Emulator::new(aruanbx::psx::IMAGE.to_vec());
    emu.insert_disc(Disc::load(&path).unwrap());
    let done = run_until(&mut emu, "AES-PSX: EXE loaded, exec", 40);
    let tty = emu.tty().to_string();
    assert!(done, "loader never reached exec; tty: {tty:?}");
    let want = format!("SYSTEM.CNF BOOT=cdrom:\\{boot_file};1");
    assert!(
        tty.to_ascii_uppercase()
            .contains(&want.to_ascii_uppercase()),
        "tty: {tty:?}"
    );

    // The same file read by the emulator's own ISO reader.
    let mut disc = Disc::load(&path).unwrap();
    let exe = aruanpsx::iso::read_file(&mut disc, boot_file).expect("boot file on disc");
    assert_eq!(&exe[..8], b"PS-X EXE");
    let (pc, t_addr, t_size) = (le32(&exe, 0x10), le32(&exe, 0x18), le32(&exe, 0x1C));
    let line = format!("EXE pc={pc:08X} t_addr={t_addr:08X} t_size={t_size:08X}");
    assert!(tty.contains(&line), "want {line:?}; tty: {tty:?}");

    let base = t_addr & 0x1F_FFFF;
    let ram = &emu.bus.ram[base..base + t_size];
    let body = &exe[0x800..0x800 + t_size];
    let same = ram.iter().zip(body).filter(|(a, b)| a == b).count();
    // The program may already have touched a few variables.
    assert!(same * 100 >= t_size * 99, "{same} of {t_size} bytes loaded");
}

#[test]
fn boots_crash_warped() {
    boots("Crash Bandicoot - Warped (USA)", "SCUS_942.44");
}

#[test]
fn boots_einhaender() {
    boots("Einhaender (USA)", "SCUS_942.43");
}

#[test]
fn boots_dino_crisis() {
    boots("Dino Crisis (USA) (v1.0)", "SLUS_009.22");
}

/// MGS writes "STACK = 0x801FFFF0" (C-style hex) and a lowercase boot
/// file name.
#[test]
fn boots_metal_gear_solid() {
    let dir = "Metal Gear Solid (USA) (Disc 1) (v1.0)";
    boots(dir, "SLUS_005.94");
    if cue(dir).is_some() {
        let mut emu = Emulator::new(aruanbx::psx::IMAGE.to_vec());
        emu.insert_disc(Disc::load(&cue(dir).unwrap()).unwrap());
        assert!(run_until(&mut emu, "AES-PSX: EXE pc=", 40));
        assert!(emu.tty().contains("STACK=801FFFF0"), "tty: {:?}", emu.tty());
    }
}

#[test]
fn no_disc_is_reported() {
    let mut emu = Emulator::new(aruanbx::psx::IMAGE.to_vec());
    assert!(
        run_until(&mut emu, "AES-PSX: no disc", 40),
        "tty: {:?}",
        emu.tty()
    );
    assert!(!emu.tty().contains("exec"));
}
