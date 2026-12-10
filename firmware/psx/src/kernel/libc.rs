//! The A0h C library: strings, memory, conversions, qsort / bsearch,
//! rand. NULL pointers are tolerated (they return 0 / NULL).

#[inline(always)]
fn ld(p: u32) -> u8 {
    unsafe { *(p as *const u8) }
}

#[inline(always)]
fn st(p: u32, v: u8) {
    unsafe { *(p as *mut u8) = v }
}

fn len(s: u32) -> u32 {
    let mut n = 0;
    while ld(s + n) != 0 {
        n += 1;
    }
    n
}

fn has(list: u32, c: u8) -> bool {
    let mut p = list;
    loop {
        let x = ld(p);
        if x == 0 {
            return false;
        }
        if x == c {
            return true;
        }
        p += 1;
    }
}

pub unsafe extern "C" fn strcat(d: u32, s: u32, _: u32, _: u32) -> u32 {
    if d == 0 || s == 0 {
        return 0;
    }
    unsafe { strcpy(d + len(d), s, 0, 0) };
    d
}

pub unsafe extern "C" fn strncat(d: u32, s: u32, n: u32, _: u32) -> u32 {
    if d == 0 || s == 0 {
        return 0;
    }
    let mut p = d + len(d);
    let mut i = 0;
    while i < n {
        let c = ld(s + i);
        if c == 0 {
            break;
        }
        st(p, c);
        p += 1;
        i += 1;
    }
    st(p, 0);
    d
}

fn cmp(a: u32, b: u32, n: u32) -> u32 {
    if a == 0 || b == 0 {
        return if a == b {
            0
        } else if a == 0 {
            -1i32 as u32
        } else {
            1
        };
    }
    let mut i = 0;
    while i < n {
        let (x, y) = (ld(a + i), ld(b + i));
        if x != y {
            return (x as i32 - y as i32) as u32;
        }
        if x == 0 {
            break;
        }
        i += 1;
    }
    0
}

pub unsafe extern "C" fn strcmp(a: u32, b: u32, _: u32, _: u32) -> u32 {
    cmp(a, b, u32::MAX)
}

pub unsafe extern "C" fn strncmp(a: u32, b: u32, n: u32, _: u32) -> u32 {
    cmp(a, b, n)
}

pub unsafe extern "C" fn strcpy(d: u32, s: u32, _: u32, _: u32) -> u32 {
    if d == 0 || s == 0 {
        return 0;
    }
    let mut i = 0;
    loop {
        let c = ld(s + i);
        st(d + i, c);
        if c == 0 {
            return d;
        }
        i += 1;
    }
}

pub unsafe extern "C" fn strncpy(d: u32, s: u32, n: u32, _: u32) -> u32 {
    if d == 0 || s == 0 {
        return 0;
    }
    let mut i = 0;
    let mut end = false;
    while i < n {
        let c = if end { 0 } else { ld(s + i) };
        if c == 0 {
            end = true;
        }
        st(d + i, c);
        i += 1;
    }
    d
}

pub unsafe extern "C" fn strlen(s: u32, _: u32, _: u32, _: u32) -> u32 {
    if s == 0 { 0 } else { len(s) }
}

pub unsafe extern "C" fn index(s: u32, c: u32, _: u32, _: u32) -> u32 {
    if s == 0 {
        return 0;
    }
    let c = c as u8;
    let mut p = s;
    loop {
        let x = ld(p);
        if x == c {
            return p;
        }
        if x == 0 {
            return 0;
        }
        p += 1;
    }
}

pub unsafe extern "C" fn rindex(s: u32, c: u32, _: u32, _: u32) -> u32 {
    if s == 0 {
        return 0;
    }
    let c = c as u8;
    let mut p = s;
    let mut found = 0;
    loop {
        let x = ld(p);
        if x == c {
            found = p;
        }
        if x == 0 {
            return found;
        }
        p += 1;
    }
}

pub unsafe extern "C" fn strpbrk(s: u32, list: u32, _: u32, _: u32) -> u32 {
    if s == 0 || list == 0 {
        return 0;
    }
    let mut p = s;
    while ld(p) != 0 {
        if has(list, ld(p)) {
            return p;
        }
        p += 1;
    }
    0
}

pub unsafe extern "C" fn strspn(s: u32, list: u32, _: u32, _: u32) -> u32 {
    if s == 0 || list == 0 {
        return 0;
    }
    let mut n = 0;
    while ld(s + n) != 0 && has(list, ld(s + n)) {
        n += 1;
    }
    n
}

