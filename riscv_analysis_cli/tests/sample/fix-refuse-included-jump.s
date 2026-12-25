# The jump back to countdown's entry is in an included file, which
# `rva fix` does not edit, so countdown is left alone.
start:
	li	a0, 3
	jal	countdown
	li	a7, 10
	ecall

countdown:
	addi	s0, a0, -1
	mv	a0, s0
.include "fix-refuse-included-jump.inc.s"
	ret
