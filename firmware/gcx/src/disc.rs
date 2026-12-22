//! Direct disc boot for the emulated IPL. YAGCD chapters 4, 5, 13 and 14.
use super::{HZ, get32, put32, time};
const DI: u32 = 0xcc006000;
const HEADER: u32 = 0x81710000;
const DOL: u32 = HEADER + 0x440;
const BUFFER: u32 = 0x81720000;
const END: u32 = 0x81600000;

fn dma(cmd: u32, offset: u32, dest: u32, len: u32) -> Option<()> {
    put32(DI, 0x54);
    put32(DI + 8, cmd);
    put32(DI + 12, offset >> 2);
    put32(DI + 16, len);
    put32(DI + 20, dest & 0x01ff_ffff);
    put32(DI + 24, len);
    put32(DI + 28, 3);
    let at = time();
    while get32(DI + 28) & 1 != 0 {
        if time().wrapping_sub(at) > HZ {
            return None;
        }
    }
    (get32(DI) & 4 == 0).then_some(())
}

// DI addresses are word based. Use an aligned staging block for short tails.
fn read(mut offset: u32, mut dest: u32, mut len: u32) -> Option<()> {
    offset.checked_add(len)?;
    while len != 0 {
        let start = offset & 3;
        let n = len.min(0x10000 - start);
        let full = if (start | dest & 31) == 0 { n & !31 } else { 0 };
        let count = if full != 0 {
            dma(0xa8000000, offset, dest, full)?;
            full
        } else {
            dma(0xa8000000, offset & !3, BUFFER, (start + n + 31) & !31)?;
            unsafe {
                core::ptr::copy_nonoverlapping(
                    (BUFFER + start) as *const u8,
                    dest as *mut u8,
                    n as usize,
                );
            }
            n
        };
        dest += count;
        offset += count;
        len -= count;
    }
    Some(())
}
pub fn load() -> Option<u32> {
    dma(0xa8000040, 0, HEADER, 32)?;
    read(0, HEADER, 0x440)?;
    if get32(HEADER + 28) != 0xc2339f3d {
        return None;
    }
    let file = get32(HEADER + 0x420);
    let table = get32(HEADER + 0x424);
    let size = get32(HEADER + 0x428);
    let reserve = size.max(get32(HEADER + 0x42c));
    if file < 0x2440 || table < 0x2440 || size < 12 || reserve > 0x1500000 {
        return None;
    }
    let fst = (END - reserve) & !31;
    let limit = fst - 0x2000;
    read(file, DOL, 256)?;
    let entry = get32(DOL + 0xe0);
    let mut executable = false;
    for i in 0..18 {
        let n = get32(DOL + 0x90 + i * 4);
        if n == 0 {
            continue;
        }
        let addr = get32(DOL + 0x48 + i * 4);
        let off = get32(DOL + i * 4);
        let end = addr.checked_add(n)?;
        if addr < 0x80003100 || end > limit || off < 256 {
            return None;
        }
        if i < 7 && entry >= addr && entry.checked_add(4)? <= end {
            executable = true;
        }
    }
    if !executable || entry & 3 != 0 {
        return None;
    }
    let bss = get32(DOL + 0xd8);
    let n = get32(DOL + 0xdc);
    if n != 0 {
        if bss < 0x80003100 || bss.checked_add(n)? > limit {
            return None;
        }
        unsafe {
            core::ptr::write_bytes(bss as *mut u8, 0, n as usize);
        }
    }
    read(table, fst, size)?;
    read(0x440, limit, 0x2000)?;
    for i in 0..18 {
        let n = get32(DOL + 0x90 + i * 4);
        if n != 0 {
            read(
                file.checked_add(get32(DOL + i * 4))?,
                get32(DOL + 0x48 + i * 4),
                n,
            )?;
        }
    }
    for i in 0..8 {
        put32(0x80000000 + i * 4, get32(HEADER + i * 4));
    }
    let pal = matches!(
        get32(HEADER) as u8,
        b'P' | b'D' | b'F' | b'I' | b'S' | b'Y' | b'U' | b'X'
    );
    for (offset, value) in [
        (0x20, 0x0d15ea5e),
        (0x24, 1),
        (0x28, 0x01800000),
        (0x2c, 1),
        (0x34, limit),
        (0x38, fst),
        (0x3c, reserve),
        (0xcc, pal as u32),
        (0xf0, 0x01800000),
        (0xf4, limit),
        (0xf8, 162000000),
        (0xfc, 486000000),
    ] {
        put32(0x80000000 + offset, value);
    }
    Some(entry)
}
