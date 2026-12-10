//! Boot the AES-PSX image in the AruanPSX emulator, headless.

use aruanpsx::Emulator;

#[test]
fn firmware_reaches_its_boot_code() {
    let mut emu = Emulator::new(aruanbx::psx::IMAGE.to_vec());
    for _ in 0..5 {
        emu.run_frame();
    }
    assert!(emu.tty().contains("AES-PSX"), "tty: {:?}", emu.tty());
}
