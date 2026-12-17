# A store through an address the analysis cannot follow (sp rounded down
# with andi) may overwrite the saved s0, so the restore is not trusted.
main:
    jal     fn
    li      a7, 10
    ecall

fn:
    addi    sp, sp, -16
    sw      s0, 12(sp)
    andi    t1, sp, -16
    sw      zero, 0(t1)
    li      s0, 5
    lw      s0, 12(sp)
    addi    sp, sp, 16
    ret
