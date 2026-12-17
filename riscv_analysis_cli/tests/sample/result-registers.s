# pair returns its results in a0 and a2. The caller reads both.
start:
	li	a0, 4
	jal	pair
	add	a0, a0, a2
	li	a7, 1
	ecall
	li	a7, 10
	ecall

pair:
	addi	a0, a0, 1
	addi	a2, a0, 1
	ret
