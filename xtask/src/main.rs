//! `cargo xtask build <console>`: compile a console's firmware crate (nightly,
//! `-Zbuild-std`), then lay its ELF's loadable segments out by load
//! address into a flat ROM image under `images/`.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Console {
    name: &'static str,
    crate_dir: &'static str,
    /// The firmware crate's binary (package) name.
    bin: &'static str,
    target: &'static str,
    image: &'static str,
    rom_base: u32,
    rom_size: usize,
}

const CONSOLES: &[Console] = &[
    Console {
        name: "psx",
        crate_dir: "firmware/psx",
        bin: "aruanbx-psx",
        target: "mipsel-sony-psx",
        image: "images/aes-psx.bin",
        rom_base: 0xBFC0_0000,
        rom_size: 512 * 1024,
    },
    Console {
        name: "ps2",
        crate_dir: "firmware/ps2",
        bin: "aruanbx-ps2",
        // The IOP and EE share the MIPS I integer subset. The target
        // selects the ABI only. The ROM layout comes from our own script.
        target: "mipsel-sony-psx",
        image: "images/aes-ps2.bin",
        rom_base: 0xbfc0_0000,
        rom_size: 4 * 1024 * 1024,
    },
    Console {
        name: "gcx",
        crate_dir: "firmware/gcx",
        bin: "aruanbx-gcx",
        target: "powerpc-unknown-linux-gnu",
        image: "images/aes-gcx.bin",
        rom_base: 0xfff0_0000,
        rom_size: 2 * 1024 * 1024,
    },
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["build", name] => {
            let c = CONSOLES
                .iter()
                .find(|c| c.name == *name)
                .unwrap_or_else(|| panic!("unknown console {name}"));
            if let Err(e) = build(c) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        ["build-tests", "psx"] => {
            if let Err(e) = build_psx_tests() {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!(
                "usage: cargo xtask build <{}> | build-tests psx",
                CONSOLES
                    .iter()
                    .map(|c| c.name)
                    .collect::<Vec<_>>()
                    .join("|")
            );
            std::process::exit(2);
        }
    }
}

fn build(c: &Console) -> Result<(), String> {
    let dir = root().join(c.crate_dir);
    let status = Command::new("cargo")
        .current_dir(&dir)
        .args(["+nightly", "build", "--release"])
        // The firmware crate's .cargo/config.toml sets the target,
        // build-std and the linker script.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_TARGET_DIR")
        .status()
        .map_err(|e| format!("cargo +nightly: {e}"))?;
    if !status.success() {
        return Err("firmware build failed".into());
    }
    let out_dir = dir.join("target").join(c.target).join("release");
    let elf_path = [format!("{}.exe", c.bin), c.bin.to_string()]
        .iter()
        .map(|n| out_dir.join(n))
        .find(|p| p.exists())
        .ok_or_else(|| format!("no firmware binary in {}", out_dir.display()))?;
    let elf = std::fs::read(&elf_path).map_err(|e| format!("{}: {e}", elf_path.display()))?;
    if c.name == "psx" {
        check_jumps(&elf)?;
    } else if c.name == "ps2" {
        if elf.get(..6) != Some(b"\x7fELF\x01\x01")
            || elf.get(18..20) != Some(&8u16.to_le_bytes())
            || elf.get(24..28) != Some(&c.rom_base.to_le_bytes())
        {
            return Err("expected a little-endian MIPS ELF at the PS2 reset vector".into());
        }
    } else if elf.get(..6) != Some(b"\x7fELF\x01\x02")
        || elf.get(18..20) != Some(&20u16.to_be_bytes())
        || elf.get(24..28) != Some(&0xfff00100u32.to_be_bytes())
    {
        return Err("expected a big-endian PowerPC ELF at the GCX reset vector".into());
    }
    let (image, used) = flatten(&elf, c.rom_base, c.rom_size)?;
    let out = root().join(c.image);
    std::fs::write(&out, &image).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "{}: {} of {} bytes used ({:.1}%)",
        out.display(),
        used,
        c.rom_size,
        used as f64 * 100.0 / c.rom_size as f64
    );
    Ok(())
}

