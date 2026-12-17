# pick writes s1 and returns from two places. `rva fix` saves s1 at the
# entry and restores it before both returns.
start:
	li	a0, 4
	jal	pick
	li	a7, 1
	ecall
	li	a7, 10
	ecall

pick:
# save to stack
addi sp, sp, -16
sw s1, 0(sp)
	li	s1, 10
	blt	a0, s1, small
	sub	a0, a0, s1
# restore from stack
lw s1, 0(sp)
addi sp, sp, 16
	ret
small:
	add	a0, a0, s1
# restore from stack
lw s1, 0(sp)
addi sp, sp, 16
	ret
