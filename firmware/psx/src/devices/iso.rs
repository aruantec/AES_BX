//! ISO9660 reader for the "cdrom:" device: volume descriptor, directory
//! records, path lookup (case-insensitive, ";1" optional) and the
//! firstfile/nextfile directory scan.

use super::{cd, le32, wild};

#[derive(Clone, Copy)]
pub struct Ent {
    pub lba: u32,
    pub size: u32,
    pub dir: bool,
}

#[repr(C, align(4))]
struct Buf([u8; 2048]);

static mut BUF: Buf = Buf([0; 2048]);
/// The sector in BUF, plus one (0 = none). All state here is zero-initialized
/// (.bss): nothing depends on initialized data.
static mut BUF_TAG: u32 = 0;
/// chdir target; lba 0 = the root directory.
static mut CWD: Ent = Ent {
    lba: 0,
    size: 0,
    dir: false,
};

pub fn invalidate() {
    unsafe { BUF_TAG = 0 };
}

/// One 2048-byte sector through the shared buffer.
#[inline(never)]
pub fn sector(lba: u32) -> Option<*const u8> {
    let p = &raw mut BUF as *mut u8;
    unsafe {
        if BUF_TAG != lba + 1 {
            BUF_TAG = 0;
            if !cd::read(lba, 1, p as u32, 0x80) {
                return None;
            }
            BUF_TAG = lba + 1;
        }
    }
    Some(p)
}

#[inline(never)]
fn record(r: *const u8) -> Ent {
    Ent {
        lba: le32(unsafe { r.add(2) }),
        size: le32(unsafe { r.add(10) }),
        dir: unsafe { *r.add(25) } & 2 != 0,
    }
}

/// The record's file identifier.
pub fn name<'a>(r: *const u8) -> &'a [u8] {
    unsafe { core::slice::from_raw_parts(r.add(33), *r.add(32) as usize) }
}

pub fn root() -> Option<Ent> {
    let p = sector(16)?;
    let id = unsafe { core::slice::from_raw_parts(p, 6) };
    if id != b"\x01CD001" {
        return None;
    }
    Some(record(unsafe { p.add(156) }))
}

/// Find the next record at or after byte offset `*off` of `dir` whose
/// name matches `pat` ("." and ".." skipped). The returned record stays
/// valid until the next sector read.
#[inline(never)]
pub fn scan(dir: &Ent, off: &mut u32, pat: &[u8]) -> Option<*const u8> {
    while *off < dir.size {
        let p = sector(dir.lba + *off / 2048)?;
        let i = *off % 2048;
        let len = if i > 2048 - 34 {
            0
        } else {
            (unsafe { *p.add(i as usize) }) as u32
        };
        if len == 0 {
            *off = (*off / 2048 + 1) * 2048;
            continue;
        }
        *off += len;
        let r = unsafe { p.add(i as usize) };
        let n = name(r);
        if n.len() == 1 && n[0] <= 1 {
            continue;
        }
        if wild(pat, n, true) {
            return Some(r);
        }
    }
    None
}

/// Split a "cdrom:" path (device prefix already removed) into the
/// directory to search and the last component.
#[inline(never)]
pub fn split(path: &[u8]) -> Option<(Ent, &[u8])> {
    let abs = matches!(path.first(), Some(b'\\') | Some(b'/'));
    let cwd = unsafe { CWD };
    let mut cur = if abs || cwd.lba == 0 { root()? } else { cwd };
    // Walk every separator-terminated component; the rest is the name.
    let mut start = 0;
    for i in 0..path.len() {
        if path[i] == b'\\' || path[i] == b'/' {
            if i > start {
                if !cur.dir {
                    return None;
                }
                let mut off = 0;
                cur = record(scan(&cur, &mut off, &path[start..i])?);
            }
            start = i + 1;
        }
    }
    if !cur.dir {
        return None;
    }
    Some((cur, &path[start..]))
}

#[inline(never)]
pub fn lookup(path: &[u8]) -> Option<Ent> {
    let (dir, last) = split(path)?;
    if last.is_empty() {
        return Some(dir);
    }
    let mut off = 0;
    Some(record(scan(&dir, &mut off, last)?))
}

pub fn chdir(path: &[u8]) -> bool {
    match lookup(path) {
        Some(e) if e.dir => {
            unsafe { CWD = e };
            true
        }
        _ => false,
    }
}
