# In the program entry, a store at an unknown index into a stack array may
# overwrite the saved value: reported once, although it is in a loop.
main:
    addi sp, sp, -32
    li   t0, 7
    sw   t0, 28(sp)
    li   s0, 4
    la   s1, table
clear:
    lw   t1, 0(s1)
    add  t1, sp, t1
    sw   zero, 0(t1)
    addi s0, s0, -1
    bnez s0, clear
    lw   a0, 28(sp)
    # A store to a global is not a store to the stack: not reported.
    sw   t0, 24(sp)
    lui  t1, %hi(table)
    sw   zero, %lo(table)(t1)
    lw   a1, 24(sp)
    jal  dynamic_frame
    jal  loop_moves_sp
    jal  stack_array
    jal  heap_and_global
    # Nothing is read back after this store: not reported.
    lw   t1, 0(s1)
    add  t1, sp, t1
    sw   zero, 0(t1)
    addi sp, sp, 32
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

# The same in a function: the warning about the caller's frame marks the
# store, so no limit is reported.
stack_array:
    addi sp, sp, -32
    sw   s0, 28(sp)
    li   s0, 4
fill:
    slli t1, s0, 2
    add  t1, sp, t1
    sw   zero, 0(t1)
    addi s0, s0, -1
    bnez s0, fill
    lw   s0, 28(sp)
    addi sp, sp, 32
    ret

# Stores through pointers that do not come from sp: not reported.
heap_and_global:
    addi sp, sp, -16
    sw   s0, 0(sp)
    lw   s0, 0(a0)
    sw   zero, 0(s0)
    sw   zero, 0(a0)
    slli t0, a1, 2
    la   t1, table
    add  t1, t1, t0
    sw   zero, 0(t1)
    lw   s0, 0(sp)
    addi sp, sp, 16
    ret

.data
table: .word 0, 0, 0, 0
