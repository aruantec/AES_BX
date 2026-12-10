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
    /// ROM size of the console's BIOS chip.
    pub const SIZE: usize = 512 * 1024;
}

#[cfg(test)]
mod tests {
    #[test]
    fn psx_image_has_the_rom_size() {
        assert_eq!(super::psx::IMAGE.len(), super::psx::SIZE);
    }
}
