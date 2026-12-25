# Copying a stack buffer out by bytes (f) or by words (g) does not let sp escape.
main:
  jal f
  jal g
  li a7, 10
  ecall
f:
  addi sp, sp, -48
  sw ra, 44(sp)
  sw s0, 40(sp)
  mv s0, a0
  mv a0, sp
  jal fill
  mv t0, sp
  mv t1, s0
  addi t3, sp, 32
copy:
  lbu t2, 0(t0)
  sb t2, 0(t1)
  addi t0, t0, 1
  addi t1, t1, 1
  bne t0, t3, copy
  li a0, 8
  jal alloc
  sw zero, 0(a0)
  lw ra, 44(sp)
  lw s0, 40(sp)
  addi sp, sp, 48
  ret
g:
  addi sp, sp, -48
  sw ra, 44(sp)
  sw s0, 40(sp)
  mv s0, a0
  mv a0, sp
  jal fill
  mv t0, sp
  mv t1, s0
  addi t3, sp, 32
copy_words:
  lw t2, 0(t0)
  sw t2, 0(t1)
  addi t0, t0, 4
  addi t1, t1, 4
  bne t0, t3, copy_words
  li a0, 8
  jal alloc
  sw zero, 0(a0)
  lw ra, 44(sp)
  lw s0, 40(sp)
  addi sp, sp, 48
  ret
fill:
  sw zero, 0(a0)
  ret
alloc:
  li a7, 9
  ecall
  ret
