    .text
main:
    li   a0, 3
    call good_func
    li   a7, 10
    ecall
good_func:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, 8(sp)
    mv   s0, a0
    call bad_func
    add  a0, a0, s0
    lw   ra, 12(sp)
    lw   s0, 8(sp)
    addi sp, sp, 16
    ret
bad_func:              # returns n + (n-1) + ... + 1
    beqz a0, base
    sw   ra, 12(sp)    # BUG: no frame allocated, overwrites caller's saved ra
    mv   s0, a0        # BUG: s0 not saved
    addi a0, a0, -1
    call bad_func
    add  a0, a0, s0
    lw   ra, 12(sp)
    ret
base:
    ret
