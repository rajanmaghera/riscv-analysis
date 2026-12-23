# CSR instructions write the CSR's old value, which is unknown, to rd.
main:
	li	t1, 1
	csrrw	t0, 0x300, t1
	csrrs	t2, 0x300, zero
	csrrwi	t3, 0x300, 1
	add	a0, t0, t2
	add	a0, a0, t3
	li	a7, 1
	ecall
	li	a7, 10
	ecall
