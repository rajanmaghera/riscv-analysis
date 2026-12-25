# naïve café: “quotes”, 日本語 and 🎉
# countdown loops back to its own entry label. The branch is moved to a
# new label after the saves so the loop does not save s0 again.
start:
	li	a0, 3
	jal	countdown
	li	a7, 1
	ecall
	li	a7, 10
	ecall

countdown:
# save to stack
addi sp, sp, -16
sw s0, 0(sp)
countdown_body:
	addi	s0, a0, -1
	mv	a0, s0
	bnez	a0, countdown_body
# restore from stack
lw s0, 0(sp)
addi sp, sp, 16
	ret
