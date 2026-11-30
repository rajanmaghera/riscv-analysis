# grow moves sp down and returns without moving it back.
start:
	jal	grow
	li	a7, 10
	ecall

grow:
	addi	sp, sp, -16
	li	s0, 1
	ret
