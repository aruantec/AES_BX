const REG: u32 = 0xbf900400;
static DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/score.bin"));
fn reg(off: u32, v: u16) {
    unsafe { core::ptr::write_volatile((REG + off) as *mut u16, v) }
}
pub fn play() {
    reg(0x19a, 0xc000);
    reg(0x388, 0x3fff);
    reg(0x38a, 0x3fff);
    reg(0x198, 0xff0);
    reg(0x188, 3);
    reg(0x190, 3);
    reg(0x1a8, 1);
    reg(0x1aa, 0);
    for p in DATA.chunks_exact(2) {
        reg(0x1ac, u16::from_le_bytes([p[0], p[1]]));
    }
    // Two hard-panned voices, word offsets into contiguous SPU2 RAM.
    for v in 0..2 {
        let start = 0x10000 + v * (DATA.len() as u32 / 4);
        reg(v * 16, if v == 0 { 0x3fff } else { 0 });
        reg(v * 16 + 2, if v == 1 { 0x3fff } else { 0 });
        reg(v * 16 + 4, 0x1000);
        reg(v * 16 + 6, 0xf);
        reg(v * 16 + 8, 0);
        reg(0x1c0 + 12 * v, (start >> 16) as u16);
        reg(0x1c2 + 12 * v, start as u16);
    }
    reg(0x1a0, 3);
}
