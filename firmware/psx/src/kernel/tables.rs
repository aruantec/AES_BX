//! Default contents of the A0h / B0h / C0h tables and the low-RAM
//! vectors. Device slots (CD-ROM, memory card, pads, file I/O) get
//! "error" / "nothing" defaults that `devices::init` replaces.

use super::asm::{self, k_longjmp, k_ret_zero, k_setjmp};
use super::{
    A_LEN, A_TABLE, B_LEN, C_LEN, KFn, b_table, c_table, event, exc, gpu, heap, libc, loader,
    set_a, set_b, set_c, stdio, w,
};

unsafe extern "C" fn ret_m1(_: u32, _: u32, _: u32, _: u32) -> u32 {
    0xFFFF_FFFF
}

unsafe extern "C" fn get_b0_table(_: u32, _: u32, _: u32, _: u32) -> u32 {
    b_table() as u32
}

unsafe extern "C" fn get_c0_table(_: u32, _: u32, _: u32, _: u32) -> u32 {
    c_table() as u32
}

unsafe extern "C" fn init_vectors(_: u32, _: u32, _: u32, _: u32) -> u32 {
    write_call_vectors();
    loader::flush_cache();
    0
}

unsafe extern "C" fn install_exception_handlers(_: u32, _: u32, _: u32, _: u32) -> u32 {
    write_vectors();
    0
}

unsafe extern "C" fn sys_init_kernel_variables(_: u32, _: u32, _: u32, _: u32) -> u32 {
    super::init_kernel_variables(false);
    0
}

/// AdjustA0Table: copy the B0h file / console functions into A(00h..09h)
/// and A(3Bh..3Eh).
unsafe extern "C" fn adjust_a0_table(_: u32, _: u32, _: u32, _: u32) -> u32 {
    for i in 0..10 {
        w(A_TABLE + i * 4, super::get_b(0x32 + i as usize));
    }
    for i in 0..4 {
        w(A_TABLE + (0x3B + i) * 4, super::get_b(0x3C + i as usize));
    }
    0
}

static mut CARD_FIND_MODE: u32 = 0;

unsafe extern "C" fn set_card_find_mode(m: u32, _: u32, _: u32, _: u32) -> u32 {
    unsafe { CARD_FIND_MODE = m };
    0
}

unsafe extern "C" fn get_card_find_mode(_: u32, _: u32, _: u32, _: u32) -> u32 {
    unsafe { CARD_FIND_MODE }
}

/// Cast any kernel-callable function (other arities included) to a slot.
macro_rules! k {
    ($f:expr) => {
        unsafe { core::mem::transmute::<usize, KFn>($f as *const () as usize) }
    };
}

use libc as l;

const A_COUNT: usize = 77;
const B_COUNT: usize = 39;
const C_COUNT: usize = 16;

#[unsafe(link_section = ".rom_rodata.kernel_tables")]
static A_DEFAULTS: [(u8, KFn); A_COUNT] = [
    (0x00, loader::a_file_open),
    (0x01, loader::a_file_seek),
    (0x02, loader::a_file_read),
    (0x03, loader::a_file_write),
    (0x04, loader::a_file_close),
    (0x05, loader::a_file_ioctl),
    (0x06, loader::a_exit),
    (0x07, loader::a_file_get_device_flag),
    (0x08, loader::a_file_getc),
    (0x09, loader::a_file_putc),
    (0x0A, l::todigit),
    (0x0C, l::strtoul),
    (0x0D, l::strtol),
    (0x0E, l::abs),
    (0x0F, l::abs),
    (0x10, l::atoi),
    (0x11, l::atoi),
    (0x12, l::atob),
    (0x15, l::strcat),
    (0x16, l::strncat),
    (0x17, l::strcmp),
    (0x18, l::strncmp),
    (0x19, l::strcpy),
    (0x1A, l::strncpy),
    (0x1B, l::strlen),
    (0x1C, l::index),
    (0x1D, l::rindex),
    (0x1E, l::index),
    (0x1F, l::rindex),
    (0x20, l::strpbrk),
    (0x21, l::strspn),
    (0x22, l::strcspn),
    (0x23, l::strtok),
    (0x24, l::strstr),
    (0x25, l::toupper),
    (0x26, l::tolower),
    (0x27, l::bcopy),
    (0x28, l::bzero),
    (0x29, l::bcmp),
    (0x2A, l::memcpy),
    (0x2B, l::memset),
    (0x2C, l::memmove),
    (0x2D, l::memcmp),
    (0x2E, l::memchr),
    (0x2F, l::rand),
    (0x30, l::srand),
    (0x31, l::qsort),
    (0x33, heap::a_malloc),
    (0x34, heap::a_free),
    (0x37, heap::a_calloc),
    (0x38, heap::a_realloc),
    (0x39, heap::a_init_heap),
    (0x3A, loader::a_exit),
    (0x3B, stdio::getchar),
    (0x3C, stdio::putchar),
    (0x3D, stdio::gets),
    (0x3E, stdio::puts),
    (0x40, exc::a_unresolved),
    (0x41, loader::a_load_test),
    (0x42, loader::a_load),
    (0x43, loader::a_exec),
    (0x44, loader::a_flush_cache),
    (0x45, init_vectors),
    (0x48, gpu::send_gp1),
    (0x49, gpu::gpu_cw),
    (0x4A, gpu::gpu_cwp),
    (0x4B, gpu::send_linked_list),
    (0x4C, gpu::gpu_abort_dma),
    (0x4D, gpu::get_gpu_status),
    (0x4E, gpu::gpu_sync),
    (0x51, loader::a_load_exec),
    (0x52, loader::a_get_sys_sp),
    (0x9C, loader::a_set_conf),
    (0x9F, loader::a_set_mem),
    (0xA0, loader::a_boot),
    (0xA1, loader::a_system_error),
    (0xB4, loader::a_get_system_info),
];