/// Copy every PT_LOAD segment of a 32-bit ELF to its
/// physical (load) address inside the ROM window. Returns the image and
/// the highest byte used.
fn flatten(elf: &[u8], base: u32, size: usize) -> Result<(Vec<u8>, usize), String> {
    if elf.len() < 52 || &elf[..4] != b"\x7FELF" || elf[4] != 1 || !matches!(elf[5], 1 | 2) {
        return Err("not a 32-bit ELF".into());
    }
    let half = |o: usize| {
        let v = elf[o..o + 2].try_into().unwrap();
        if elf[5] == 2 {
            u16::from_be_bytes(v)
        } else {
            u16::from_le_bytes(v)
        }
    };
    let word = |o: usize| {
        let v = elf[o..o + 4].try_into().unwrap();
        if elf[5] == 2 {
            u32::from_be_bytes(v)
        } else {
            u32::from_le_bytes(v)
        }
    };
    let (phoff, phentsize, phnum) = (word(28) as usize, half(42) as usize, half(44) as usize);
    if phentsize < 32 || phoff + phentsize * phnum > elf.len() {
        return Err("invalid ELF program headers".into());
    }
    let mut image = vec![0u8; size];
    let mut used = 0usize;
    for i in 0..phnum {
        let ph = phoff + i * phentsize;
        if word(ph) != 1 {
            continue; // not PT_LOAD
        }
        let (offset, paddr, filesz) =
            (word(ph + 4) as usize, word(ph + 12), word(ph + 16) as usize);
        if filesz == 0 {
            continue;
        }
        let at = paddr.checked_sub(base).ok_or("segment below ROM")? as usize;
        if offset + filesz > elf.len() {
            return Err("truncated load segment".into());
        }
        if at + filesz > size {
            return Err(format!(
                "segment at {paddr:#010x} (+{filesz:#x}) does not fit the ROM"
            ));
        }
        image[at..at + filesz].copy_from_slice(&elf[offset..offset + filesz]);
        used = used.max(at + filesz);
    }
    Ok((image, used))
}

/// PS-X EXE test programs (`firmware/psx-tests`): name, stack base and
/// stack size written into the EXE header.
const PSX_TESTS: &[(&str, u32, u32)] = &[
    ("kernel", 0x801F_FF00, 0),
    ("child", 0x801E_0000, 0x1000),
    ("probe", 0x801F_FF00, 0),
];

/// `cargo xtask build-tests psx`: build the kernel test programs and
/// write them as PS-X EXEs to `firmware/psx-tests/exe/`.
fn build_psx_tests() -> Result<(), String> {
    let dir = root().join("firmware/psx-tests");
    let status = Command::new("cargo")
        .current_dir(&dir)
        .args(["+nightly", "build", "--release"])
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_TARGET_DIR")
        .status()
        .map_err(|e| format!("cargo +nightly: {e}"))?;
    if !status.success() {
        return Err("test program build failed".into());
    }
    let out_dir = dir.join("target/mipsel-sony-psx/release");
    let exe_dir = dir.join("exe");
    std::fs::create_dir_all(&exe_dir).map_err(|e| e.to_string())?;
    for &(name, s_addr, s_size) in PSX_TESTS {
        let elf_path = [format!("{name}.exe"), name.to_string()]
            .iter()
            .map(|n| out_dir.join(n))
            .find(|p| p.exists())
            .ok_or_else(|| format!("no {name} binary in {}", out_dir.display()))?;
        let elf = std::fs::read(&elf_path).map_err(|e| format!("{}: {e}", elf_path.display()))?;
        let exe = psx_exe(&elf, s_addr, s_size)?;
        let out = exe_dir.join(format!("{name}.exe"));
        std::fs::write(&out, &exe).map_err(|e| format!("{}: {e}", out.display()))?;
        println!("{}: {} bytes", out.display(), exe.len());
    }
    Ok(())
}

/// Lay a 32-bit little-endian MIPS ELF out as a PS-X EXE: 2 KiB header,
/// then the loadable bytes from the lowest PT_LOAD address, padded to
/// 2 KiB. A PT_LOAD without file bytes becomes the BSS (b_addr/b_size).
fn psx_exe(elf: &[u8], s_addr: u32, s_size: u32) -> Result<Vec<u8>, String> {
    let u16le = |o: usize| u16::from_le_bytes([elf[o], elf[o + 1]]);
    let u32le = |o: usize| u32::from_le_bytes([elf[o], elf[o + 1], elf[o + 2], elf[o + 3]]);
    if elf.len() < 52 || &elf[..4] != b"ELF" || elf[4] != 1 || elf[5] != 1 {
        return Err("not a 32-bit little-endian ELF".into());
    }
    let entry = u32le(24);
    let (phoff, phentsize, phnum) = (u32le(28) as usize, u16le(42) as usize, u16le(44) as usize);
    let mut segs = Vec::new();
    let (mut b_addr, mut b_size) = (0u32, 0u32);
    for i in 0..phnum {
        let ph = phoff + i * phentsize;
        if u32le(ph) != 1 {
            continue;
        }
        let (offset, vaddr, filesz, memsz) = (
            u32le(ph + 4) as usize,
            u32le(ph + 8),
            u32le(ph + 16) as usize,
            u32le(ph + 20),
        );
        if filesz == 0 {
            if memsz != 0 {
                b_addr = vaddr;
                b_size = memsz;
            }
            continue;
        }
        segs.push((vaddr, &elf[offset..offset + filesz]));
    }
    let t_addr = segs
        .iter()
        .map(|s| s.0)
        .min()
        .ok_or("no loadable segment")?;
    let end = segs.iter().map(|s| s.0 + s.1.len() as u32).max().unwrap();
    let t_size = (end - t_addr).div_ceil(0x800) * 0x800;
    let mut exe = vec![0u8; 0x800 + t_size as usize];
    for (a, bytes) in &segs {
        let at = 0x800 + (a - t_addr) as usize;
        exe[at..at + bytes.len()].copy_from_slice(bytes);
    }
    exe[..8].copy_from_slice(b"PS-X EXE");
    let mut put = |o: usize, v: u32| exe[o..o + 4].copy_from_slice(&v.to_le_bytes());
    put(0x10, entry);
    put(0x18, t_addr);
    put(0x1C, t_size);
    put(0x28, b_addr);
    put(0x2C, b_size);
    put(0x30, s_addr);
    put(0x34, s_size);
    exe[0x4C..0x4C + 15].copy_from_slice(b"AES-PSX testing");
    Ok(exe)
}

