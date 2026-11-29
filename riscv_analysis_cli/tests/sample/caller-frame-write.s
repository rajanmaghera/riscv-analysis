main:
    jal  framed
    jal  above_frame
    jal  straddle
    jal  below_entry
    li   a7, 10
    ecall

# Stores inside its own frame: not reported.
framed:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, 0(sp)
    lw   s0, 0(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# 20(sp) after a 16-byte frame is 4 bytes into the caller's frame.
above_frame:
    addi sp, sp, -16
    sw   a0, 20(sp)
    addi sp, sp, 16
    ret

# A word store at -2 also writes the caller's bytes at 0 and 1.
straddle:
    sw   a0, -2(sp)
    ret

# A byte store just below the entry sp: not reported.
below_entry:
    sb   a0, -1(sp)
    ret
