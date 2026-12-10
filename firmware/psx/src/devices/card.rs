//! Memory cards ("bu00:" slot 1, "bu10:" slot 2): the SIO0 sector
//! read/write protocol, the directory frames of block 0 (15 file blocks,
//! names, block chains) and the card side of the file functions, plus the
//! low-level _card_* API and its events.

use super::pad::{self, ACK_CARD, ACK_FIRST, SIO_BUSY, deselect, select, xfer};
use super::{le32, wild};
use crate::kernel;
use kernel::KFn;

pub const EV_HW: u32 = 0xF000_0011;
pub const EV_SW: u32 = 0xF400_0001;

// Transfer results (also the documented _card_status values).
pub const OK: u8 = 0x01;
pub const NOCARD: u8 = 0x11;
pub const ERR: u8 = 0x21;
/// Readable but without the "MC" header.
pub const UNFORMATTED: u8 = 0x22;

#[derive(Clone, Copy)]
pub struct Frame {
    pub state: u8,
    /// Next block's frame index (0..14), FFh = none.
    pub next: u8,
    pub size: u32,
    pub name: [u8; 21],
}

const FREE: Frame = Frame {
    state: 0xA0,
    next: 0xFF,
    size: 0,
    name: [0; 21],
};
/// Zero-initialized (.bss) placeholder until a directory is loaded.
const EMPTY: Frame = Frame {
    state: 0,
    next: 0,
    size: 0,
    name: [0; 21],
};

struct Slot {
    valid: u8,
    stat: u8,
    dir: [Frame; 15],
}

struct Cards {
    slot: [Slot; 2],
    auto_format: u8,
    find_mode: u8,
    chan: u32,
    tmp: [u8; 128],
}

static mut C: Cards = Cards {
    slot: [
        Slot {
            valid: 0,
            stat: 0,
            dir: [EMPTY; 15],
        },
        Slot {
            valid: 0,
            stat: 0,
            dir: [EMPTY; 15],
        },
    ],
    auto_format: 0,
    find_mode: 0,
    chan: 0,
    tmp: [0; 128],
};

fn st() -> &'static mut Cards {
    unsafe { &mut *(&raw mut C) }
}

pub fn slot_of(port: u32) -> usize {
    ((port >> 4) & 1) as usize
}

/// Expect `want` back for `tx`, with ACK.
#[inline(never)]
fn expect(tx: u8, want: u8) -> bool {
    let (r, a) = xfer(tx, ACK_CARD);
    a && r == want
}

/// One read ("R") or write ("W") command on the selected card.
#[inline(never)]
fn transfer(sec: u32, buf: *mut u8, write: bool) -> u8 {
    if !xfer(0x81, ACK_FIRST).1 || !xfer(if write { 0x57 } else { 0x52 }, ACK_CARD).1 {
        return NOCARD;
    }
    let (m, l) = ((sec >> 8) as u8, sec as u8);
    if !(expect(0, 0x5A) && expect(0, 0x5D) && xfer(m, ACK_CARD).1 && xfer(l, ACK_CARD).1) {
        return ERR;
    }
    if !write && !(expect(0, 0x5C) && expect(0, 0x5D) && expect(0, m) && expect(0, l)) {
        return ERR;
    }
    let mut chk = m ^ l;
    for i in 0..128 {
        let p = unsafe { buf.add(i) };
        let (b, a) = xfer(if write { unsafe { *p } } else { 0 }, ACK_CARD);
        if !a {
            return ERR;
        }
        let v = if write { unsafe { *p } } else { b };
        if !write {
            unsafe { *p = b };
        }
        chk ^= v;
    }
    let ok = if write {
        xfer(chk, ACK_CARD).1 && expect(0, 0x5C) && expect(0, 0x5D)
    } else {
        expect(0, chk)
    };
    if ok && xfer(0, 0).0 == 0x47 { OK } else { ERR }
}

/// One sector transfer with retries; records the slot's status.
#[inline(never)]
pub fn sector(slot: usize, sec: u32, buf: *mut u8, write: bool) -> u8 {
    let mut r = ERR;
    unsafe { SIO_BUSY = 1 };
    for _ in 0..3 {
        select(slot as u32);
        r = transfer(sec, buf, write);
        deselect();
        if r != ERR {
            break;
        }
    }
    unsafe { SIO_BUSY = 0 };
    let s = &mut st().slot[slot];
    s.stat = r;
    if r != OK {
        s.valid = 0;
    }
    r
}

