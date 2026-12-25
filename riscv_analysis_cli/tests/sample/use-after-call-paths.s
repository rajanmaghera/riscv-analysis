main:
    li   a0, 1
    jal  f
    li   a7, 10
    ecall

f:
    addi sp, sp, -16
    sw   ra, 12(sp)
    li   t0, 5
    jal  g
    beqz a0, is_zero
    blt  a0, x0, negative
    add  a0, a0, t0
    j    done
is_zero:
    addi a0, t0, 1
    j    done
negative:
    jal  g
    add  a0, a0, t0
done:
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

g:
    addi a0, a0, 1
    ret
