f:
    addi a0, a0, 1
    ret

# @entry
main:
    addi sp, sp, -16
    li   t0, 5
    sw   t0, 12(sp)
    li   a0, 1
    jal  f
    lw   t0, 12(sp)
    add  a0, a0, t0
    li   a7, 1
    ecall
    li   a7, 10
    ecall
