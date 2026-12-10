//! Console output on the expansion-2 DUART (the debug TTY): putchar,
//! puts, printf; input stubs.

const TTY: u32 = 0x1F80_2023;

#[inline(always)]
pub fn putc(c: u8) {
    unsafe { core::ptr::write_volatile(TTY as *mut u8, c) }
}

pub fn puts_str(s: &str) {
    for b in s.bytes() {
        putc(b);
    }
}

pub fn put_hex(v: u32) {
    for i in (0..8).rev() {
        let d = ((v >> (i * 4)) & 15) as u8;
        putc(if d < 10 { b'0' + d } else { b'A' - 10 + d });
    }
}

fn put_cstr(p: u32) {
    if p == 0 {
        return;
    }
    let mut p = p;
    loop {
        let c = unsafe { *(p as *const u8) };
        if c == 0 {
            return;
        }
        putc(c);
        p += 1;
    }
}

pub unsafe extern "C" fn putchar(c: u32, _: u32, _: u32, _: u32) -> u32 {
    putc(c as u8);
    c & 0xFF
}

pub unsafe extern "C" fn puts(s: u32, _: u32, _: u32, _: u32) -> u32 {
    put_cstr(s);
    putc(b'\n');
    0
}

/// getchar: no input device — end of file.
pub unsafe extern "C" fn getchar(_: u32, _: u32, _: u32, _: u32) -> u32 {
    0xFFFF_FFFF
}

/// gets: no input device — an empty line.
pub unsafe extern "C" fn gets(d: u32, _: u32, _: u32, _: u32) -> u32 {
    if d != 0 {
        unsafe { *(d as *mut u8) = 0 };
    }
    d
}

/// Output sink that counts characters.
struct Out(u32);

impl Out {
    fn c(&mut self, b: u8) {
        putc(b);
        self.0 += 1;
    }

    fn pad(&mut self, n: i32, b: u8) {
        for _ in 0..n.max(0) {
            self.c(b);
        }
    }
}

/// printf body: `args` points at the spilled argument words (format
/// string first). Supports %d %i %u %x %X %o %p %c %s %%, the flags
/// '-', '0', '+', ' ', '#', a width / precision (also '*') and the
/// 'l' / 'h' length prefixes (ignored: everything is 32-bit).
#[unsafe(no_mangle)]
unsafe extern "C" fn k_printf_args(args: *const u32) -> u32 {
    unsafe {
        let mut ap = args;
        let mut next = || {
            let v = *ap;
            ap = ap.add(1);
            v
        };
        let mut f = next();
        let mut out = Out(0);
        if f == 0 {
            return 0;
        }
        let ch = |p: u32| *(p as *const u8);
        loop {
            let c = ch(f);
            f += 1;
            if c == 0 {
                break;
            }
            if c != b'%' {
                out.c(c);
                continue;
            }
            let (mut left, mut zero, mut plus, mut space, mut alt) =
                (false, false, false, false, false);
            loop {
                match ch(f) {
                    b'-' => left = true,
                    b'0' => zero = true,
                    b'+' => plus = true,
                    b' ' => space = true,
                    b'#' => alt = true,
                    _ => break,
                }
                f += 1;
            }
            let mut width = 0i32;
            if ch(f) == b'*' {
                width = next() as i32;
                if width < 0 {
                    left = true;
                    width = -width;
                }
                f += 1;
            } else {
                while ch(f).is_ascii_digit() {
                    width = width * 10 + (ch(f) - b'0') as i32;
                    f += 1;
                }
            }
            let mut prec = -1i32;
            if ch(f) == b'.' {
                f += 1;
                prec = 0;
                if ch(f) == b'*' {
                    prec = next() as i32;
                    f += 1;
                } else {
                    while ch(f).is_ascii_digit() {
                        prec = prec * 10 + (ch(f) - b'0') as i32;
                        f += 1;
                    }
                }
            }
            while matches!(ch(f), b'l' | b'h') {
                f += 1;
            }
            let conv = ch(f);
            if conv == 0 {
                break;
            }
            f += 1;
            match conv {
                b'%' => out.c(b'%'),
                b'c' => {
                    if !left {
                        out.pad(width - 1, b' ');
                    }
                    out.c(next() as u8);
                    if left {
                        out.pad(width - 1, b' ');
                    }
                }
                b's' => {
                    let s = next();
                    let s = if s == 0 {
                        "(null)\0".as_ptr() as u32
                    } else {
                        s
                    };
                    let mut n = 0i32;
                    while ch(s + n as u32) != 0 && (prec < 0 || n < prec) {
                        n += 1;
                    }
                    if !left {
                        out.pad(width - n, b' ');
                    }
                    for i in 0..n {
                        out.c(ch(s + i as u32));
                    }
                    if left {
                        out.pad(width - n, b' ');
                    }
                }
                b'd' | b'i' | b'u' | b'x' | b'X' | b'o' | b'p' => {
                    let v = next();
                    let (base, upper) = match conv {
                        b'x' | b'p' => (16, false),
                        b'X' => (16, true),
                        b'o' => (8, false),
                        _ => (10, false),
                    };
                    let signed = matches!(conv, b'd' | b'i');
                    let neg = signed && (v as i32) < 0;
                    let mut m = if neg {
                        (v as i32).wrapping_neg() as u32
                    } else {
                        v
                    };
                    let mut buf = [0u8; 12];
                    let mut n = 0usize;
                    while m != 0 || (n == 0 && prec != 0) {
                        let d = (m % base) as u8;
                        buf[n] = if d < 10 {
                            b'0' + d
                        } else if upper {
                            b'A' - 10 + d
                        } else {
                            b'a' - 10 + d
                        };
                        n += 1;
                        m /= base;
                    }
                    let digits = n as i32;
                    let zeros = if prec > digits { prec - digits } else { 0 };
                    let sign: &[u8] = if neg {
                        b"-"
                    } else if signed && plus {
                        b"+"
                    } else if signed && space {
                        b" "
                    } else if alt && base == 16 && v != 0 {
                        if upper { b"0X" } else { b"0x" }
                    } else if alt && base == 8 && v != 0 {
                        b"0"
                    } else {
                        b""
                    };
                    let body = sign.len() as i32 + zeros + digits;
                    let zero_pad = zero && !left && prec < 0;
                    if !left && !zero_pad {
                        out.pad(width - body, b' ');
                    }
                    for &b in sign {
                        out.c(b);
                    }
                    if zero_pad {
                        out.pad(width - body, b'0');
                    }
                    out.pad(zeros, b'0');
                    while n > 0 {
                        n -= 1;
                        out.c(buf[n]);
                    }
                    if left {
                        out.pad(width - body, b' ');
                    }
                }
                other => {
                    out.c(b'%');
                    out.c(other);
                }
            }
        }
        out.0
    }
}
