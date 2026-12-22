//! Validate the packaged firmware, including the asset descriptors emitted
//! by the linker. The PowerPC end-to-end harness lives under firmware/gcx/check.
use aruanbx::gcx::{IMAGE, NAME, SIZE};

fn word(at: usize) -> u32 {
    u32::from_be_bytes(IMAGE[at..at + 4].try_into().unwrap())
}

#[test]
fn gcx_reset_and_payload_fit_the_mapped_window() {
    assert_eq!(IMAGE.len(), SIZE);
    assert_eq!(NAME, "AES GCX");
    assert_eq!(&IMAGE[..8], b"AES GCX\0");
    assert_eq!(word(8), 1);
    assert_eq!(word(12), 0xfff00100);
    assert_eq!(word(0x100), 0x3c20817f); // lis r1,0x817f
    assert_eq!(word(16), 0xfff00400);
    let end = 0x400 + 4 * word(20) as usize;
    assert!((0x400..=0x100000).contains(&end));
    assert!(IMAGE[end..].iter().all(|&b| b == 0));
}

#[test]
fn gcx_dma_plays_four_seconds_of_stereo_with_headroom() {
    let start = 0x400 + (word(24) - 0xc1600000) as usize;
    let len = word(28) as usize;
    assert_eq!(start % 32, 0);
    assert_eq!(len, 48000 * 4 * 4);
    assert!(start + len <= 0x400 + word(20) as usize * 4);
    let samples = &IMAGE[start..start + len];
    assert!(samples[..4800].iter().all(|&b| b == 0));
    assert!(samples[len - 4800..].iter().all(|&b| b == 0));
    let peak = samples
        .chunks_exact(2)
        .map(|p| i16::from_be_bytes([p[0], p[1]]).unsigned_abs())
        .max()
        .unwrap();
    assert!((16000..30000).contains(&peak));
    assert!(samples.chunks_exact(4).filter(|p| p[..2] != p[2..]).count() > 100000);
}
