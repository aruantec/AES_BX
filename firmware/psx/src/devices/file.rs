//! The file functions (A(00h)-A(04h), B(32h)-B(36h), B(40h)-B(46h),
//! B(54h)/B(55h)): file handles shared by the "cdrom:" and "bu00:" /
//! "bu10:" devices by device-name prefix; fds 0/1 are the TTY.

use super::card::{self, EV_SW};
use super::{cstr, iso, putc, wild};
use crate::{hw, kernel};
use kernel::KFn;

const TTY: u8 = 1;
const CDROM: u8 = 2;
const CARD: u8 = 3;

#[derive(Clone, Copy)]
struct Fcb {
    dev: u8,
    slot: u8,
    mode: u32,
    pos: u32,
    size: u32,
    /// CD: first sector; card: first block (directory frame index).
    start: u32,
    err: u32,
}

const NONE: Fcb = Fcb {
    dev: 0,
    slot: 0,
    mode: 0,
    pos: 0,
    size: 0,
    start: 0,
    err: 0,
};

struct Files {
    f: [Fcb; 16],
    errno: u32,
    // firstfile/nextfile state
    s_dev: u8,
    s_slot: u8,
    s_dir: iso::Ent,
    s_off: u32,
    s_pat: [u8; 24],
    s_len: u8,
}

static mut F: Files = Files {
    f: [NONE; 16],
    errno: 0,
    s_dev: 0,
    s_slot: 0,
    s_dir: iso::Ent {
        lba: 0,
        size: 0,
        dir: false,
    },
    s_off: 0,
    s_pat: [0; 24],
    s_len: 0,
};

fn st() -> &'static mut Files {
    unsafe { &mut *(&raw mut F) }
}

const FAIL: u32 = u32::MAX;

#[inline(never)]
fn fail(e: u32) -> u32 {
    st().errno = e;
    FAIL
}

/// Split "dev[port]:rest" into (device, slot, rest): letters name the
/// device (any case), hex digits after them the port.
#[inline(never)]
fn device(path: &[u8]) -> Option<(u8, usize, &[u8])> {
    let mut i = 0;
    while i < path.len() && path[i].is_ascii_alphabetic() {
        i += 1;
    }
    let name = &path[..i];
    let mut port = 0u32;
    loop {
        let c = *path.get(i)?;
        i += 1;
        let v = match c {
            b':' => break,
            b'0'..=b'9' => c - b'0',
            _ => (c | 0x20).wrapping_sub(b'a' - 10),
        };
        if v > 15 {
            return None;
        }
        port = port << 4 | v as u32;
    }
    let dev = if wild(b"cdrom", name, false) {
        CDROM
    } else if wild(b"bu", name, false) {
        CARD
    } else if wild(b"tty", name, false) {
        TTY
    } else {
        return None;
    };
    Some((dev, card::slot_of(port), &path[i..]))
}

#[inline(never)]
fn fcb(fd: u32) -> Option<&'static mut Fcb> {
    let f = st().f.get_mut(fd as usize)?;
    if fd < 2 {
        f.dev = TTY; // std in / out (kept zero-initialized in .bss)
    }
    if f.dev == 0 { None } else { Some(f) }
}

#[inline(never)]
fn path<'a>(p: u32) -> &'a [u8] {
    unsafe { cstr(p, 128) }
}

/// Async-mode (bit 15) card file I/O reports through events.
#[inline(never)]
fn card_event(fd: u32, ok: bool) {
    if ok {
        kernel::deliver_event(fd, 4);
    }
    kernel::deliver_event(EV_SW, if ok { 4 } else { 0x8000 });
}

// open(filename, accessmode)
unsafe extern "C" fn k_open(name: u32, mode: u32, _: u32, _: u32) -> u32 {
    let Some((dev, slot, rest)) = device(path(name)) else {
        return fail(0x13);
    };
    let Some(fd) = st()
        .f
        .iter()
        .skip(2)
        .position(|f| f.dev == 0)
        .map(|i| i + 2)
    else {
        return fail(0x18);
    };
    let mut f = Fcb {
        dev,
        slot: slot as u8,
        mode,
        ..NONE
    };
    match dev {
        CDROM => match iso::lookup(rest) {
            Some(e) if !e.dir => {
                f.start = e.lba;
                f.size = e.size;
            }
            _ => return fail(2),
        },
        CARD => {
            let blocks = if mode & 0x200 != 0 {
                (mode >> 16).max(1)
            } else {
                0
            };
            match card::open(slot, rest, blocks) {
                Ok((b, size)) => {
                    f.start = b;
                    f.size = size;
                }
                Err(e) => return fail(e),
            }
        }
        _ => {}
    }
    st().f[fd] = f;
    if dev == CARD && mode & 0x8000 != 0 {
        card_event(fd as u32, true);
    }
    fd as u32
}

