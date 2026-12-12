# Orbit | Q8.8 semi-implicit Euler integrator
# Render the star chart once. Accumulate positions on top.
.text
_start:
    la s0, palette
    la t0, sky
    li t1, 0x80000
chart:
    lbu t3, 0(t0)
    beqz t3, launch
    lbu t2, 1(t0)
    addi t0, t0, 2
    slli a0, t2, 2
    add a0, a0, s0
    lw a1, 0(a0)
span:
    sw a1, 0(t1)
    addi t1, t1, 4
    addi t3, t3, -1
    bnez t3, span
    j chart

launch:
    li s2, 0xff000
    li s3, 0           # simulation ticks
    li s4, 13312       # x = +52
    li s5, 0           # y = 0
    li s6, 0           # vx
    li s7, -550        # vy
    li s8, 0x80000
    li s9, 160
    li s10, 0xffdbeb66
    li s1, 17          # burn threshold
integrate:
    addi s3, s3, 1
    bne s3, s1, coast
    addi s6, s6, -430  # radial impulse
coast:
    srai t0, s4, 8
    srai t1, s5, 8
    sub s6, s6, t0
    sub s7, s7, t1
    add s4, s4, s6
    add s5, s5, s7
    srai t0, s4, 8
    srai t1, s5, 8
    addi t0, t0, 80
    addi t1, t1, 50
    bgeu t0, s9, next
    li a1, 100
    bgeu t1, a1, next
    mul t1, t1, s9
    add t1, t1, t0
    slli t1, t1, 2
    add t1, t1, s8
    sw s10, 0(t1)
next:
    andi a0, s3, 127
    bnez a0, integrate
    sw s3, 0(s2)
    j integrate
.data
sky:
    .incbin "orbit.rle"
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
