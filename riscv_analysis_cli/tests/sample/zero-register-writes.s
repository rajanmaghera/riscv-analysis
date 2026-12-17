# Writes to the zero register are discarded, so none of them is an unused
# value. The separate "Saving to zero register" warning still applies.
start:
	jal	work
	li	a7, 10
	ecall

work:
	nop
	addi	zero, a0, 1
	add	x0, a0, a0
	jal	zero, finish
finish:
	ret