// lseek(fd, offset, seektype)
unsafe extern "C" fn k_lseek(fd: u32, off: u32, whence: u32, _: u32) -> u32 {
    let Some(f) = fcb(fd) else {
        return fail(9);
    };
    let base = match whence {
        0 => 0,
        1 => f.pos,
        2 => f.size,
        _ => {
            f.err = 0x16;
            return fail(0x16);
        }
    };
    let p = base.wrapping_add(off);
    if f.dev == CARD && p & 127 != 0 {
        f.err = 0x16;
        return fail(0x16);
    }
    f.pos = p;
    p
}

// read(fd, dst, length)
unsafe extern "C" fn k_read(fd: u32, dst: u32, len: u32, _: u32) -> u32 {
    let Some(f) = fcb(fd) else {
        return fail(9);
    };
    let len = len.min(f.size.saturating_sub(f.pos));
    match f.dev {
        CDROM => {
            let mut done = 0;
            while done < len {
                let pos = f.pos + done;
                let lba = f.start + pos / 2048;
                let i = pos % 2048;
                let d = dst + done;
                if i == 0 && len - done >= 2048 && d & 3 == 0 {
                    let n = (len - done) / 2048;
                    if !super::cd::read(lba, n, d, 0x80) {
                        f.err = 0x10;
                        return fail(0x10);
                    }
                    done += n * 2048;
                } else {
                    let Some(p) = iso::sector(lba) else {
                        f.err = 0x10;
                        return fail(0x10);
                    };
                    let k = (2048 - i).min(len - done);
                    super::copy(d as *mut u8, unsafe { p.add(i as usize) }, k as usize);
                    done += k;
                }
            }
            f.pos += len;
            len
        }
        CARD => card_rw(fd, f, dst, len, false),
        _ => 0,
    }
}

fn card_rw(fd: u32, f: &mut Fcb, buf: u32, len: u32, write: bool) -> u32 {
    if f.pos & 127 != 0 || len & 127 != 0 {
        f.err = 0x16;
        return fail(0x16);
    }
    let ok = card::file_io(f.slot as usize, f.start, f.pos, buf, len, write);
    if f.mode & 0x8000 != 0 {
        card_event(fd, ok);
    }
    if !ok {
        f.err = 0x10;
        return fail(0x10);
    }
    f.pos += len;
    len
}

// write(fd, src, length)
unsafe extern "C" fn k_write(fd: u32, src: u32, len: u32, _: u32) -> u32 {
    let Some(f) = fcb(fd) else {
        return fail(9);
    };
    match f.dev {
        TTY => {
            for i in 0..len {
                putc(unsafe { *((src + i) as *const u8) });
            }
            len
        }
        CARD => {
            let len = len.min(f.size.saturating_sub(f.pos));
            card_rw(fd, f, src, len, true)
        }
        _ => 0,
    }
}

// close(fd)
unsafe extern "C" fn k_close(fd: u32, _: u32, _: u32, _: u32) -> u32 {
    if fd < 2 {
        return fd;
    }
    match fcb(fd) {
        Some(f) => {
            *f = NONE;
            fd
        }
        None => fail(9),
    }
}

/// Fill a direntry: name, attribute, size, next (0), first sector.
#[inline(never)]
fn dirent(dst: u32, name: &[u8], attr: u32, size: u32, sector: u32) -> u32 {
    let n = name.len().min(19);
    super::copy(dst as *mut u8, name.as_ptr(), n);
    for i in n..0x14 {
        hw::w8(dst + i as u32, 0);
    }
    hw::w32(dst + 0x14, attr);
    hw::w32(dst + 0x18, size);
    hw::w32(dst + 0x1C, 0);
    hw::w32(dst + 0x20, sector);
    hw::w32(dst + 0x24, 0);
    dst
}

#[inline(never)]
fn next_match(dst: u32) -> u32 {
    let s = st();
    let pat = unsafe { core::slice::from_raw_parts(s.s_pat.as_ptr(), s.s_len as usize) };
    match s.s_dev {
        CDROM => {
            let dir = s.s_dir;
            match iso::scan(&dir, &mut s.s_off, pat) {
                Some(r) => {
                    let e_lba = super::le32(unsafe { r.add(2) });
                    let e_size = super::le32(unsafe { r.add(10) });
                    dirent(dst, iso::name(r), 0, e_size, e_lba)
                }
                None => 0,
            }
        }
        CARD => {
            let slot = s.s_slot as usize;
            match card::find(slot, pat, card::find_mode(), s.s_off as usize) {
                Ok(Some(i)) => {
                    s.s_off = i as u32 + 1;
                    let d = card::dir(slot).unwrap();
                    let f = d[i];
                    let attr = if f.state == 0x51 { 0x50 } else { 0xA0 };
                    dirent(dst, card::name_of(&f), attr, f.size, (i as u32 + 1) * 64)
                }
                _ => 0,
            }
        }
        _ => 0,
    }
}

