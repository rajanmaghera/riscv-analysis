main:
  jal f
  jal g
  li a7, 10
  ecall
f:
  beqz a0, 1f
  li a0, 2
1:
  ret
g:
  beqz a0, f_mid
  ret
