main:
    li   a0, 1
    jal  frame_not_freed
    jal  frame_on_one_path
    li   a7, 10
    ecall

# The frame is never freed: the error points at the allocation.
frame_not_freed:
    addi sp, sp, -16
    sw   ra, 12(sp)
    jal  leaf
    lw   ra, 12(sp)
    ret

# A frame is allocated on one path only and never freed.
frame_on_one_path:
    beqz a0, frame_on_one_path_done
    addi sp, sp, -16
frame_on_one_path_done:
    ret

leaf:
    ret
