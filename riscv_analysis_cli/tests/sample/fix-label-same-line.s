# Labels share a line with the first instruction and with a return. The
# saves go after `clamp:` and the restores after `out:`, so the branch to
# `out` still restores s1.
start:
	li	a0, 12
	jal	clamp
	li	a7, 1
	ecall
	li	a7, 10
	ecall

clamp:	li	s1, 9
	bge	s1, a0, out
	mv	a0, s1
out:	ret
