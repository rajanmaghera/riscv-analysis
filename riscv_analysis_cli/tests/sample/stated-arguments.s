main:
    li   a0, 1
    li   a1, 2
    jal  ignores_arg
    li   a7, 10
    ecall

ignores_arg:
    ret

# Nothing here calls the function below.
.globl missing_arg
missing_arg:
    add  a0, a0, a1
    ret
