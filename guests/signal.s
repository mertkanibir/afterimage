# Signal | a 16-step triangle-wave sequencer at 8000 samples/s
# The counter rolls over one step early, skipping the last accent.
.text
_start:
    la s0, melody
    li s2, 0xff008
    li s3, 0xff000
    li s4, 0          # sequence index
    li s5, 0          # phase, unsigned Q0.16
    li s6, 0          # note count
    li s7, 64
    li s1, 7          # loop length
note:
    slli t0, s4, 1
    add t0, t0, s0
    lhu t1, 0(t0)
    li t2, 256
sample:
    add s5, s5, t1
    slli t3, s5, 16
    srai t3, t3, 16
    srai t4, t3, 31
    xor t3, t3, t4
    addi t3, t3, -2048
    li t5, 14336
    sub t3, t3, t5
    mul t3, t3, t2
    srai t3, t3, 8
    sw t3, 0(s2)
    addi t2, t2, -1
    bnez t2, sample
    addi s4, s4, 1
    bltu s4, s1, advance
    li s4, 0
advance:
    addi s6, s6, 1
    andi a0, s6, 15
    bnez a0, note
    sw s6, 0(s3)
    bltu s6, s7, note
    ebreak
.data
melody:
    .half 1802, 2703, 3604, 4286, 5406, 4286, 3604, 7209
