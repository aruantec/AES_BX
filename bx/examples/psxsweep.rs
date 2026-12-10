//! `psxsweep <bios: aes | path> <games dir> <frames> <out dir>`: boot
//! every game in a folder (first .cue/.chd/.pbp/.iso/.bin of each
//! subfolder) headless with the given BIOS, save the last frame as
//! `<out>/<game>.png` and report TTY errors — a compatibility sweep.

use aruanpsx::{disc::Disc, Emulator};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

fn disc_in(dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    files.sort();
    for ext in ["cue", "chd", "pbp", "iso", "bin"] {
        if let Some(f) = files.iter().find(|f| f.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext))) {
            return Some(f.clone());
        }
    }
    None
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bios = if a[1] == "aes" { aruanbx::psx::IMAGE.to_vec() } else { std::fs::read(&a[1]).unwrap() };
    let frames: u64 = a[3].parse().unwrap();
    let out = PathBuf::from(&a[4]);
    std::fs::create_dir_all(&out).unwrap();
    let mut games: Vec<PathBuf> = std::fs::read_dir(&a[2]).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    games.sort();
    for g in games {
        let name = g.file_name().unwrap().to_string_lossy().into_owned();
        let Some(disc) = disc_in(&g) else {
            println!("NODISC {name}");
            continue;
        };
        let r = std::panic::catch_unwind(|| {
            let mut emu = Emulator::new(bios.clone());
            emu.insert_disc(Disc::load(&disc).map_err(|e| format!("{e:?}"))?);
            let mut fb = Vec::new();
            let mut colours_seen = 0usize;
            for _ in 0..frames {
                emu.run_frame();
            }
            let (w, h) = emu.framebuffer(&mut fb);
            let mut c: Vec<u32> = fb[..w * h].to_vec();
            c.sort_unstable();
            c.dedup();
            colours_seen = colours_seen.max(c.len());
            let f = std::fs::File::create(out.join(format!("{name}.png"))).unwrap();
            let mut e = png::Encoder::new(BufWriter::new(f), w as u32, h as u32);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            let data: Vec<u8> = fb[..w * h].iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
            e.write_header().unwrap().write_image_data(&data).unwrap();
            let tty = emu.tty().to_string();
            let err = tty.lines().find(|l| l.contains("unresolved") || l.contains("Assertion") || l.contains("panic") || l.contains("timeout")).map(str::to_string);
            Ok::<_, String>((w, h, colours_seen, err))
        });
        match r {
            Ok(Ok((w, h, n, err))) => println!("{:5} {w}x{h} colours {n:5}  {name}{}", if n > 16 { "ok" } else { "BLANK" }, err.map(|e| format!("  [{e}]")).unwrap_or_default()),
            Ok(Err(e)) => println!("LOAD   {name}: {e}"),
            Err(_) => println!("PANIC  {name}"),
        }
    }
}
