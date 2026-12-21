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

Copyright (c) 2026 aruantec

The original code in this revision is available under the
[PolyForm Noncommercial License 1.0.0](LICENSE). You can use, modify
and share it for noncommercial purposes under those terms. Include the
[license text or its URL](https://polyformproject.org/licenses/noncommercial/1.0.0)
and any required notices when sharing copies.

For commercial use outside the license, contact [aruantec](https://www.aruantec.com/).
Earlier releases retain their original terms. Third-party material remains
under its own licenses.

No console firmware is included or used.
