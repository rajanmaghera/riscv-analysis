main:
  jal f
  jal g
  jal h
  li a7, 10
  ecall
f:
  addi a0, a0, 1
  bnez a0, f2
  ret
f2:
  ret
.include "jumps-from-includes-1.s"
.include "jumps-from-includes-2.s"
