/* SPDX-License-Identifier: GPL-3.0-or-later */
ENTRY(menu_main)
SECTIONS {
    /* The legacy image starts at a page boundary, followed by its 64-byte header. */
    . = 0x40;
    .text : { *(.text.entry) *(.text*) }
    .rodata : { *(.rodata*) }
    /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) }
}
ASSERT(menu_main == 0x40, "menu entry must be the first instruction")
