    .data
counter:
    .word   3

    .text
main:
    jal     load_counter
    li      a7, 1
    ecall
    li      a7, 10
    ecall

load_counter:
    lw      a0, counter
    ret
