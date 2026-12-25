# A value loaded with %lo and stored through a pointer is not a stack address.
.data
count: .word 3
.text
main:
  jal f
  li a7, 10
  ecall
f:
  addi sp, sp, -16
  sw s0, 12(sp)
  mv s0, a0
  lui t0, %hi(count)
  lw t1, %lo(count)(t0)
  sw t1, 0(s0)
  lw t2, 4(s0)
  sw zero, 0(t2)
  lw s0, 12(sp)
  addi sp, sp, 16
  ret