pub unsafe extern "C" fn strcspn(s: u32, list: u32, _: u32, _: u32) -> u32 {
    if s == 0 {
        return 0;
    }
    let mut n = 0;
    while ld(s + n) != 0 && (list == 0 || !has(list, ld(s + n))) {
        n += 1;
    }
    n
}

static mut STRTOK_NEXT: u32 = 0;

pub unsafe extern "C" fn strtok(s: u32, list: u32, _: u32, _: u32) -> u32 {
    let mut p = if s != 0 { s } else { unsafe { STRTOK_NEXT } };
    if p == 0 || list == 0 {
        return 0;
    }
    while ld(p) != 0 && has(list, ld(p)) {
        p += 1;
    }
    if ld(p) == 0 {
        unsafe { STRTOK_NEXT = 0 };
        return 0;
    }
    let tok = p;
    while ld(p) != 0 && !has(list, ld(p)) {
        p += 1;
    }
    unsafe {
        if ld(p) != 0 {
            st(p, 0);
            STRTOK_NEXT = p + 1;
        } else {
            STRTOK_NEXT = 0;
        }
    }
    tok
}

pub unsafe extern "C" fn strstr(s: u32, sub: u32, _: u32, _: u32) -> u32 {
    if s == 0 || sub == 0 {
        return 0;
    }
    let n = len(sub);
    let mut p = s;
    loop {
        if cmp(p, sub, n) == 0 {
            return p;
        }
        if ld(p) == 0 {
            return 0;
        }
        p += 1;
    }
}

pub unsafe extern "C" fn toupper(c: u32, _: u32, _: u32, _: u32) -> u32 {
    let c = c as u8;
    (if c.is_ascii_lowercase() { c - 32 } else { c }) as u32
}

pub unsafe extern "C" fn tolower(c: u32, _: u32, _: u32, _: u32) -> u32 {
    let c = c as u8;
    (if c.is_ascii_uppercase() { c + 32 } else { c }) as u32
}

fn copy(d: u32, s: u32, n: u32) {
    if d == 0 || s == 0 || n == 0 {
        return;
    }
    unsafe { core::ptr::copy(s as *const u8, d as *mut u8, n as usize) };
}

pub unsafe extern "C" fn bcopy(s: u32, d: u32, n: u32, _: u32) -> u32 {
    copy(d, s, n);
    d
}

pub unsafe extern "C" fn bzero(d: u32, n: u32, _: u32, _: u32) -> u32 {
    if d != 0 && n as i32 > 0 {
        unsafe { core::ptr::write_bytes(d as *mut u8, 0, n as usize) };
    }
    d
}

fn mcmp(a: u32, b: u32, n: u32) -> u32 {
    if a == 0 || b == 0 {
        return 0;
    }
    for i in 0..n {
        let (x, y) = (ld(a + i), ld(b + i));
        if x != y {
            return (x as i32 - y as i32) as u32;
        }
    }
    0
}

pub unsafe extern "C" fn bcmp(a: u32, b: u32, n: u32, _: u32) -> u32 {
    mcmp(a, b, n)
}

pub unsafe extern "C" fn memcpy(d: u32, s: u32, n: u32, _: u32) -> u32 {
    if d == 0 || s == 0 || n as i32 <= 0 {
        return d;
    }
    unsafe { core::ptr::copy(s as *const u8, d as *mut u8, n as usize) };
    d
}

pub unsafe extern "C" fn memset(d: u32, c: u32, n: u32, _: u32) -> u32 {
    if d != 0 && n as i32 > 0 {
        unsafe { core::ptr::write_bytes(d as *mut u8, c as u8, n as usize) };
    }
    d
}

pub unsafe extern "C" fn memmove(d: u32, s: u32, n: u32, _: u32) -> u32 {
    if n as i32 > 0 {
        copy(d, s, n);
    }
    d
}

pub unsafe extern "C" fn memcmp(a: u32, b: u32, n: u32, _: u32) -> u32 {
    mcmp(a, b, n)
}

pub unsafe extern "C" fn memchr(s: u32, c: u32, n: u32, _: u32) -> u32 {
    if s == 0 {
        return 0;
    }
    for i in 0..n {
        if ld(s + i) == c as u8 {
            return s + i;
        }
    }
    0
}

static mut SEED: u32 = 0;

/// Boot value of the rand() seed.
pub fn reset_seed() {
    unsafe { SEED = 0x2404_0001 };
}

pub unsafe extern "C" fn rand(_: u32, _: u32, _: u32, _: u32) -> u32 {
    unsafe {
        SEED = SEED.wrapping_mul(0x41C6_4E6D).wrapping_add(0x3039);
        (SEED >> 16) & 0x7FFF
    }
}

pub unsafe extern "C" fn srand(seed: u32, _: u32, _: u32, _: u32) -> u32 {
    unsafe { SEED = seed };
    0
}

