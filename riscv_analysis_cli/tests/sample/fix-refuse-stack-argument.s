# start passes an argument at 0(sp); first reads it there.
start:
	addi	sp, sp, -16
	li	t0, 5
	sw	t0, 0(sp)
	jal	first
	addi	sp, sp, 16
	li	a7, 10
	ecall

first:
	lw	a0, 0(sp)
	li	s0, 2
	ret
