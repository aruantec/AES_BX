ENTRY(_start)
PHDRS { boot PT_LOAD FLAGS(5); }
SECTIONS {
  .reset 0xbfc00000 : { KEEP(*(.reset)) } :boot
  .directory 0xbfc01000 : { KEEP(*(.directory)) } :boot
  .program 0xbfc01070 : {
    *(.text .text.* .rodata .rodata.* .srodata* .data* .sdata* .got*)
    . = ALIGN(16);
  } :boot
  _size = SIZEOF(.program);
  .bss (NOLOAD) : { *(.bss* .sbss* COMMON) } :boot
  ASSERT(SIZEOF(.bss) == 0, "PS2 startup has no global RAM")
  ASSERT(_size <= 0x3fef90, "PS2 ROM is full")
  /DISCARD/ : { *(.MIPS.abiflags .reginfo .comment .pdr .gnu.attributes .eh_frame*) }
}
