.data
x: .word 1
.text
main:
    li a0, -0x80000000
    li a7, 1
    ecall
    lui a0, %hi(x+99999999999)
    la a0, x+99999999999
    la a0, x+
    la a0, x+y
    li a7, 10
    ecall