#[unsafe(link_section = ".rom_rodata.kernel_tables")]
static B_DEFAULTS: [(u8, KFn); B_COUNT] = [
    (0x00, heap::b_alloc_kernel_memory),
    (0x01, heap::b_free_kernel_memory),
    (0x02, event::b_set_rcnt),
    (0x03, event::b_get_rcnt),
    (0x04, event::b_start_rcnt),
    (0x05, event::b_stop_rcnt),
    (0x06, event::b_reset_rcnt),
    (0x07, event::b_deliver_event),
    (0x08, event::b_open_event),
    (0x09, event::b_close_event),
    (0x0A, event::b_wait_event),
    (0x0B, event::b_test_event),
    (0x0C, event::b_enable_event),
    (0x0D, event::b_disable_event),
    (0x0E, event::b_open_th),
    (0x0F, event::b_close_th),
    (0x10, event::b_change_th),
    (0x16, ret_m1),
    (0x18, exc::b_set_default_exit),
    (0x19, exc::b_set_custom_exit),
    (0x20, event::b_undeliver_event),
    // File I/O defaults: every call fails until devices install.
    (0x32, ret_m1),
    (0x33, ret_m1),
    (0x34, ret_m1),
    (0x35, ret_m1),
    (0x36, ret_m1),
    (0x37, ret_m1),
    (0x38, loader::a_exit),
    (0x39, ret_m1),
    (0x3A, ret_m1),
    (0x3B, ret_m1),
    (0x3C, stdio::getchar),
    (0x3D, stdio::putchar),
    (0x3E, stdio::gets),
    (0x3F, stdio::puts),
    (0x51, ret_m1),
    (0x53, ret_m1),
    (0x56, get_c0_table),
    (0x57, get_b0_table),
];

#[unsafe(link_section = ".rom_rodata.kernel_tables")]
static C_DEFAULTS: [(u8, KFn); C_COUNT] = [
    (0x00, exc::c_enqueue_timer),
    (0x01, exc::c_enqueue_syscall),
    (0x02, exc::c_enq_int_rp),
    (0x03, exc::c_deq_int_rp),
    (0x04, event::c_free_evcb_slot),
    (0x05, event::c_free_tcb_slot),
    (0x07, install_exception_handlers),
    (0x08, heap::c_sys_init_memory),
    (0x09, sys_init_kernel_variables),
    (0x0A, exc::c_change_clear_rcnt),
    (0x0B, exc::a_unresolved),
    (0x0C, exc::c_init_def_int),
    (0x0D, exc::c_set_irq_auto_ack),
    (0x1A, set_card_find_mode),
    (0x1C, adjust_a0_table),
    (0x1D, get_card_find_mode),
];

/// Boot-only: lives in ROM with its tables (kernel RAM is tight). Calls
/// out only through the far shims (`set_a` ...).
#[unsafe(link_section = ".rom_text.kernel_fill")]
#[inline(never)]
pub fn fill_defaults() {
    let zero: KFn = k!(k_ret_zero);
    for i in 0..A_LEN {
        set_a(i, zero);
    }
    for i in 0..B_LEN {
        set_b(i, zero);
    }
    for i in 0..C_LEN {
        set_c(i, zero);
    }
    for &(n, f) in A_DEFAULTS.iter() {
        set_a(n as usize, f);
    }
    for &(n, f) in B_DEFAULTS.iter() {
        set_b(n as usize, f);
    }
    for &(n, f) in C_DEFAULTS.iter() {
        set_c(n as usize, f);
    }
    // Entries with other signatures (stack arguments, no return).
    set_a(0x13, k!(k_setjmp));
    set_a(0x14, k!(k_longjmp));
    set_a(0x35, k!(l::lsearch));
    set_a(0x36, k!(l::bsearch));
    set_a(0x3F, k!(asm::k_printf));
    set_a(0x46, k!(gpu::gpu_dw));
    set_a(0x47, k!(gpu::gpu_send_dma));
    set_b(0x17, k!(asm::k_return_from_exception));
    set_c(0x06, k!(asm::k_exception_entry));
    set_a(0x9D, k!(asm::k_get_conf));
    set_b(0x5B, unsafe {
        core::mem::transmute::<*mut u32, KFn>(asm::pad_block())
    });
}

fn write_call_vectors() {
    unsafe {
        let t = (&raw const asm::k_vec_templates) as *const u32;
        for i in 4..16 {
            w(0x8000_0080 + i * 4 + 0x10, *t.add(i as usize));
        }
    }
}

/// Exception vector (0x80) and the A0/B0/C0 call vectors.
pub fn write_vectors() {
    unsafe {
        let t = (&raw const asm::k_vec_templates) as *const u32;
        for i in 0..4 {
            w(0x8000_0080 + i * 4, *t.add(i as usize));
        }
    }
    write_call_vectors();
}
