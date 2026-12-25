use crate::parser::RVInst;

pub enum MathOp {
    Add,
    And,
    Or,
    Sll,
    Slt,
    Sltu,
    Sra,
    Srl,
    Sub,
    Xor,
    Mul,
    Mulh,
    Mulhsu,
    Mulhu,
    Div,
    Divu,
    Rem,
    Remu,
}

impl RVInst {
    #[must_use]
    pub fn math_op(self) -> Option<MathOp> {
        match self {
            RVInst::Add | RVInst::Addi | RVInst::Addw | RVInst::Addiw => Some(MathOp::Add),
            RVInst::And | RVInst::Andi => Some(MathOp::And),
            RVInst::Or | RVInst::Ori => Some(MathOp::Or),
            RVInst::Sll | RVInst::Slli | RVInst::Sllw | RVInst::Slliw => Some(MathOp::Sll),
            RVInst::Slt | RVInst::Slti => Some(MathOp::Slt),
            RVInst::Sltu | RVInst::Sltiu => Some(MathOp::Sltu),
            RVInst::Sra | RVInst::Srai | RVInst::Sraw | RVInst::Sraiw => Some(MathOp::Sra),
            RVInst::Srl | RVInst::Srli | RVInst::Srlw | RVInst::Srliw => Some(MathOp::Srl),
            RVInst::Sub => Some(MathOp::Sub),
            RVInst::Xor | RVInst::Xori => Some(MathOp::Xor),
            RVInst::Mul => Some(MathOp::Mul),
            RVInst::Mulh => Some(MathOp::Mulh),
            RVInst::Mulhsu => Some(MathOp::Mulhsu),
            RVInst::Mulhu => Some(MathOp::Mulhu),
            RVInst::Div | RVInst::Divw => Some(MathOp::Div),
            RVInst::Divu => Some(MathOp::Divu),
            RVInst::Rem | RVInst::Remw => Some(MathOp::Rem),
            RVInst::Remu | RVInst::Remuw => Some(MathOp::Remu),
            _ => None,
        }
    }

    /// The arithmetic of `add`, `addi` and `sub`, the instructions that move
    /// the stack pointer.
    #[must_use]
    pub fn scalar_op(self) -> Option<MathOp> {
        match self {
            RVInst::Add | RVInst::Addi => Some(MathOp::Add),
            RVInst::Sub => Some(MathOp::Sub),
            _ => None,
        }
    }
}

impl MathOp {
    #[allow(clippy::cast_sign_loss)]
    #[must_use]
    pub fn operate(&self, x: i32, y: i32) -> i32 {
        match self {
            MathOp::Add => x.wrapping_add(y),
            MathOp::And => x & y,
            MathOp::Or => x | y,
            MathOp::Sll => x.wrapping_shl(y as u32),
            MathOp::Slt => i32::from(x < y),
            MathOp::Sltu => i32::from((x as u32) < (y as u32)),
            MathOp::Sra => x.wrapping_shr(y as u32),
            #[allow(clippy::cast_possible_wrap)]
            MathOp::Srl => (x as u32).wrapping_shr(y as u32) as i32,
            MathOp::Sub => x.wrapping_sub(y),
            MathOp::Xor => x ^ y,
            MathOp::Mul => x.wrapping_mul(y),
            MathOp::Mulh => {
                let (x, y) = (i64::from(x), i64::from(y));
                ((x * y) >> 32) as i32
            }
            MathOp::Mulhsu => {
                let (x, y) = (i64::from(x), i64::from(y as u32));
                ((x * y) >> 32) as i32
            }
            MathOp::Mulhu => {
                let (x, y) = (u64::from(x as u32), u64::from(y as u32));
                ((x * y) >> 32) as i32
            }
            // NOTE: The RISC-V spec doesn't trap for integer division by zero,
            // instead, RISC-V returns the following results for x / 0 (or x % 0):
            // - div   -1
            // - divu: 2^32 - 1
            // - rem:  x
            // - remu: x
            MathOp::Div => match y {
                0 => -1,
                _ => x.wrapping_div(y),
            },
            MathOp::Divu => match y {
                0 => -1,
                #[allow(clippy::cast_possible_wrap)]
                _ => (x as u32 / y as u32) as i32,
            },
            MathOp::Rem => match y {
                0 => x,
                _ => x.wrapping_rem(y),
            },
            MathOp::Remu => match y {
                0 => x,
                #[allow(clippy::cast_possible_wrap)]
                _ => (x as u32 % y as u32) as i32,
            },
        }
    }
}

#[cfg(test)]
mod test {
    use super::MathOp;

    #[allow(overflowing_literals)]
    #[test]
    fn bitwise() {
        assert_eq!(MathOp::And.operate(0xABCD_EF01, 0x1234_5678), 0x0204_4600);
        assert_eq!(MathOp::Or.operate(0xABCD_EF01, 0x1234_5678), 0xBBFD_FF79);
        assert_eq!(MathOp::Xor.operate(0xABCD_EF01, 0x1234_5678), 0xb9f9_b979);
    }

    #[test]
    fn div_zero() {
        assert_eq!(MathOp::Div.operate(12_345_678, 0), -1);
        assert_eq!(MathOp::Divu.operate(12_345_678, 0), -1);
        assert_eq!(MathOp::Rem.operate(12_345_678, 0), 12_345_678);
        assert_eq!(MathOp::Remu.operate(12_345_678, 0), 12_345_678);
    }

    #[test]
    fn shifts_use_the_low_five_bits_of_the_amount() {
        assert_eq!(MathOp::Sll.operate(1, 33), 2);
        assert_eq!(MathOp::Sll.operate(1, -1), i32::MIN);
        assert_eq!(MathOp::Sra.operate(-8, 33), -4);
        assert_eq!(MathOp::Srl.operate(-1, -1), 1);
    }

    #[test]
    fn overflow_wraps() {
        assert_eq!(MathOp::Add.operate(i32::MAX, 1), i32::MIN);
        assert_eq!(MathOp::Sub.operate(i32::MIN, 1), i32::MAX);
        assert_eq!(MathOp::Mul.operate(i32::MIN, -1), i32::MIN);
        assert_eq!(MathOp::Div.operate(i32::MIN, -1), i32::MIN);
        assert_eq!(MathOp::Rem.operate(i32::MIN, -1), 0);
    }

    #[test]
    fn upper_multiply_uses_the_sign_of_each_operand() {
        assert_eq!(MathOp::Mulh.operate(-1, -1), 0);
        assert_eq!(MathOp::Mulh.operate(i32::MIN, i32::MIN), 0x4000_0000);
        assert_eq!(MathOp::Mulhsu.operate(2, -1), 1);
        assert_eq!(MathOp::Mulhsu.operate(-1, -1), -1);
        assert_eq!(MathOp::Mulhsu.operate(i32::MIN, -1), i32::MIN);
        assert_eq!(MathOp::Mulhu.operate(-1, -1), -2);
        assert_eq!(MathOp::Mulhu.operate(2, -1), 1);
    }
}