/// Start a read command only far enough to get the FLAG byte.
fn probe(slot: usize) -> Option<u8> {
    unsafe { SIO_BUSY = 1 };
    select(slot as u32);
    let mut flag = None;
    if xfer(0x81, ACK_FIRST).1 {
        let (f, a) = xfer(0x52, ACK_CARD);
        if a {
            flag = Some(f);
        }
    }
    deselect();
    unsafe { SIO_BUSY = 0 };
    flag
}

fn tmp() -> *mut u8 {
    st().tmp.as_mut_ptr()
}

#[inline(never)]
fn clear_tmp() {
    for b in st().tmp.iter_mut() {
        *b = 0;
    }
}

/// Write `tmp` to `sec` with its XOR checksum in the last byte.
#[inline(never)]
fn put_frame(slot: usize, sec: u32) -> bool {
    let t = &mut st().tmp;
    t[127] = t[..127].iter().fold(0, |a, b| a ^ b);
    sector(slot, sec, tmp(), true) == OK
}

#[inline(never)]
fn write_dir(slot: usize, i: usize) -> bool {
    let f = st().slot[slot].dir[i];
    clear_tmp();
    let t = &mut st().tmp;
    t[0] = f.state;
    t[4..8].copy_from_slice(&f.size.to_le_bytes());
    if f.next == 0xFF {
        t[8] = 0xFF;
        t[9] = 0xFF;
    } else {
        t[8] = f.next;
    }
    t[10..31].copy_from_slice(&f.name);
    put_frame(slot, 1 + i as u32)
}

/// Write an empty file system: header, 15 free blocks, an empty broken
/// sector list, the write-test frame.
pub fn format(slot: usize) -> bool {
    let s = &mut st().slot[slot];
    s.valid = 0;
    clear_tmp();
    st().tmp[0] = b'M';
    st().tmp[1] = b'C';
    if !put_frame(slot, 0) || !put_frame(slot, 63) {
        return false;
    }
    for i in 0..15 {
        st().slot[slot].dir[i] = FREE;
        if !write_dir(slot, i) {
            return false;
        }
    }
    for sec in 16..36 {
        clear_tmp();
        let t = &mut st().tmp;
        t[..4].fill(0xFF);
        t[8] = 0xFF;
        t[9] = 0xFF;
        if !put_frame(slot, sec) {
            return false;
        }
    }
    st().slot[slot].valid = 1;
    true
}

/// Read the directory into the cache. OK / NOCARD / ERR / UNFORMATTED.
#[inline(never)]
pub fn load(slot: usize) -> u8 {
    let r = sector(slot, 0, tmp(), false);
    if r != OK {
        return r;
    }
    if st().tmp[0] != b'M' || st().tmp[1] != b'C' {
        if st().auto_format != 0 && format(slot) {
            return OK;
        }
        return UNFORMATTED;
    }
    for i in 0..15 {
        let r = sector(slot, 1 + i as u32, tmp(), false);
        if r != OK {
            return r;
        }
        let t = &st().tmp;
        let mut f = Frame {
            state: t[0],
            next: t[8],
            size: le32(t[4..].as_ptr()),
            name: [0; 21],
        };
        if t[9] == 0xFF || f.next > 14 {
            f.next = 0xFF;
        }
        f.name[..20].copy_from_slice(&t[10..30]);
        st().slot[slot].dir[i] = f;
    }
    st().slot[slot].valid = 1;
    OK
}

/// The cached directory, loading it when needed.
#[inline(never)]
pub fn dir(slot: usize) -> Result<&'static mut [Frame; 15], u32> {
    if st().slot[slot].valid == 0 && load(slot) != OK {
        return Err(0x10);
    }
    Ok(&mut st().slot[slot].dir)
}

pub fn name_of(f: &Frame) -> &[u8] {
    let n = f.name.iter().position(|&c| c == 0).unwrap_or(20);
    &f.name[..n]
}

/// Index of the first file (deleted ones with `deleted`) at or after
/// `from` whose name matches `pat`.
#[inline(never)]
pub fn find(slot: usize, pat: &[u8], deleted: bool, from: usize) -> Result<Option<usize>, u32> {
    let d = dir(slot)?;
    let want = if deleted { 0xA1 } else { 0x51 };
    Ok((from..15).find(|&i| d[i].state == want && wild(pat, name_of(&d[i]), false)))
}

pub fn find_mode() -> bool {
    st().find_mode != 0
}