// ---- device control blocks ----
//
// The table of tables' DCB array describes the devices: name, flags,
// sector size, description and the driver functions, which take a file
// control block first. firstfile / nextfile go through the DCB's
// entries (+34h / +38h), the way the original does: libraries look a
// device up by name there and hook its functions.

const DCB_FIRSTFILE: u32 = 0x34;
const DCB_NEXTFILE: u32 = 0x38;

static DCB_CDROM: [u8; 6] = *b"cdrom ";
static DCB_BU: [u8; 3] = *b"bu ";
static DCB_TTY: [u8; 4] = *b"tty ";
static DESC_CDROM: [u8; 7] = *b"CD-ROM ";
static DESC_BU: [u8; 12] = *b"MEMORY CARD ";
static DESC_TTY: [u8; 8] = *b"CONSOLE ";

/// Device of the pending firstfile (set before the DCB call).
static mut PENDING: (u8, u8) = (0, 0);

fn dev_name(dev: u8) -> &'static [u8] {
    match dev {
        CDROM => &DCB_CDROM[..5],
        CARD => &DCB_BU[..2],
        _ => &DCB_TTY[..3],
    }
}

/// The DCB of `dev` in the kernel's table (by name, as games do).
fn dcb_of(dev: u8) -> Option<u32> {
    let base = kernel::dcb_table() as u32;
    if base == 0 {
        return None;
    }
    let want = dev_name(dev);
    for i in 0..10 {
        let d = base + i * 0x50;
        let name = hw::r32(d);
        if name != 0 && unsafe { cstr(name, 8) } == want {
            return Some(d);
        }
    }
    None
}

// DCB firstfile(fcb, path, direntry): the device and port come from the
// B(42h) call that set PENDING.
unsafe extern "C" fn dcb_firstfile(_fcb: u32, p: u32, dst: u32, _: u32) -> u32 {
    let (dev, slot) = unsafe { PENDING };
    first_match(dev, slot as usize, path(p), dst)
}

// DCB nextfile(fcb, direntry)
unsafe extern "C" fn dcb_nextfile(_fcb: u32, dst: u32, _: u32, _: u32) -> u32 {
    next_match(dst)
}

unsafe extern "C" fn dcb_unsupported(_: u32, _: u32, _: u32, _: u32) -> u32 {
    FAIL
}

/// Fill the DCBs for "cdrom", "bu" and "tty".
pub fn install_dcbs() {
    let base = kernel::dcb_table() as u32;
    if base == 0 {
        return;
    }
    let devs: [(&[u8], u32, u32, &[u8]); 3] = [
        (&DCB_CDROM, 0x14, 0x800, &DESC_CDROM),
        (&DCB_BU, 0x14, 0x80, &DESC_BU),
        (&DCB_TTY, 0x01, 0x01, &DESC_TTY),
    ];
    for (i, (name, flags, ssize, desc)) in devs.iter().enumerate() {
        let d = base + i as u32 * 0x50;
        hw::w32(d, name.as_ptr() as u32);
        hw::w32(d + 4, *flags);
        hw::w32(d + 8, *ssize);
        hw::w32(d + 0xC, desc.as_ptr() as u32);
        let mut o = 0x10;
        while o < 0x50 {
            hw::w32(d + o, dcb_unsupported as *const () as u32);
            o += 4;
        }
        if i < 2 {
            hw::w32(d + DCB_FIRSTFILE, dcb_firstfile as *const () as u32);
            hw::w32(d + DCB_NEXTFILE, dcb_nextfile as *const () as u32);
        }
    }
}

// B(42h) firstfile(filename, direntry): through the device's DCB.
unsafe extern "C" fn k_firstfile(name: u32, dst: u32, _: u32, _: u32) -> u32 {
    st().s_dev = 0;
    let Some((dev, slot, rest)) = device(path(name)) else {
        return 0;
    };
    unsafe { PENDING = (dev, slot as u8) };
    match dcb_of(dev).map(|d| hw::r32(d + DCB_FIRSTFILE)) {
        Some(f) if f != 0 => {
            let fcb = kernel::fcb_table() as u32;
            kernel::call_user3(f, fcb, rest.as_ptr() as u32, dst)
        }
        _ => first_match(dev, slot, rest, dst),
    }
}

