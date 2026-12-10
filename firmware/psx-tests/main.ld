/* Test program layout: a PS-X EXE loaded at 0x80010000. */
MEMORY {
    RAM (rwx) : ORIGIN = 0x80010000, LENGTH = 0xE0000
}
ENTRY(_start)
PHDRS {
    text PT_LOAD;
    bss PT_LOAD;
}
SECTIONS {
    .text : {
        KEEP(*(.text.start))
        *(.text*)
        *(.rodata*)
        *(.data*)
        *(.sdata*)
        *(.got*)
        . = ALIGN(4);
    } > RAM :text
    .bss (NOLOAD) : {
        __bss_start = .;
        *(.bss*)
        *(.sbss*)
        *(COMMON)
        . = ALIGN(4);
        __bss_end = .;
    } > RAM :bss
    /DISCARD/ : { *(.MIPS.abiflags) *(.reginfo) *(.comment) *(.pdr) *(.gnu.attributes) }
}
