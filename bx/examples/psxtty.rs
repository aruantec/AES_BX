//! `psxtty <bios: aes | path> <disc> <frames>`: boot one disc headless
//! and print its TTY output (BIOS and game debug text).
use aruanpsx::{disc::Disc, Emulator};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bios = if a[1] == "aes" { aruanbx::psx::IMAGE.to_vec() } else { std::fs::read(&a[1]).unwrap() };
    let mut emu = Emulator::new(bios);
    emu.insert_disc(Disc::load(std::path::Path::new(&a[2])).unwrap());
    let frames: u64 = a[3].parse().unwrap();
    for _ in 0..frames {
        emu.run_frame();
    }
    println!("{}", emu.tty());
}