fn first_match(dev: u8, slot: usize, rest: &[u8], dst: u32) -> u32 {
    let s = st();
    s.s_dev = 0;
    let pat = match dev {
        CDROM => {
            let Some((dir, last)) = iso::split(rest) else {
                return 0;
            };
            s.s_dir = dir;
            last
        }
        CARD => {
            // Always re-read: games list the card to notice changes. The
            // directory read reports like the original's low-level card
            // read: a HwCARD event (games wait for it after firstfile).
            let r = card::load(slot);
            kernel::deliver_event(card::EV_HW, card::spec(r));
            if r != card::OK {
                return 0;
            }
            rest
        }
        _ => return 0,
    };
    let pat = if pat.is_empty() { b"*" as &[u8] } else { pat };
    let n = pat.len().min(24);
    s.s_pat[..n].copy_from_slice(&pat[..n]);
    s.s_len = n as u8;
    s.s_dev = dev;
    s.s_slot = slot as u8;
    s.s_off = 0;
    next_match(dst)
}

// B(43h) nextfile(direntry): through the DCB of the listed device.
unsafe extern "C" fn k_nextfile(dst: u32, _: u32, _: u32, _: u32) -> u32 {
    let dev = st().s_dev;
    match dcb_of(dev).map(|d| hw::r32(d + DCB_NEXTFILE)) {
        Some(f) if f != 0 && dev != 0 => kernel::call_user3(f, kernel::fcb_table() as u32, dst, 0),
        _ => next_match(dst),
    }
}

/// Card-only operations on the card named by `p`: 0 format, 1 erase,
/// 2 undelete, 3 rename to `new`.
#[inline(never)]
fn card_op(p: u32, op: u8, new: &[u8]) -> u32 {
    let r = match device(path(p)) {
        Some((CARD, slot, rest)) => match op {
            0 => {
                if card::format(slot) {
                    Ok(())
                } else {
                    Err(0x10)
                }
            }
            1 => card::set_deleted(slot, rest, true),
            2 => card::set_deleted(slot, rest, false),
            _ => card::rename(slot, rest, new),
        },
        Some(_) => return 0,
        None => Err(0x13),
    };
    match r {
        Ok(()) => 1,
        Err(e) => {
            st().errno = e;
            0
        }
    }
}

// B(41h) format(devicename)
unsafe extern "C" fn k_format(name: u32, _: u32, _: u32, _: u32) -> u32 {
    card_op(name, 0, &[])
}

// B(44h) rename(old, new)
unsafe extern "C" fn k_rename(old: u32, new: u32, _: u32, _: u32) -> u32 {
    match device(path(new)) {
        Some((CARD, _, rest)) => card_op(old, 3, rest),
        _ => fail(0x12) & 0,
    }
}

// B(45h) erase(filename) / B(46h) undelete(filename)
unsafe extern "C" fn k_erase(name: u32, _: u32, _: u32, _: u32) -> u32 {
    card_op(name, 1, &[])
}

unsafe extern "C" fn k_undelete(name: u32, _: u32, _: u32, _: u32) -> u32 {
    card_op(name, 2, &[])
}

// B(40h) cd(path)
unsafe extern "C" fn k_chdir(name: u32, _: u32, _: u32, _: u32) -> u32 {
    match device(path(name)) {
        Some((CDROM, _, rest)) => {
            iso::invalidate();
            iso::chdir(rest) as u32
        }
        _ => 0,
    }
}

// B(54h) _get_errno() / B(55h) _get_error(fd)
unsafe extern "C" fn k_errno(_: u32, _: u32, _: u32, _: u32) -> u32 {
    st().errno
}

unsafe extern "C" fn k_fd_error(fd: u32, _: u32, _: u32, _: u32) -> u32 {
    match fcb(fd) {
        Some(f) => f.err,
        None => FAIL,
    }
}

/// The boot loader's view: (first sector, size) of a "cdrom:" file.
pub fn cd_file(p: &[u8]) -> Option<iso::Ent> {
    match device(p) {
        Some((CDROM, _, rest)) => iso::lookup(rest).filter(|e| !e.dir),
        _ => None,
    }
}

pub fn install() {
    install_dcbs();
    let fns: [KFn; 5] = [k_open, k_lseek, k_read, k_write, k_close];
    for (i, &f) in fns.iter().enumerate() {
        kernel::set_a(i, f);
        kernel::set_b(0x32 + i, f);
    }
    let b: &[(usize, KFn)] = &[
        (0x40, k_chdir),
        (0x41, k_format),
        (0x42, k_firstfile),
        (0x43, k_nextfile),
        (0x44, k_rename),
        (0x45, k_erase),
        (0x46, k_undelete),
        (0x54, k_errno),
        (0x55, k_fd_error),
    ];
    for &(n, f) in b {
        kernel::set_b(n, f);
    }
}
