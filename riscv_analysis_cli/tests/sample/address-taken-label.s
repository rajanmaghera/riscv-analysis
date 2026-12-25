.data
callback: .word 0
count: .word 0

.text
main:
    la t0, on_event
    la t1, callback
    sw t0, 0(t1)
    li a0, 1
    la t1, callback
    lw t0, 0(t1)
    jalr ra, 0(t0)
    li a7, 10
    ecall

on_event:
    la t0, count
    sw a0, 0(t0)
    ret

never_used:
    ret
