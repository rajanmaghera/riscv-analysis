# Once sp is stored to a global, an address loaded from a global or returned
# by a call may point into the stack.
.data
frame:  .word 0
buffer: .word 0

.text
main:
    jal     escapes_through_load
    jal     escapes_through_call
    jal     keeps_sp
    jal     restores_sp
    li      a7, 10
    ecall

escapes_through_load:
    addi    sp, sp, -16
    sw      s0, 12(sp)
    la      t0, frame
    sw      sp, 0(t0)
    lw      t1, 0(t0)
    sw      zero, 12(t1)
    li      s0, 5
    mv      a0, s0
    lw      s0, 12(sp)
    addi    sp, sp, 16
    ret

escapes_through_call:
    addi    sp, sp, -16
    sw      ra, 8(sp)
    sw      s0, 12(sp)
    la      t0, frame
    sw      sp, 0(t0)
    jal     get_frame
    sw      zero, 12(a0)
    li      s0, 5
    mv      a0, s0
    lw      s0, 12(sp)
    lw      ra, 8(sp)
    addi    sp, sp, 16
    ret

get_frame:
    la      t0, frame
    lw      a0, 0(t0)
    ret

keeps_sp:
    addi    sp, sp, -16
    sw      s0, 12(sp)
    sw      sp, 8(sp)
    la      t0, buffer
    lw      t1, 0(t0)
    sw      zero, 12(t1)
    li      s0, 5
    mv      a0, s0
    lw      s0, 12(sp)
    addi    sp, sp, 16
    ret

restores_sp:
    addi    sp, sp, -16
    sw      ra, 12(sp)
    la      t0, frame
    sw      sp, 0(t0)
    lw      sp, 0(t0)
    jal     get_frame
    lw      ra, 12(sp)
    addi    sp, sp, 16
    ret
