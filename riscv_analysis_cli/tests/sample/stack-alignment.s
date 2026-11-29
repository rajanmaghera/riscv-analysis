main:
    jal  f
    li   a7, 10
    ecall

# An 8-byte frame: aligned to 4 bytes, but not to 16.
f:
    addi sp, sp, -8
    sw   ra, 4(sp)
    jal  g
    lw   ra, 4(sp)
    addi sp, sp, 8
    ret

g:
    ret
