# AruanBX

AES Oxide - original replacement BIOS images for game consoles

AruanBX builds console BIOS images from scratch: no code from the
original firmware, written from public hardware documentation. Each
console has its own firmware crate; the `aruanbx` library hands the
finished images to emulators.

## AES-PSX (PlayStation)

- Boots the console and starts games from disc (SYSTEM.CNF and PS-X EXE).
- The kernel games call into: the A0h/B0h/C0h function tables, exception
  and interrupt handling, events, threads, root counters, the heap and the
  C library functions, CD-ROM, memory card and controller drivers.
- A start-up intro with a 3D "AES-PSX" logo and a short jingle.
- A standard 512 KiB image (`images/aes-psx.bin`), usable in emulators and
  on hardware that boots a replacement BIOS.

## Usage

```rust
let bios: &[u8] = aruanbx::psx::IMAGE; // 512 KiB, mapped at 0xBFC00000
```

## Building

The host crate builds on stable Rust. Rebuilding a BIOS image needs the
nightly toolchain with `rust-src` (the firmware targets the console's CPU):

```sh
rustup toolchain install nightly --component rust-src
cargo xtask build psx
cargo test --release
```

## License

MIT. No console firmware is included or used.