/// Open (or with `blocks` != 0 create) a file: its first block and size.
#[inline(never)]
pub fn open(slot: usize, name: &[u8], blocks: u32) -> Result<(u32, u32), u32> {
    if name.is_empty() || name.len() > 20 {
        return Err(2);
    }
    let found = find(slot, name, false, 0)?;
    if blocks == 0 {
        return match found {
            Some(i) => Ok((i as u32, st().slot[slot].dir[i].size)),
            None => Err(2),
        };
    }
    if found.is_some() {
        return Err(0x11);
    }
    let d = &mut st().slot[slot].dir;
    let mut pick = [0u8; 15];
    let mut n = 0;
    for i in 0..15 {
        if d[i].state & 0xF0 == 0xA0 && n < blocks as usize {
            pick[n] = i as u8;
            n += 1;
        }
    }
    if n < blocks as usize {
        return Err(0x1C);
    }
    for k in 0..n {
        let i = pick[k] as usize;
        let mut f = FREE;
        f.state = if k == 0 {
            0x51
        } else if k + 1 == n {
            0x53
        } else {
            0x52
        };
        f.next = if k + 1 == n { 0xFF } else { pick[k + 1] };
        if k == 0 {
            f.size = blocks * 0x2000;
            f.name[..name.len()].copy_from_slice(name);
        }
        d[i] = f;
    }
    for k in 0..n {
        if !write_dir(slot, pick[k] as usize) {
            return Err(0x10);
        }
    }
    Ok((pick[0] as u32, blocks * 0x2000))
}

/// Mark a file's chain deleted (A1h-A3h) or back in use (51h-53h).
pub fn set_deleted(slot: usize, name: &[u8], del: bool) -> Result<(), u32> {
    let Some(first) = find(slot, name, !del, 0)? else {
        return Err(2);
    };
    if !del && find(slot, name, false, 0)?.is_some() {
        return Err(0x11);
    }
    let mut i = first;
    for _ in 0..15 {
        let f = &mut st().slot[slot].dir[i];
        f.state = (f.state & 0x0F) | if del { 0xA0 } else { 0x50 };
        let next = f.next;
        if !write_dir(slot, i) {
            return Err(0x10);
        }
        if next == 0xFF {
            break;
        }
        i = next as usize;
    }
    Ok(())
}

pub fn rename(slot: usize, old: &[u8], new: &[u8]) -> Result<(), u32> {
    if new.is_empty() || new.len() > 20 {
        return Err(2);
    }
    let Some(i) = find(slot, old, false, 0)? else {
        return Err(2);
    };
    if find(slot, new, false, 0)?.is_some() {
        return Err(0x11);
    }
    let f = &mut st().slot[slot].dir[i];
    f.name = [0; 21];
    f.name[..new.len()].copy_from_slice(new);
    if write_dir(slot, i) {
        Ok(())
    } else {
        Err(0x10)
    }
}

/// Read or write 128-byte sectors of a file starting at byte `pos`.
#[inline(never)]
pub fn file_io(slot: usize, first: u32, pos: u32, buf: u32, len: u32, write: bool) -> bool {
    let mut done = 0;
    while done < len {
        let p = pos + done;
        let mut b = first as usize;
        for _ in 0..p / 0x2000 {
            let n = st().slot[slot].dir[b.min(14)].next;
            if n == 0xFF {
                return false;
            }
            b = n as usize;
        }
        let sec = (b as u32 + 1) * 64 + (p % 0x2000) / 128;
        if sector(slot, sec, (buf + done) as *mut u8, write) != OK {
            return false;
        }
        done += 128;
    }
    true
}

// ---- kernel table entries ----

// B(4Ah) InitCard(pad_enable)
unsafe extern "C" fn k_init(pad_enable: u32, _: u32, _: u32, _: u32) -> u32 {
    pad::set_enabled(pad_enable != 0);
    for s in st().slot.iter_mut() {
        s.stat = OK;
        s.valid = 0;
    }
    0
}

// B(4Bh) StartCard() / B(4Ch) StopCard(): transfers run synchronously,
// nothing to start or stop.
unsafe extern "C" fn k_start(_: u32, _: u32, _: u32, _: u32) -> u32 {
    1
}

// A(55h)/A(70h) _bu_init()
unsafe extern "C" fn k_bu_init(_: u32, _: u32, _: u32, _: u32) -> u32 {
    st().auto_format = 0;
    for s in st().slot.iter_mut() {
        s.valid = 0;
    }
    0
}

/// Map a transfer result to a card event spec.
pub(crate) fn spec(r: u8) -> u32 {
    match r {
        OK => 0x0004,
        NOCARD => 0x0100,
        UNFORMATTED => 0x2000,
        _ => 0x8000,
    }
}

