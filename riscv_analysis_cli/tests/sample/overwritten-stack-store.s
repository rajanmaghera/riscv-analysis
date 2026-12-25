.data
shared: .word 0

.text
main:
    jal  overwritten
    jal  overwritten_on_both_branches
    jal  overwritten_on_one_branch
    jal  read_first
    jal  read_by_call
    jal  read_through_unknown_address
    jal  address_escapes
    jal  other_location
    jal  loop_counter
    jal  leaves_on_one_branch
    jal  external
    li   a7, 10
    ecall

# Reported: the second store replaces the first before the load.
overwritten:
    addi sp, sp, -16
    li   t0, 1
    sw   t0, 0(sp)
    li   t1, 2
    sw   t1, 0(sp)
    lw   a0, 0(sp)
    addi sp, sp, 16
    ret

# Reported with both overwriting stores: every path replaces the value.
overwritten_on_both_branches:
    addi sp, sp, -16
    sw   a0, 4(sp)
    beqz a0, both_else
    li   t0, 3
    sw   t0, 4(sp)
    j    both_end
both_else:
    li   t0, 4
    addi t1, sp, 4
    sw   t0, 0(t1)
both_end:
    lw   a0, 4(sp)
    addi sp, sp, 16
    ret

# Not reported: the path that skips the second store reads the first value.
overwritten_on_one_branch:
    addi sp, sp, -16
    sw   a0, 0(sp)
    beqz a0, one_end
    li   t0, 5
    sw   t0, 0(sp)
one_end:
    lw   a0, 0(sp)
    addi sp, sp, 16
    ret

# Not reported: part of the value is read before it is replaced.
read_first:
    addi sp, sp, -16
    sw   a0, 0(sp)
    lb   t0, 1(sp)
    sw   t0, 0(sp)
    lw   a0, 0(sp)
    addi sp, sp, 16
    ret

# Not reported: the callee gets the address and reads the value.
read_by_call:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   a0, 0(sp)
    mv   a0, sp
    jal  load_word
    sw   a0, 0(sp)
    lw   a0, 0(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

load_word:
    lw   a0, 0(a0)
    ret

# Not reported: the load may read the stack.
read_through_unknown_address:
    addi sp, sp, -16
    sw   a0, 0(sp)
    andi t0, a0, 12
    add  t0, sp, t0
    lw   t1, 0(t0)
    sw   t1, 0(sp)
    lw   a0, 0(sp)
    addi sp, sp, 16
    ret

# Not reported: the address is saved where other code may read through it.
address_escapes:
    addi sp, sp, -16
    sw   a0, 0(sp)
    la   t0, shared
    sw   sp, 0(t0)
    sw   zero, 0(sp)
    lw   a0, 0(sp)
    addi sp, sp, 16
    ret

# Not reported: a different offset, and a narrower store.
other_location:
    addi sp, sp, -16
    sw   a0, 0(sp)
    sw   a0, 4(sp)
    sb   zero, 0(sp)
    lw   t0, 0(sp)
    lw   t1, 4(sp)
    add  a0, t0, t1
    addi sp, sp, 16
    ret

# Not reported: each iteration reads the value the last one stored.
loop_counter:
    addi sp, sp, -16
    mv   t0, a0
    sw   t0, 0(sp)
loop:
    lw   t0, 0(sp)
    addi t0, t0, -1
    sw   t0, 0(sp)
    bnez t0, loop
    lw   a0, 0(sp)
    addi sp, sp, 16
    ret

# Not reported: the branch leaves for code that is not in this file, which may
# read the value.
leaves_on_one_branch:
    addi sp, sp, -16
    sw   a0, 0(sp)
    beqz a0, external
    sw   zero, 0(sp)
    lw   a0, 0(sp)
    addi sp, sp, 16
    ret
