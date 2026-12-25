    .data
count:
    .word 3

    .text
main:
    la   t0, count
    lw   a0, 0(t0)
    beqz a0, count
    li   a7, 1
    ecall
    li   a7, 10
    ecall
