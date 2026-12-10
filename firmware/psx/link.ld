/* AES-PSX memory layout.
 * ROM 0xBFC00000 (512 KiB): reset vector at +0, BEV exception vector at
 * +0x180, then boot / intro code that only runs from ROM.
 * RAM 0x80000000: 0x0000-0x04FF holds the exception and A0/B0/C0 call
 * vectors and the kernel's table of tables (written at runtime); the
 * kernel's code and data are copied to 0x500 onwards at boot (the ROM
 * bus is slow — the real kernel runs from RAM too). The kernel must end
 * below 0xE000: games treat 0xE000-0xFFFF as free kernel heap
 * (SysInitMemory) and build their own control blocks there. User
 * programs start at 0x10000. */
MEMORY {
    ROM (rx)  : ORIGIN = 0xBFC00000, LENGTH = 512K
    KRAM (rwx): ORIGIN = 0x80000500, LENGTH = 0xDB00
}
ENTRY(_start)
/* Explicit headers: without them the linker loads the ELF headers
 * themselves into a segment at the start of RAM. */
PHDRS {
    rom PT_LOAD;
    kernel PT_LOAD;
    kdata PT_LOAD;
    bss PT_LOAD;
}
SECTIONS {
    .reset : { KEEP(*(.reset)) } > ROM :rom
    .rom_text : { *(.rom_text*) *(.rom_rodata*) } > ROM :rom
    .text : {
        __kernel_vma = .;
        *(.text*)
        *(.rodata*)
    } > KRAM AT > ROM :kernel
    __kernel_lma = LOADADDR(.text);
    /* Same offset from .text in ROM as in RAM: boot_main copies the
     * kernel's code and data as one block. */
    .data : AT(LOADADDR(.text) + (ADDR(.data) - ADDR(.text))) {
        *(.data*)
        *(.sdata*)
        *(.got*)
        . = ALIGN(4);
        __kernel_end = .;
    } > KRAM :kdata
    .bss (NOLOAD) : {
        __bss_start = .;
        *(.bss*)
        *(.sbss*)
        *(COMMON)
        . = ALIGN(4);
        __bss_end = .;
    } > KRAM :bss
    /DISCARD/ : { *(.MIPS.abiflags) *(.reginfo) *(.comment) *(.pdr) *(.gnu.attributes) }
}
