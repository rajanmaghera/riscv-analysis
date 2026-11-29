main:
    li   a0, 1
    jal  f
    li   a7, 10
    ecall

f:
    addi sp, sp, -16
    sw   ra, 12(sp)
    li   t0, 5
    jal  g
    add  a0, a0, t0
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

g:
    addi a0, a0, 1
    ret
