# compute is defined elsewhere. It may overwrite t0 and a2, returns its
# results in a0 and a1, and preserves s0.
main:
    li   a0, 1
    li   a2, 3
    li   t0, 5
    li   s0, 7
    call compute
    add  a0, a0, a1
    add  a0, a0, s0
    add  a0, a0, t0
    add  a0, a0, a2
    li   t0, 1
    add  a0, a0, t0
    li   a7, 1
    ecall
    li   a7, 10
    ecall