/// MIPS `j`/`jal` keep the top four address bits of the caller, so a
/// call from ROM (0xBFC...) to the RAM kernel (0x800...) — or back —
/// can't be encoded; the linker silently truncates it. Walk every
/// function symbol and refuse any jump that lands outside the loaded
/// code.
fn check_jumps(elf: &[u8]) -> Result<(), String> {
    let u16le = |o: usize| u16::from_le_bytes([elf[o], elf[o + 1]]) as usize;
    let u32le = |o: usize| u32::from_le_bytes([elf[o], elf[o + 1], elf[o + 2], elf[o + 3]]);
    // Executable PT_LOAD segments: (vaddr, file offset, size).
    let (phoff, phentsize, phnum) = (u32le(28) as usize, u16le(42), u16le(44));
    let mut code = Vec::new();
    for i in 0..phnum {
        let ph = phoff + i * phentsize;
        if u32le(ph) == 1 && u32le(ph + 24) & 1 != 0 {
            code.push((u32le(ph + 8), u32le(ph + 4) as usize, u32le(ph + 16)));
        }
    }
    let in_code = |a: u32| code.iter().any(|&(v, _, n)| a >= v && a < v + n);
    let file_off = |a: u32| {
        code.iter()
            .find(|&&(v, _, n)| a >= v && a < v + n)
            .map(|&(v, o, _)| o + (a - v) as usize)
    };
    // Symbol table: STT_FUNC entries with their sizes.
    let (shoff, shentsize, shnum) = (u32le(32) as usize, u16le(46), u16le(48));
    let mut bad = Vec::new();
    for i in 0..shnum {
        let sh = shoff + i * shentsize;
        if u32le(sh + 4) != 2 {
            continue; // not SHT_SYMTAB
        }
        let (off, size, link) = (
            u32le(sh + 16) as usize,
            u32le(sh + 20) as usize,
            u32le(sh + 24) as usize,
        );
        let strtab = u32le(shoff + link * shentsize + 16) as usize;
        for s in (off..off + size).step_by(16) {
            let (name, value, fsize, info) =
                (u32le(s) as usize, u32le(s + 4), u32le(s + 8), elf[s + 12]);
            if info & 0xF != 2 || fsize == 0 {
                continue; // not STT_FUNC
            }
            let Some(start) = file_off(value) else {
                continue;
            };
            for k in (0..fsize as usize).step_by(4) {
                let w = u32le(start + k);
                if !matches!(w >> 26, 2 | 3) {
                    continue;
                }
                let pc = value + k as u32;
                let target = (pc.wrapping_add(4) & 0xF000_0000) | ((w & 0x03FF_FFFF) << 2);
                if !in_code(target) {
                    let end = elf[strtab + name..]
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(0);
                    let sym = String::from_utf8_lossy(&elf[strtab + name..strtab + name + end])
                        .into_owned();
                    bad.push(format!("{pc:#010x} in {sym}: jump to {target:#010x}"));
                }
            }
        }
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "jumps across the ROM/RAM segments (call through hw::far):
  {}",
            bad.join(
                "
  "
            )
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elf_load_addresses_follow_target_byte_order() {
        for big in [false, true] {
            let word = |n: u32| {
                if big {
                    n.to_be_bytes()
                } else {
                    n.to_le_bytes()
                }
            };
            let half = |n: u16| {
                if big {
                    n.to_be_bytes()
                } else {
                    n.to_le_bytes()
                }
            };
            let mut elf = [0u8; 88];
            elf[..5].copy_from_slice(b"\x7fELF\x01");
            elf[5] = if big { 2 } else { 1 };
            elf[28..32].copy_from_slice(&word(52));
            elf[42..44].copy_from_slice(&half(32));
            elf[44..46].copy_from_slice(&half(1));
            elf[52..56].copy_from_slice(&word(1));
            elf[56..60].copy_from_slice(&word(84));
            elf[64..68].copy_from_slice(&word(0xfff00100));
            elf[68..72].copy_from_slice(&word(4));
            elf[84..].copy_from_slice(&[1, 2, 3, 4]);
            let (rom, used) = flatten(&elf, 0xfff00000, 1024).unwrap();
            assert_eq!(used, 260);
            assert_eq!(&rom[256..260], &[1, 2, 3, 4]);
            assert!(flatten(&elf[..87], 0xfff00000, 1024).is_err());
            assert!(flatten(&elf, 0xfff00200, 1024).is_err());
            assert!(flatten(&elf, 0xfff00000, 259).is_err());
        }
    }
}
