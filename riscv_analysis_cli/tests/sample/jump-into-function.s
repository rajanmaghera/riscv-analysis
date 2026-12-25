# The branch in main enters count_down at loop, not at its first instruction.
main:
	li	a0, 3
	jal	count_down
	beqz	a0, loop
	li	a7, 10
	ecall

count_down:
	addi	a0, a0, 1
loop:
	addi	a0, a0, -1
	bnez	a0, loop
	ret
