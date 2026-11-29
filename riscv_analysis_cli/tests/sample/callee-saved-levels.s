main:
    li   a0, 1
    jal  every_path
    jal  some_path
    jal  save_on_one_path
    jal  untracked_load
    jal  spilled_below_sp
    jal  saved_and_restored
    li   a7, 10
    ecall

# s0 is overwritten on every path: not restored.
every_path:
    slli s0, a0, 1
    ret

# s0 is overwritten only when a0 < 0: not restored on at least one path.
some_path:
    bgez a0, some_path_done
    slli s0, a0, 1
some_path_done:
    ret

# s0 is saved on one path only, so the reload restores it on that path.
save_on_one_path:
    addi sp, sp, -16
    beqz a0, save_on_one_path_skip
    sw   s0, 8(sp)
save_on_one_path_skip:
    li   s0, 4
    lw   s0, 8(sp)
    addi sp, sp, 16
    ret

# The load may put the original value back: may not be restored.
untracked_load:
    lw   s0, 0(a0)
    ret

# The callee may overwrite the copy below sp: may not be restored.
spilled_below_sp:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, -4(sp)
    li   s0, 2
    jal  leaf
    lw   s0, -4(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# Saved in the frame and restored: nothing to report.
saved_and_restored:
    addi sp, sp, -16
    sw   s0, 8(sp)
    li   s0, 3
    lw   s0, 8(sp)
    addi sp, sp, 16
    ret

leaf:
    ret
