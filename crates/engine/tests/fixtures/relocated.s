# Independent inspector fixture, assembled as custom source with no guided metadata.
# Fill every pixel. Then recolor a 28 × 8 rectangle starting at (18, 21).
# The extra palette bias routes that rectangle to a pair of lime entries.
.text
.org 0x480
_start:
    li t0, 0x80000
    li t1, 0x8fa00
    li t2, 0xff2b2115
clear:
    sw t2, 0(t0)
    addi t0, t0, 4
    bltu t0, t1, clear

    la s6, pigments
bias:
    li x23, 2
    li a0, 0x834c8
    li a1, 8
row:
    li a2, 28
column:
    andi a3, a2, 1
    add a3, a3, x23
    slli a3, a3, 2
    add a3, s6, a3
    lw t0, 0(a3)
overlay:
    sw t0, 0(a0)
    addi a0, a0, 4
    addi a2, a2, -1
    bnez a2, column
    addi a0, a0, 528
    addi a1, a1, -1
    bnez a1, row

    li t0, 0xff000
    li t1, 1
    sw t1, 0(t0)
    ebreak

.data
pigments:
    .word 0xffe8b936, 0xffe0a42b
    .word 0xff23fe70, 0xff3fff9e
