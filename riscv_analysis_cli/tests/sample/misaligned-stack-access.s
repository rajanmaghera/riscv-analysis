main:
    li   a0, 5
    jal  fn
    li   a7, 1
    ecall
    li   a7, 10
    ecall

fn:
    addi sp, sp, -16
    sw   a0, 4(sp)
    lw   t0, 2(sp)
    lh   t1, 6(sp)
    add  a0, t0, t1
    addi sp, sp, 16
    ret
