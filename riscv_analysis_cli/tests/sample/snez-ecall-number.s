main:
    li      t0, 5
    snez    a7, t0
    li      a0, 42
    ecall
    li      a7, 10
    ecall