// A(ABh) _card_info(port) / B(4Dh)
unsafe extern "C" fn k_info(port: u32, _: u32, _: u32, _: u32) -> u32 {
    st().chan = port;
    let slot = slot_of(port);
    let ev = match probe(slot) {
        None => {
            st().slot[slot].stat = NOCARD;
            st().slot[slot].valid = 0;
            0x0100
        }
        Some(f) => {
            st().slot[slot].stat = OK;
            if f & 0x08 != 0 {
                st().slot[slot].valid = 0;
                0x2000
            } else if f & 0x04 != 0 {
                0x8000
            } else {
                0x0004
            }
        }
    };
    kernel::deliver_event(EV_SW, ev);
    1
}

// A(ACh) _card_load(port): read the directory.
unsafe extern "C" fn k_load(port: u32, _: u32, _: u32, _: u32) -> u32 {
    st().chan = port;
    let r = load(slot_of(port));
    kernel::deliver_event(EV_SW, spec(r));
    1
}

// A(ADh) _card_auto(flag)
unsafe extern "C" fn k_auto(flag: u32, _: u32, _: u32, _: u32) -> u32 {
    st().auto_format = (flag != 0) as u8;
    0
}

// A(AFh) card_write_test(port): rewrite sector 3Fh unchanged (clears the
// card's "new card" flag without touching data).
unsafe extern "C" fn k_write_test(port: u32, _: u32, _: u32, _: u32) -> u32 {
    let slot = slot_of(port);
    let mut r = sector(slot, 0x3F, tmp(), false);
    if r == OK {
        r = sector(slot, 0x3F, tmp(), true);
    }
    kernel::deliver_event(EV_HW, spec(r));
    (r == OK) as u32
}

fn rw(port: u32, sec: u32, buf: u32, write: bool) -> u32 {
    if sec > 0x3FF {
        return 0;
    }
    st().chan = port;
    let r = sector(slot_of(port), sec, buf as *mut u8, write);
    kernel::deliver_event(EV_HW, spec(r));
    1
}

// B(4Eh) _card_write(port, sector, src)
unsafe extern "C" fn k_write(port: u32, sec: u32, src: u32, _: u32) -> u32 {
    rw(port, sec, src, true)
}

// B(4Fh) _card_read(port, sector, dst)
unsafe extern "C" fn k_read(port: u32, sec: u32, dst: u32, _: u32) -> u32 {
    rw(port, sec, dst, false)
}

// B(50h) _new_card(): the card-changed flag is never treated as an error.
unsafe extern "C" fn k_new_card(_: u32, _: u32, _: u32, _: u32) -> u32 {
    1
}

// B(58h) _card_chan()
unsafe extern "C" fn k_chan(_: u32, _: u32, _: u32, _: u32) -> u32 {
    st().chan
}

// B(5Ch) _card_status(slot) / B(5Dh) _card_wait(slot)
unsafe extern "C" fn k_status(slot: u32, _: u32, _: u32, _: u32) -> u32 {
    match st().slot[(slot & 1) as usize].stat {
        0 | UNFORMATTED => OK as u32,
        s => s as u32,
    }
}

// C(1Ah) set_card_find_mode(mode) / C(1Dh) get_card_find_mode()
unsafe extern "C" fn k_set_find(mode: u32, _: u32, _: u32, _: u32) -> u32 {
    st().find_mode = (mode != 0) as u8;
    0
}

unsafe extern "C" fn k_get_find(_: u32, _: u32, _: u32, _: u32) -> u32 {
    st().find_mode as u32
}

pub fn install() {
    let a: &[(usize, KFn)] = &[
        (0x55, k_bu_init),
        (0x70, k_bu_init),
        (0xAB, k_info),
        (0xAC, k_load),
        (0xAD, k_auto),
        (0xAF, k_write_test),
    ];
    for &(n, f) in a {
        kernel::set_a(n, f);
    }
    let b: &[(usize, KFn)] = &[
        (0x4A, k_init),
        (0x4B, k_start),
        (0x4C, k_start),
        (0x4D, k_info),
        (0x4E, k_write),
        (0x4F, k_read),
        (0x50, k_new_card),
        (0x58, k_chan),
        (0x5C, k_status),
        (0x5D, k_status),
    ];
    for &(n, f) in b {
        kernel::set_b(n, f);
    }
    kernel::set_c(0x1A, k_set_find);
    kernel::set_c(0x1D, k_get_find);
}
