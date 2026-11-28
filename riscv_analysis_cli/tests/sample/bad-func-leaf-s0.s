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
bad_func:              # returns 3*a0 if a0 < 0, else a0
    bgez a0, done
    slli s0, a0, 1     # BUG: s0 used as scratch, not saved
    add  a0, a0, s0
done:
    ret