/// Game comparator (called with the game's $gp).
fn f(cmp: u32, a: u32, b: u32) -> i32 {
    super::asm::call_user(cmp, a, b) as i32
}

fn swap(a: u32, b: u32, w: u32) {
    for i in 0..w {
        let t = ld(a + i);
        st(a + i, ld(b + i));
        st(b + i, t);
    }
}

/// qsort(base, nel, width, cmp): Shell sort (no recursion, in place).
pub unsafe extern "C" fn qsort(base: u32, nel: u32, width: u32, cmp: u32) -> u32 {
    if base == 0 || cmp == 0 || width == 0 || nel < 2 {
        return 0;
    }
    let mut gap = 1;
    while gap < nel / 3 {
        gap = gap * 3 + 1;
    }
    while gap > 0 {
        for i in gap..nel {
            let mut j = i;
            while j >= gap {
                let a = base + (j - gap) * width;
                let b = base + j * width;
                if f(cmp, a, b) <= 0 {
                    break;
                }
                swap(a, b, width);
                j -= gap;
            }
        }
        gap /= 3;
    }
    0
}

/// lsearch(key, base, nel, width, cmp): linear search, element or 0.
pub unsafe extern "C" fn lsearch(key: u32, base: u32, nel: u32, width: u32, cmp: u32) -> u32 {
    if cmp == 0 {
        return 0;
    }
    for i in 0..nel {
        let e = base + i * width;
        if f(cmp, key, e) == 0 {
            return e;
        }
    }
    0
}

/// bsearch(key, base, nel, width, cmp) over a sorted array.
pub unsafe extern "C" fn bsearch(key: u32, base: u32, nel: u32, width: u32, cmp: u32) -> u32 {
    if cmp == 0 {
        return 0;
    }
    let (mut lo, mut hi) = (0u32, nel);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let e = base + mid * width;
        let c = f(cmp, key, e);
        if c == 0 {
            return e;
        }
        if c < 0 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    0
}

// ---- conversions ----

/// todigit: '0'-'9' → 0-9, letters → 10-35, otherwise 9999999.
pub unsafe extern "C" fn todigit(c: u32, _: u32, _: u32, _: u32) -> u32 {
    digit(c as u8)
}

fn digit(c: u8) -> u32 {
    match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'a'..=b'z' => (c - b'a') as u32 + 10,
        b'A'..=b'Z' => (c - b'A') as u32 + 10,
        _ => 9_999_999,
    }
}

fn conv(s: u32, end: u32, base: u32) -> u32 {
    if s == 0 {
        if end != 0 {
            unsafe { *(end as *mut u32) = 0 };
        }
        return 0;
    }
    let mut p = s;
    while matches!(ld(p), b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        p += 1;
    }
    let mut neg = false;
    match ld(p) {
        b'-' => {
            neg = true;
            p += 1;
        }
        b'+' => p += 1,
        _ => {}
    }
    let mut base = base;
    let hex_prefix = ld(p) == b'0' && (ld(p + 1) | 0x20) == b'x';
    if (base == 0 || base == 16) && hex_prefix && digit(ld(p + 2)) < 16 {
        base = 16;
        p += 2;
    } else if base == 0 {
        base = if ld(p) == b'0' { 8 } else { 10 };
    }
    let start = p;
    let mut v = 0u32;
    if (2..=36).contains(&base) {
        loop {
            let d = digit(ld(p));
            if d >= base {
                break;
            }
            v = v.wrapping_mul(base).wrapping_add(d);
            p += 1;
        }
    }
    if end != 0 {
        unsafe { *(end as *mut u32) = if p == start { s } else { p } };
    }
    if neg { v.wrapping_neg() } else { v }
}

pub unsafe extern "C" fn strtoul(s: u32, end: u32, base: u32, _: u32) -> u32 {
    conv(s, end, base)
}

pub unsafe extern "C" fn strtol(s: u32, end: u32, base: u32, _: u32) -> u32 {
    conv(s, end, base)
}

pub unsafe extern "C" fn abs(v: u32, _: u32, _: u32, _: u32) -> u32 {
    (v as i32).wrapping_abs() as u32
}

pub unsafe extern "C" fn atoi(s: u32, _: u32, _: u32, _: u32) -> u32 {
    conv(s, 0, 10)
}

/// atob(src, dst): parse a decimal number into *dst, return the end.
pub unsafe extern "C" fn atob(s: u32, dst: u32, _: u32, _: u32) -> u32 {
    let mut end = 0u32;
    let v = conv(s, (&raw mut end) as u32, 10);
    if dst != 0 {
        unsafe { *(dst as *mut u32) = v };
    }
    end
}
