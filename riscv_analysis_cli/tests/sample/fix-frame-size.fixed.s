# keep writes s0 and calls total, so `rva fix` saves ra and s0 in a
# 16-byte frame. total only uses temporaries and is left unchanged.
start:
	li	a0, 2
	jal	keep
	li	a7, 1
	ecall
	li	a7, 10
	ecall

keep:
# save to stack
addi sp, sp, -16
sw ra, 0(sp)
sw s0, 4(sp)
	mv	s0, a0
	jal	total
	add	a0, a0, s0
# restore from stack
lw ra, 0(sp)
lw s0, 4(sp)
addi sp, sp, 16
	ret

total:
	li	t0, 3
	add	a0, a0, t0
	ret
