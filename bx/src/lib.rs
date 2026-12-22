//! AruanBX — original replacement BIOS images. Each console's firmware
//! is its own crate under `firmware/`, built by `cargo xtask build
//! <console>` into `images/`; this library hands the finished images to
//! hosts (emulators) as bytes.

/// The PlayStation BIOS ("AES-PSX").
pub mod psx {
    /// Display name for BIOS pickers.
    pub const NAME: &str = "AES-PSX (built-in)";
    /// The 512 KiB ROM image, mapped at 0xBFC00000.
    pub const IMAGE: &[u8] = include_bytes!("../../images/aes-psx.bin");
    /// Previous release, retained for loading BIOS-bound save states.
    pub const CLASSIC: &[u8] = include_bytes!("../../images/aes-psx-classic.bin");
    /// ROM size of the console's BIOS chip.
    pub const SIZE: usize = 512 * 1024;
}

/// Original GameCube startup firmware for AruanGCX.
pub mod gcx {
    pub const NAME: &str = "AES GCX";
    pub const SIZE: usize = 2 * 1024 * 1024;
    /// Flat IPL. The first MiB is the reset window.
    pub const IMAGE: &[u8] = include_bytes!("../../images/aes-gcx.bin");
}

/// Original PlayStation 2 startup ROM. The host supplies the disc loader.
pub mod ps2 {
    pub const NAME: &str = "AES PS2 (built-in)";
    pub const FILE: &str = "aes-ps2.bin";
    pub const SIZE: usize = 4 * 1024 * 1024;
    pub const IMAGE: &[u8] = include_bytes!("../../images/aes-ps2.bin");

    /// Recognize the startup module, including older copies in a BIOS folder.
    pub fn is_startup(rom: &[u8]) -> bool {
        rom.len() == SIZE && &rom[0x1040..0x104a] == b"AESPS2\0\0\0\0"
    }

    /// The EE signals the loader after the last vertical blank.
    pub fn complete(ram: &[u8]) -> bool {
        ram.get(0x7000..0x7004) == Some(&0x41455332_u32.to_le_bytes())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn psx_image_has_the_rom_size() {
        assert_eq!(super::psx::IMAGE.len(), super::psx::SIZE);
        assert_eq!(super::psx::CLASSIC.len(), super::psx::SIZE);
        assert_ne!(super::psx::IMAGE, super::psx::CLASSIC);
    }
}
