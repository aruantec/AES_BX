use super::{read, write};
const WIDTH: u32 = 640;
const HEIGHT: u32 = 448;
const GIF: u32 = 0xb000a000;
const IO: u32 = 0xb2000000;
const PACKET: u32 = 0xa0100000;
fn priv_reg(index: u32, lo: u32, hi: u32) {
    write(IO + index, lo);
    write(IO + index + 4, hi);
}
pub fn init() {
    priv_reg(0x20, 0, 0);
    priv_reg(0x70, (WIDTH / 64) << 9, 0);
    priv_reg(
        0x80,
        632 | (50 << 12) | (3 << 23),
        (WIDTH * 4 - 1) | ((HEIGHT - 1) << 12),
    );
    priv_reg(0, 0x8001, 0);
    write(0xb000e000, 1);
}
pub fn vsync() {
    write(0xb000f000, 4);
    while read(0xb000f000) & 4 == 0 {}
}
struct Packet(u32);
impl Packet {
    fn q(&mut self, a: u32, b: u32, c: u32, d: u32) {
        write(self.0, a);
        write(self.0 + 4, b);
        write(self.0 + 8, c);
        write(self.0 + 12, d);
        self.0 += 16;
    }
    fn ad(&mut self, r: u32, lo: u32, hi: u32) {
        self.q(lo, hi, r, 0);
    }
    fn send(self) {
        write(GIF + 16, PACKET & 0x1fffffff);
        write(GIF + 32, (self.0 - PACKET) / 16);
        write(GIF, 0x101);
        while read(GIF) & 0x100 != 0 {}
    }
}
// Each movie field is a dictionary of shared XYZ/RGBA points followed
// by indices for opaque and additive triangles. No image frames are stored.
#[repr(align(16))]
struct Aligned<const N: usize>([u8; N]);
const DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/scene.bin"));
static MOVIE: Aligned<{ DATA.len() }> =
    Aligned(*include_bytes!(concat!(env!("OUT_DIR"), "/scene.bin")));

pub fn draw(tick: u32) {
    let scene = MOVIE.0.as_ptr();
    // The encoder writes little-endian, word-aligned records and checks
    // vertex/index counts. All offsets are generated at build time.
    let off = unsafe { *(scene.cast::<u32>().add(tick as usize)) };
    let frame = unsafe { scene.add(off as usize).cast::<u32>() };
    let points = unsafe { frame.add(3) };
    let mut ids = unsafe { points.add(*frame as usize * 2).cast::<u16>() };
    let mut b = Packet(PACKET);
    b.q(11, 0x10000000, 14, 0);
    b.ad(0x4c, (WIDTH / 64) << 16, 0);
    b.ad(0x4e, 192, 1);
    b.ad(0x18, 16384, 16384);
    b.ad(0x40, (WIDTH - 1) << 16, (HEIGHT - 1) << 16);
    b.ad(0x47, 0x30000, 0);
    b.ad(0x1a, 1, 0);
    b.ad(0x46, 1, 0);
    b.ad(0, 6, 0);
    b.ad(1, 0x80000000, 0x3f800000);
    b.ad(5, 0x40004000, 0);
    b.ad(5, 0x40004000 | (WIDTH << 4) | (HEIGHT << 20), 0);
    for pass in 0..2 {
        let n = unsafe { *frame.add(pass + 1) };
        b.q(3, 0x10000000, 14, 0);
        b.ad(0x40, (WIDTH - 1) << 16, 64 | (383 << 16));
        b.ad(0x42, 0x48, 0);
        b.ad(0, if pass == 0 { 11 } else { 75 }, 0);
        // REGLIST with two registers per vertex (RGBAQ then XYZ2).
        b.q(n | if pass == 1 { 0x8000 } else { 0 }, 0x24000000, 0x51, 0);
        for _ in 0..n {
            unsafe {
                let v = points.add(*ids as usize * 2);
                b.q(*v.add(1), 0x3f800000, *v, 1);
                ids = ids.add(1);
            }
        }
    }
    b.send();
}
