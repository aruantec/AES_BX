//! The A0h GPU helpers (GP0 / GP1 ports and DMA channel 2).

use super::{r, w};

const GP0: u32 = 0x1F80_1810;
const GP1: u32 = 0x1F80_1814;
const D2_MADR: u32 = 0x1F80_10A0;
const D2_BCR: u32 = 0x1F80_10A4;
const D2_CHCR: u32 = 0x1F80_10A8;
const DPCR: u32 = 0x1F80_10F0;

/// Spin limit for the waits (returns -1 when the GPU never gets ready).
const TIMEOUT: u32 = 0x10_0000;

fn wait_dma() -> bool {
    for _ in 0..TIMEOUT {
        if r(D2_CHCR) & 0x0100_0000 == 0 {
            return true;
        }
    }
    false
}

/// Wait until GP0 accepts a command word (GPUSTAT bit 26).
fn wait_cmd() -> bool {
    for _ in 0..TIMEOUT {
        if r(GP1) & (1 << 26) != 0 {
            return true;
        }
    }
    false
}

/// gpu_sync: wait for a running DMA and for the command FIFO.
pub unsafe extern "C" fn gpu_sync(_: u32, _: u32, _: u32, _: u32) -> u32 {
    if wait_dma() && wait_cmd() {
        0
    } else {
        0xFFFF_FFFF
    }
}

pub unsafe extern "C" fn send_gp1(cmd: u32, _: u32, _: u32, _: u32) -> u32 {
    w(GP1, cmd);
    0
}

pub unsafe extern "C" fn gpu_cw(cmd: u32, _: u32, _: u32, _: u32) -> u32 {
    let ok = unsafe { gpu_sync(0, 0, 0, 0) };
    w(GP0, cmd);
    ok
}

pub unsafe extern "C" fn gpu_cwp(src: u32, n: u32, _: u32, _: u32) -> u32 {
    let ok = unsafe { gpu_sync(0, 0, 0, 0) };
    for i in 0..n {
        w(GP0, r(src + i * 4));
    }
    ok
}

pub unsafe extern "C" fn get_gpu_status(_: u32, _: u32, _: u32, _: u32) -> u32 {
    r(GP1)
}

fn vram_write_header(x: u32, y: u32, xs: u32, ys: u32) {
    w(GP0, 0xA000_0000);
    w(GP0, (y << 16) | (x & 0xFFFF));
    w(GP0, (ys << 16) | (xs & 0xFFFF));
}

/// GPU_dw(x, y, w, h, src): CPU → VRAM by GP0 writes.
pub unsafe extern "C" fn gpu_dw(x: u32, y: u32, xs: u32, ys: u32, src: u32) -> u32 {
    unsafe { gpu_sync(0, 0, 0, 0) };
    w(GP1, 0x0400_0000);
    vram_write_header(x, y, xs, ys);
    let words = (xs * ys).div_ceil(2);
    for i in 0..words {
        w(GP0, r(src + i * 4));
    }
    0
}

fn enable_dma2() {
    w(DPCR, r(DPCR) | 0x800);
}

/// gpu_send_dma(x, y, w, h, src): CPU → VRAM by DMA2 (block mode).
pub unsafe extern "C" fn gpu_send_dma(x: u32, y: u32, xs: u32, ys: u32, src: u32) -> u32 {
    unsafe { gpu_sync(0, 0, 0, 0) };
    w(GP1, 0x0400_0000);
    vram_write_header(x, y, xs, ys);
    let words = (xs * ys).div_ceil(2);
    enable_dma2();
    w(GP1, 0x0400_0002);
    w(D2_MADR, src & 0x00FF_FFFF);
    if words % 16 == 0 {
        w(D2_BCR, ((words / 16) << 16) | 16);
    } else {
        w(D2_BCR, (words << 16) | 1);
    }
    w(D2_CHCR, 0x0100_0201);
    0
}

/// send_gpu_linked_list(src): DMA2 linked-list mode, waits for the end.
pub unsafe extern "C" fn send_linked_list(src: u32, _: u32, _: u32, _: u32) -> u32 {
    unsafe { gpu_sync(0, 0, 0, 0) };
    enable_dma2();
    w(GP1, 0x0400_0002);
    w(D2_MADR, src & 0x00FF_FFFF);
    w(D2_BCR, 0);
    w(D2_CHCR, 0x0100_0401);
    if wait_dma() { 0 } else { 0xFFFF_FFFF }
}

/// gpu_abort_dma: stop DMA2 and flush the GPU command buffer.
pub unsafe extern "C" fn gpu_abort_dma(_: u32, _: u32, _: u32, _: u32) -> u32 {
    w(D2_CHCR, 0x0000_0401);
    w(GP1, 0x0400_0000);
    w(GP1, 0x0200_0000);
    w(GP1, 0x0100_0000);
    0
}
