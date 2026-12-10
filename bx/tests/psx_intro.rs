//! Boot the AES-PSX image in AruanPSX and check the start-up intro: it
//! draws a picture, plays the jingle without clipping, and hands over
//! within about five seconds. Set `AES_INTRO_DUMP=<dir>` to save frames
//! as PNG and the audio as WAV for inspection.

use aruanpsx::Emulator;

fn save_png(path: &std::path::Path, w: usize, h: usize, px: &[u32]) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().unwrap();
    let mut data = Vec::with_capacity(w * h * 3);
    for p in &px[..w * h] {
        data.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
    }
    wr.write_image_data(&data).unwrap();
}

fn save_wav(path: &std::path::Path, s: &[i16]) {
    let mut v = Vec::new();
    let n = (s.len() * 2) as u32;
    v.extend(b"RIFF");
    v.extend((36 + n).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(2u16.to_le_bytes());
    v.extend(44100u32.to_le_bytes());
    v.extend((44100u32 * 4).to_le_bytes());
    v.extend(4u16.to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend(n.to_le_bytes());
    for x in s {
        v.extend(x.to_le_bytes());
    }
    std::fs::write(path, v).unwrap();
}

#[test]
fn intro_draws_plays_and_returns() {
    let dump = std::env::var_os("AES_INTRO_DUMP").map(std::path::PathBuf::from);
    if let Some(d) = &dump {
        std::fs::create_dir_all(d).unwrap();
    }
    let bios = match std::env::var_os("AES_INTRO_BIOS") {
        Some(p) => std::fs::read(p).unwrap(),
        None => aruanbx::psx::IMAGE.to_vec(),
    };
    let mut emu = Emulator::new(bios);
    let mut px = Vec::new();
    let mut audio = Vec::new();
    let mut lit_frames = 0;
    let mut max_colours = 0;
    let mut first_lit = None;
    let mut dark_after = None;
    let mut sound_from = None;
    let mut sound_until = 0;
    for frame in 0..900u32 {
        emu.run_frame();
        let a = emu.take_audio();
        if a.iter().any(|s| s.unsigned_abs() > 64) {
            sound_from.get_or_insert(frame);
            sound_until = frame;
        }
        audio.extend(a);
        let (w, h) = emu.framebuffer(&mut px);
        let lit = px[..w * h].iter().filter(|&&p| p & 0xF0F0F0 != 0).count();
        if lit > w * h / 4 && dark_after.is_none() {
            first_lit.get_or_insert(frame);
            lit_frames += 1;
            let mut cols: Vec<u32> = px[..w * h].to_vec();
            cols.sort_unstable();
            cols.dedup();
            max_colours = max_colours.max(cols.len());
        } else if lit_frames > 100 && dark_after.is_none() {
            dark_after = Some(frame);
        }
        if let (Some(d), Some(start)) = (&dump, sound_from) {
            let t = frame - start;
            if t < 320 && t % 10 == 0 {
                save_png(&d.join(format!("intro_{t:03}.png")), w, h, &px);
            }
        }
    }
    if let Some(d) = &dump {
        save_wav(&d.join("intro.wav"), &audio);
    }
    // A real picture for most of the intro, and black once it is over.
    assert!(lit_frames > 150, "lit frames: {lit_frames}");
    assert!(max_colours > 500, "colours: {max_colours}");
    let start = first_lit.expect("intro never drew");
    let end = dark_after.expect("intro never ended");
    assert!(end - start < 300, "intro showed {} frames", end - start);
    let sound_from = sound_from.expect("no jingle");
    assert!(
        sound_until - sound_from < 300,
        "jingle ran {} frames",
        sound_until - sound_from
    );
    // The jingle: audible, not clipping, silent after the intro.
    let peak = audio.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0);
    let rms =
        (audio.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / audio.len().max(1) as f64).sqrt();
    let clipped = audio.iter().filter(|s| s.unsigned_abs() >= 0x7FF0).count();
    eprintln!(
        "intro: frames {start}..{end}, {max_colours} colours; sound frames {sound_from}..{sound_until}, peak {peak} rms {rms:.0}, clipped {clipped}"
    );
    assert!(peak > 4000, "jingle too quiet: peak {peak}");
    assert_eq!(clipped, 0, "jingle clips");
}
