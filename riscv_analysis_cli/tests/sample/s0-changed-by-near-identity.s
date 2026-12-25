main:
    jal or_max
    jal and_max
    jal and_min
    jal shift_zero
    jal mulh_one
    jal xor_self
    jal kept
    li a7, 10
    ecall

or_max:
    li t1, 0x7FFFFFFF
    or s0, s0, t1
    ret

and_max:
    li t1, 0x7FFFFFFF
    and s0, s0, t1
    ret

and_min:
    li t1, 0x80000000
    and s0, s0, t1
    ret

shift_zero:
    li t1, 0
    sll s0, t1, s0
    ret

mulh_one:
    li t1, 1
    mulh s0, s0, t1
    ret

xor_self:
    xor s0, s0, s0
    ret

kept:
    li t1, -1
    and s0, s0, t1
    li t1, 1
    mul s0, s0, t1
    or s0, s0, zero
    ret
