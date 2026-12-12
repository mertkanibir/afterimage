# Eclipse | A coastal observatory at totality
# Runs of (length, intensity) describe the landscape.
# The high four intensities use the reflected-light palette.
.text
_start:
    la s0, palette
    la t0, scenery
    li t1, 0x80000
    li t4, 48
    li s4, 0          # initialize the offset once at the waterline
paint:
    lbu t3, 0(t0)
    beqz t3, present
    lbu t2, 1(t0)
    addi t0, t0, 2
    bltu t2, t4, shade
    bnez s4, reflected
    li s1, 4          # reflected-light offset, in palette entries
    li s4, 1
reflected:
    add t2, t2, s1
shade:
    slli a0, t2, 2
    add a0, a0, s0
    lw a1, 0(a0)
stroke:
    sw a1, 0(t1)
    addi t1, t1, 4
    addi t3, t3, -1
    bnez t3, stroke
    j paint

# Later markers animate a line of ripples with the same light offset.
present:
    li s2, 0xff000
    li s3, 0
tick:
    addi s3, s3, 1
    sw s3, 0(s2)
    li t1, 0x8c498
    li t3, 14
wave:
    add t2, s3, t3
    andi t2, t2, 3
    addi t2, t2, 48
    add t2, t2, s1
    slli a0, t2, 2
    add a0, a0, s0
    lw a1, 0(a0)
    sw a1, 0(t1)
    addi t1, t1, 4
    addi t3, t3, -1
    bnez t3, wave
    j tick

.data
scenery:
    .incbin "eclipse.rle"
.align 2
palette:
    .word 0xff180c06, 0xff271309, 0xff331c0e, 0xff442710
    .word 0xff523716, 0xff6a5020, 0xff8a7232, 0xffa29752
    .word 0xffb4b477, 0xffbdcbaa, 0xffadd5e0, 0xff7bb7f1
    .word 0xff5991e9, 0xff3974ee, 0xff4294ff, 0xff6dc3ff
    .word 0xffa7edff, 0xffe8fbff, 0xff2c1b25, 0xff473050
    .word 0xff514394, 0xff4965d1, 0xff57a8fc, 0xff80deff
    .word 0xff392610, 0xff624e28, 0xffae9e5b, 0xffdbe096
    .word 0xffdff4d7, 0xff827527, 0xff533e16, 0xff39280e
    .word 0xff1c0f09, 0xff392617, 0xff4a3428, 0xff5d4437
    .word 0xff6c5454, 0xff766374, 0xff7b7dad, 0xff7497e5
    .word 0xff291909, 0xff39240d, 0xff4a3313, 0xff5b4619
    .word 0xff786027, 0xff998c44, 0xffafb276, 0xffc8e0ba
    .word 0xff525db1, 0xff518def, 0xff60bfff, 0xffadf2ff
    .word 0xff6a13bf, 0xff900bf1, 0xffa22cff, 0xffce84ff
