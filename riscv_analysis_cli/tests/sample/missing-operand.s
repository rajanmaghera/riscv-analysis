main:
    add     a1, zero
    li      t0, 5
    mv      a0, t0
    li      a7, 1
    ecall
    li      a7, 10
    ecall
