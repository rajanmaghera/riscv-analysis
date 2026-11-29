main:
    addi sp, sp, -2
    jal  f
    li   a7, 1
    ecall
    li   a7, 10
    ecall

f:
    addi a0, a0, 1
    ret
