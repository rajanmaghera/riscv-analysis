.text
main:
    jal     clear
    li      a7, 10
    ecall

.section .init,"ax",@progbits
startup:
    nop

.data
value: .word 1
clear:
    li      a0, 0
    ret
