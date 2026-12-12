/* Flat physical addresses, with no relocation or startup runtime. */
OUTPUT_ARCH(riscv)
ENTRY(_start)
SECTIONS
{
  . = 0x1000;
  .text : { KEEP(*(.text.start)) *(.text .text.*) }
  . = 0x20000;
  .rodata : { *(.rodata .rodata.* .srodata .srodata.*) }
  .data : { *(.data .data.* .sdata .sdata.*) }
  .bss (NOLOAD) : { *(.bss .bss.* .sbss .sbss.*) }
  ASSERT(. < 0x70000, "program would collide with guest stack")
  /DISCARD/ : { *(.eh_frame .eh_frame.* .comment) }
}
