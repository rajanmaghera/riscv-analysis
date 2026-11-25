# outer ends by jumping into inner, which start also calls, so inner's
# return belongs to both functions.
start:
	jal	outer
	jal	inner
	li	a7, 10
	ecall

outer:
	li	s0, 1
	j	inner

inner:
	addi	a0, a0, 1
	ret
