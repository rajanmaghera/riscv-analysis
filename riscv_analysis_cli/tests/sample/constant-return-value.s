main:
    li      a0, 1
    jal     same_number
    mv      a7, a0
    li      a0, 42
    ecall
    li      a0, 1
    jal     either_number
    mv      a7, a0
    li      a0, 42
    ecall
    li      a7, 10
    ecall

same_number:
    beqz    a0, same_zero
    li      a0, 1
    ret
same_zero:
    li      a0, 1
    ret

either_number:
    beqz    a0, either_zero
    li      a0, 1
    ret
either_zero:
    li      a0, 34
    ret
