main:
	li	a0, 1
	jal	clamp
	li	a7, 1
	ecall
	li	a7, 10
	ecall
clamp:
	bltz	a0, negative
	ret
negative:
	li	a0, 0
