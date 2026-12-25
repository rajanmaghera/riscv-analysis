main:
    li   a0, 1
    li   a1, 2
    jal  ignores_arg
    li   a7, 10
    ecall

# @signature a0,a1:
ignores_arg:
    ret

# Nothing here calls the functions below.

# @signature a0:a0
never_called:
    addi a0, a0, 1
    ret

# @signature a0:a0
extra_result:
    addi a0, a0, 1
    li   a1, 2
    ret

# @signature a0:a0
missing_arg:
    add  a0, a0, a1
    ret
