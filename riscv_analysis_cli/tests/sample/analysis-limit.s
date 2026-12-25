main:
    jal  dynamic_frame
    jal  loop_moves_sp
    li   a7, 10
    ecall

# sp moves by an unknown amount: reported once, at the sub. s0 restores sp.
dynamic_frame:
    addi sp, sp, -16
    sw   s0, 0(sp)
    mv   s0, sp
    lw   t0, 0(a0)
    sub  sp, sp, t0
    addi sp, sp, -4
    addi sp, sp, 4
    mv   sp, s0
    lw   s0, 0(sp)
    addi sp, sp, 16
    ret

# sp moves in a loop: reported once, at the start of the loop.
loop_moves_sp:
    li   t0, 4
push:
    addi sp, sp, -4
    addi t0, t0, -1
    bnez t0, push
    ret
