//! Run the packaged IPL against a prebuilt AruanGCX library. No real media.
use aruangcx::{GameCube, Pad, buttons};
use std::fs;

fn exercise(region: u8, button: u16, reject: bool) {
    let file = std::env::temp_dir().join(format!(
        "bx-{}-{region}-{button}-{reject}.iso",
        std::process::id()
    ));
    let mut disc = vec![0u8; 65536];
    disc[..6].copy_from_slice(b"GAEE01");
    disc[3] = region;
    // The test program writes a marker then spins. A second entry address
    // deliberately collides with the IPL and must produce the retry screen.
    let entry = if reject { 0x81600000 } else { 0x80004000 };
    for (offset, word) in [
        (0x1c, 0xc2339f3du32),
        (0x420, 0x4000),
        (0x424, 0x6000),
        (0x428, 32),
        (0x42c, 32),
        (0x4000, 0x100),
        (0x4048, entry),
        (0x4090, 32),
        (0x40e0, entry),
        (0x4100, 0x38601234),
        (0x4104, 0x90603510),
        (0x4108, 0x48000000),
        (0x6000, 0x01000000),
        (0x6008, 1),
    ] {
        disc[offset..offset + 4].copy_from_slice(&word.to_be_bytes());
    }
    fs::File::create_new(&file).unwrap();
    fs::write(&file, disc).unwrap();
    {
        let game = GameCube::load(&file).unwrap();
        let image = include_bytes!("../../../images/aes-gcx.bin");
        let mut boot = game.ipl_startup(image.to_vec()).unwrap();
        boot.set_dynarec(true);
        let mut peak = 0;
        let mut seen = false;
        let mut letters = false;
        let mut frames = 0;
        for i in 0..260 {
            if i == 40 && button != 0 {
                boot.set_pad(
                    0,
                    Some(Pad {
                        buttons: button,
                        ..Default::default()
                    }),
                );
            }
            boot.run_frame().unwrap();
            frames += 1;
            for x in boot.take_audio() {
                peak = peak.max(x.unsigned_abs());
            }
            if boot.ipl_handoff() {
                break;
            }
            let (rgb, w, h) = boot.native_preview();
            if w == 640 && h == 480 {
                let bright = |a: usize, b: usize| {
                    rgb[a * w..b * w].iter().filter(|&&c| c & 255 > 175).count()
                };
                seen |= bright(85, 300) > 1000;
                letters |= bright(336, 384) > 3500;
                if reject && i == 68 {
                    assert!(bright(418, 432) > 100);
                    break;
                }
            }
        }
        assert!(seen && (10000..31000).contains(&peak));
        assert_eq!(boot.ipl_handoff(), !reject);
        if !reject {
            if button == 0 {
                let expected = if region == b'P' { 200 } else { 240 };
                assert!(letters && (expected - 2..=expected + 5).contains(&frames));
            } else {
                assert!(!letters && (47..=53).contains(&frames));
            }
            boot.finish_ipl(game);
            boot.run_frame().unwrap();
            assert_eq!(&boot.ram()[0x3510..0x3514], &[0, 0, 0x12, 0x34]);
        }
    }
    fs::remove_file(file).unwrap();
}
#[test]
fn ntsc_intro() {
    exercise(b'E', 0, false);
}
#[test]
fn pal_intro() {
    exercise(b'P', 0, false);
}
#[test]
fn skip_with_start() {
    exercise(b'E', buttons::START, false);
}
#[test]
fn skip_with_a() {
    exercise(b'E', buttons::A, false);
}
#[test]
fn reject_ipl_overlap() {
    exercise(b'E', buttons::A, true);
}
