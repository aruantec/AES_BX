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
- A crystal flythrough, reflected 3D AES-PSX lettering and a stereo jingle.
- The previous image is retained as aes-psx-classic.bin for older save states.
- AES-PSX starts the game directly after its own intro and jingle.
  Selecting a separate PS1 BIOS in AES uses that firmware's startup instead.
- A standard 512 KiB image (`images/aes-psx.bin`), usable in emulators and
  on hardware that boots a replacement BIOS.

## AES GCX (GameCube)

The [2 MiB IPL](images/aes-gcx.bin) starts at the PowerPC reset vector.
Eight rotating pieces assemble above the AES GCX wordmark during an
original four-second stereo chime. Press A or Start on port 1 to skip.
The firmware reads the disc header, sets up the filesystem table and boot
information, loads the DOL and jumps to its entry point. A rejected disc
shows a retry prompt.

This image targets the AruanGCX emulator. Direct DOL boot reserves memory
from 0x81600000 upward. Games that overlap that area or require custom
apploader behavior may fail. The emulator supplies the disc and memory
cards. There is no system settings or card management menu. Physical
console startup is untested.

See the [firmware notes](firmware/gcx/README.md) for testing and hardware references.

## AES PS2 (PlayStation 2)

The [4 MiB startup ROM](images/aes-ps2.bin) targets AES and AruanPS2.
At reset the EE presents 300 fields of animated 3D geometry through the GS.
The IOP plays an original stereo score through SPU2. The image contains
indexed triangles and ADPCM sound. The host renders them using its PS2 GPU
backend. No video player or external sound file is required.

After the final vertical blank the EE writes 0x41455332 to physical RAM
at 0x7000 and waits. AES can show the disc startup from a locally
installed BIOS before passing the game to the AruanPS2 disc loader.
The ROM contains no disc logo or vendor audio. It relies on that host
support and provides
no OSDSYS, game kernel, or standalone physical console boot.

Hardware references include [PS2tek](https://psi-rockin.github.io/ps2tek/)
for reset, DMA and GIF, the [GS register definitions](https://ps2dev.github.io/ps2sdk/gs__privileged_8h.html)
and the [SPU2 register definitions](https://israpps.github.io/ps2sdk/spu2regs_8h_source.html).

## Usage

```rust
let bios: &[u8] = aruanbx::psx::IMAGE; // 512 KiB, mapped at 0xBFC00000
let ps2: &[u8] = aruanbx::ps2::IMAGE; // 4 MiB, reset at 0xBFC00000
let ipl: &[u8] = aruanbx::gcx::IMAGE;  // 2 MiB, reset at 0xFFF00100
```

## Building

The host crate builds on stable Rust. Rebuilding a BIOS image needs the
nightly toolchain with `rust-src` (the firmware targets the console's CPU):

```sh
rustup toolchain install nightly --component rust-src
cargo xtask build psx
cargo xtask build ps2
cargo xtask build gcx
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

No vendor firmware is included or used.
