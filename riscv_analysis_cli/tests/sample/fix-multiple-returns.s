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
	li	s1, 10
	blt	a0, s1, small
	sub	a0, a0, s1
	ret
small:
	add	a0, a0, s1
	ret
