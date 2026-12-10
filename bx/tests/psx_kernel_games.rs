//! Real games on the AES-PSX kernel: they must keep running (no
//! unresolved exception) and get their pictures on screen. Each test
//! names the kernel behaviour it guards. Tests skip when a disc image is
//! absent.

use aruanpsx::Emulator;
use aruanpsx::disc::Disc;
use std::path::Path;

const LIBRARY: &str = "F:/Gaming/Games/Consoles/Playstation/PSX";

/// Boot `<dir>/<dir>.cue` for `frames` frames, sampling the displayed
/// frame every 150 frames. Returns (tty, most distinct colours seen), or
/// None when the disc is not there.
fn play(dir: &str, frames: u32) -> Option<(String, usize)> {
    let p = Path::new(LIBRARY).join(dir).join(format!("{dir}.cue"));
    if !p.exists() {
        eprintln!("skipped: {} not found", p.display());
        return None;
    }
    let mut emu = Emulator::new(aruanbx::psx::IMAGE.to_vec());
    emu.insert_disc(Disc::load(&p).unwrap());
    let mut fb = Vec::new();
    let mut best = 0;
    for f in 1..=frames {
        emu.run_frame();
        if emu.tty().contains("unresolved exception") {
            break;
        }
        if f % 150 == 0 {
            emu.framebuffer(&mut fb);
            fb.sort_unstable();
            fb.dedup();
            best = best.max(fb.len());
        }
    }
    Some((emu.tty().to_string(), best))
}

/// The game runs `frames` frames without an unresolved exception and
/// shows a picture with at least `colours` distinct colours.
fn runs(dir: &str, frames: u32, colours: usize) {
    let Some((tty, best)) = play(dir, frames) else {
        return;
    };
    assert!(!tty.contains("unresolved exception"), "{dir}: {tty}");
    assert!(
        best >= colours,
        "{dir}: at most {best} colours in {frames} frames; tty: {tty}"
    );
}

// Patches the exception handler prologue (C0h:06h) and the pad block.
#[test]
fn einhaender_renders() {
    runs("Einhaender (USA)", 900, 16);
}

// Needs the patched handler, $gp kept across kernel calls and the
// callback return path.
#[test]
fn crash_warped_renders() {
    runs("Crash Bandicoot - Warped (USA)", 1500, 256);
}

// Rebuilds the kernel control blocks itself (SysInitMemory +
// alloc_kernel_memory in the kernel heap, new table of tables). Its
// streamed loading overran its ring buffer (assertion, then a
// misaligned store) while the instruction cache was left off.
#[test]
fn metal_gear_solid_runs_through_the_intro() {
    runs("Metal Gear Solid (USA) (Disc 1) (v1.0)", 2400, 64);
}

#[test]
fn metal_gear_solid_disc2_runs() {
    runs("Metal Gear Solid (USA) (Disc 2) (v1.0)", 2400, 64);
}

// Needs the instruction cache on (it ran too slowly to show anything).
#[test]
fn dino_crisis_renders() {
    runs("Dino Crisis (USA) (v1.0)", 1800, 256);
}

#[test]
fn dino_crisis2_renders() {
    runs("Dino Crisis 2 (USA)", 2400, 256);
}

// Looks the memory-card device up in the device control blocks, hooks
// its firstfile and waits for the HwCARD event of the directory read.
#[test]
fn metal_slug_x_gets_past_the_card_check() {
    runs("Metal Slug X (USA)", 1500, 32);
}

// A thread started by OpenTh in a reused slot calls VSync: it must keep
// the slot's SR (interrupts on), not get a cleared one.
#[test]
fn resident_evil2_renders() {
    runs("Resident Evil 2 (USA) (Disc 1)", 1800, 256);
}
