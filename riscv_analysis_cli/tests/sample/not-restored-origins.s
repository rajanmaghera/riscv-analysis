main:
    li   a0, 1
    jal  two_writes
    li   a7, 10
    ecall

# s0 is overwritten on both branches: both writes are attached to the
# error at the return.
two_writes:
    beqz a0, two_writes_else
    li   s0, 1
    j    two_writes_done
two_writes_else:
    slli s0, a0, 2
two_writes_done:
    mv   a0, s0
    ret
