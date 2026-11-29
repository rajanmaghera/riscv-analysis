main:
    li   a0, 1
    jal  f
    li   a7, 10
    ecall

# A 10-byte frame: sp is misaligned at the call, but ra is saved and
# reloaded from the same (unaligned) address above sp, so it is restored.
f:
    addi sp, sp, -10
    sw   ra, 4(sp)
    beqz a0, f_skip
    li   s0, 1
f_skip:
    jal  g
    lw   ra, 4(sp)
    addi sp, sp, 10
    ret

g:
    ret
