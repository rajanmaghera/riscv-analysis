main:
    li   a0, 1
    jal  read_after_call
    jal  leaf_scratch
    jal  restored_before_call
    li   a7, 10
    ecall

# t0 is kept below sp across a call: the read after the call is reported,
# with the store and the call attached.
read_after_call:
    addi sp, sp, -16
    sw   ra, 12(sp)
    li   t0, 7
    sw   t0, -4(sp)
    jal  leaf
    lw   t0, -4(sp)
    add  a0, a0, t0
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# A leaf uses memory below sp as scratch: only a hint at the store.
leaf_scratch:
    sw   a0, -4(sp)
    lw   a0, -4(sp)
    ret

# The value below sp is read back before any call: only a hint.
restored_before_call:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   a0, -4(sp)
    lw   a0, -4(sp)
    jal  leaf
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

leaf:
    ret
