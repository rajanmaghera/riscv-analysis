# abort never returns, so the code after the call is reached only by the
# branch, which leaves a0 and a2 as they were.
main:
    li   a0, 1
    li   a2, 3
    bge  a2, a0, ok
    call abort
ok:
    add  a0, a0, a2
    li   a7, 1
    ecall
    li   a7, 10
    ecall
