//! First-fit heap for malloc / free (InitHeap) and the kernel's own
//! alloc_kernel_memory (SysInitMemory). Blocks are laid out back to back,
//! each with an 8-byte header (size including the header, in-use tag);
//! free neighbours are merged while malloc walks the heap.

const USED: u32 = 0x5553_4544;
const FREE: u32 = 0x4652_4545;
const HDR: u32 = 8;

#[derive(Clone, Copy)]
struct Heap {
    start: u32,
    end: u32,
}

static mut USER: Heap = Heap { start: 0, end: 0 };
static mut KERNEL: Heap = Heap { start: 0, end: 0 };

unsafe extern "C" {
    static __bss_end: u8;
}

#[inline(always)]
fn rd(a: u32) -> u32 {
    unsafe { core::ptr::read_volatile(a as *const u32) }
}

#[inline(always)]
fn wr(a: u32, v: u32) {
    unsafe { core::ptr::write_volatile(a as *mut u32, v) }
}

fn init(h: &mut Heap, addr: u32, size: u32) {
    let start = (addr + 7) & !7;
    let end = addr.wrapping_add(size) & !7;
    if end <= start || end - start < 2 * HDR {
        *h = Heap { start: 0, end: 0 };
        return;
    }
    *h = Heap { start, end };
    wr(start, end - start);
    wr(start + 4, FREE);
}

fn alloc(h: &Heap, n: u32) -> u32 {
    if h.start == 0 || n > h.end - h.start {
        return 0;
    }
    let need = ((n + 7) & !7).max(8) + HDR;
    let mut p = h.start;
    while p < h.end {
        let mut size = rd(p);
        if size < HDR || size & 7 != 0 || p + size > h.end {
            return 0; // corrupted
        }
        if rd(p + 4) == FREE {
            // merge the free blocks that follow
            loop {
                let q = p + size;
                if q >= h.end || rd(q + 4) != FREE {
                    break;
                }
                let qs = rd(q);
                if qs < HDR || q + qs > h.end {
                    break;
                }
                size += qs;
            }
            wr(p, size);
            if size >= need {
                if size - need >= 2 * HDR {
                    wr(p + need, size - need);
                    wr(p + need + 4, FREE);
                    size = need;
                    wr(p, size);
                }
                wr(p + 4, USED);
                return p + HDR;
            }
        }
        p += size;
    }
    0
}

fn release(h: &Heap, ptr: u32) {
    if ptr < h.start + HDR || ptr >= h.end || ptr & 7 != 0 {
        return;
    }
    if rd(ptr - 4) == USED {
        wr(ptr - 4, FREE);
    }
}

fn block_size(h: &Heap, ptr: u32) -> u32 {
    if ptr < h.start + HDR || ptr >= h.end || rd(ptr - 4) != USED {
        return 0;
    }
    rd(ptr - HDR) - HDR
}

fn user() -> &'static mut Heap {
    unsafe { &mut *(&raw mut USER) }
}

fn kernel() -> &'static mut Heap {
    unsafe { &mut *(&raw mut KERNEL) }
}

/// Kernel heap at its documented place (SysInitMemory default).
pub fn init_kernel_heap() {
    init(kernel(), super::KERNEL_HEAP, super::KERNEL_HEAP_SIZE);
}

/// The first address past the kernel's own data (must stay below the
/// kernel heap).
pub fn kernel_data_end() -> u32 {
    unsafe { &__bss_end as *const u8 as u32 }
}

pub fn kalloc(n: u32) -> u32 {
    alloc(kernel(), n)
}

pub unsafe extern "C" fn a_init_heap(addr: u32, size: u32, _: u32, _: u32) -> u32 {
    init(user(), addr, size);
    0
}

pub unsafe extern "C" fn a_malloc(n: u32, _: u32, _: u32, _: u32) -> u32 {
    alloc(user(), n)
}

pub unsafe extern "C" fn a_free(p: u32, _: u32, _: u32, _: u32) -> u32 {
    release(user(), p);
    0
}

pub unsafe extern "C" fn a_calloc(a: u32, b: u32, _: u32, _: u32) -> u32 {
    let n = a.wrapping_mul(b);
    if b != 0 && n / b != a {
        return 0;
    }
    let p = alloc(user(), n);
    if p != 0 {
        unsafe { core::ptr::write_bytes(p as *mut u8, 0, n as usize) };
    }
    p
}

pub unsafe extern "C" fn a_realloc(old: u32, n: u32, _: u32, _: u32) -> u32 {
    let h = user();
    if old == 0 {
        return alloc(h, n);
    }
    if n == 0 {
        release(h, old);
        return 0;
    }
    let cur = block_size(h, old);
    if cur >= n {
        return old;
    }
    let p = alloc(h, n);
    if p != 0 {
        unsafe { core::ptr::copy_nonoverlapping(old as *const u8, p as *mut u8, cur as usize) };
        release(h, old);
    }
    p
}

pub unsafe extern "C" fn c_sys_init_memory(addr: u32, size: u32, _: u32, _: u32) -> u32 {
    init(kernel(), addr, size);
    0
}

pub unsafe extern "C" fn b_alloc_kernel_memory(n: u32, _: u32, _: u32, _: u32) -> u32 {
    alloc(kernel(), n)
}

pub unsafe extern "C" fn b_free_kernel_memory(p: u32, _: u32, _: u32, _: u32) -> u32 {
    release(kernel(), p);
    0
}
