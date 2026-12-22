# AES GCX startup firmware

Run `cargo xtask build gcx` from the AruanBX root with nightly Rust and
rust-src installed. The target supplies a 32-bit big-endian PowerPC ABI.
The firmware runs without Linux, a C library, or a dynamic loader.
`cargo test --release` checks the packaged image and both ELF byte orders.

## Firmware layout

The reset stub at offset 0x100 copies the program from offset 0x400 into
emulated RAM via the uncached alias 0xC1600000. Only the first MiB is visible at reset. The
linker rejects a payload larger than this window. The first eight bytes
contain the name and a zero terminator. Six big-endian words follow,
giving the format version, reset address, copy source, word count, audio
address and audio byte count.

The build script projects each cube face, generates the light ramps,
outlines and particle paths, and synthesizes a 48 kHz stereo score.
The guest rasterizes the faces into alternating YUYV buffers at 0x00100000
and 0x00200000, drives audio DMA, and polls the first controller. The
time base keeps the score and motion synchronized at both field rates.

Pass a copy of `aruanbx::gcx::IMAGE` to the prepared disc machine's
`ipl_startup`. Step the returned machine and present its video and audio.
When `ipl_handoff()` becomes true, call `finish_ipl` with the prepared
disc machine. AruanBX does not change host preferences.

## Optional end-to-end checks

The standalone test runner uses an existing release library and its sibling
dependencies. It creates temporary synthetic discs and needs no vendor files.
Set `GCX_RLIB` to the path of a compatible `libaruangcx-*.rlib` and run
the following PowerShell commands from the AruanBX root.

```powershell
$deps = Split-Path -Parent $env:GCX_RLIB
rustc --edition 2024 --test -O firmware/gcx/check/boot.rs -L "dependency=$deps" --extern "aruangcx=$env:GCX_RLIB" -o target/gcx-check.exe
./target/gcx-check.exe --test-threads=1
```

Tests cover NTSC and PAL timing, visible frames, audio peaks, skip buttons,
rejected loads and execution of a disc marker after handoff.

## Public hardware references

- [Memory map and boot information](https://hitmen.c02.at/files/yagcd/yagcd/chap4.html)
- [VI, DSP audio DMA, DI, SI and AI registers](https://hitmen.c02.at/files/yagcd/yagcd/chap5.html)
- [Disc header and filesystem offsets](https://hitmen.c02.at/files/yagcd/yagcd/chap13.html)
- [DOL program layout](https://hitmen.c02.at/files/yagcd/yagcd/chap14.html)
