OUTPUT_FORMAT(elf32-powerpc)
ENTRY(_reset)
PHDRS { boot PT_LOAD FLAGS(5); main PT_LOAD FLAGS(7); }
SECTIONS {
  .info 0xfff00000 : { KEEP(*(.info)) } :boot
  .reset 0xfff00100 : { KEEP(*(.reset)) } :boot
  /* Keep the running IPL PC distinct from a cached disc entry. The
     host detects handoff when the CPU reaches that entry address. */
  .program 0xc1600000 : AT(0xfff00400) {
    *(.text .text.*)
    *(.rodata .rodata.* .srodata*)
    *(.data .data.* .sdata* .got*)
    . = ALIGN(32);
  } :main
  _length = SIZEOF(.program) / 4;
  .bss (NOLOAD) : { *(.bss* .sbss* COMMON) } :main
  ASSERT(SIZEOF(.bss) == 0, "IPL requires zero-initialized memory")
  ASSERT(SIZEOF(.program) <= 0xffc00, "IPL exceeds the reset window")
  /DISCARD/ : { *(.eh_frame* .comment .note* .interp .gnu*) }
}
