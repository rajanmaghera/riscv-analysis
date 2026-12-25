use riscv_analysis::parser::{
    ArithType, BasicType, BranchType, CsrIType, CsrType, IArithType, IgnoreType, JumpLinkRType,
    JumpLinkType, LoadType, PseudoType, RVInst, RVInstType, StoreType,
};

/// The instruction and its operands, in the order that the parser reads them.
pub fn syntax(inst: RVInst) -> String {
    let operands = match RVInstType::from(&inst) {
        RVInstType::Arith(_) => "rd, rs1, rs2",
        RVInstType::IArith(IArithType::Auipc | IArithType::Lui) | RVInstType::UpperArith(_) => {
            "rd, imm"
        }
        RVInstType::IArith(_) | RVInstType::JumpLinkR(JumpLinkRType::Jalr) => "rd, rs1, imm",
        RVInstType::Basic(_) | RVInstType::Ignore(_) | RVInstType::Float => "",
        RVInstType::JumpLink(JumpLinkType::Jal) => "rd, label",
        RVInstType::JumpLink(JumpLinkType::Tail) => "label",
        RVInstType::Load(_) => "rd, imm(rs1)",
        RVInstType::Store(_) => "rs2, imm(rs1)",
        RVInstType::Csr(_) => "rd, csr, rs1",
        RVInstType::CsrI(_) => "rd, csr, imm",
        RVInstType::Branch(_) => "rs1, rs2, label",
        RVInstType::Pseudo(pseudo) => pseudo_operands(&pseudo),
    };
    format!("{inst} {operands}").trim_end().to_string()
}

fn pseudo_operands(pseudo: &PseudoType) -> &'static str {
    match pseudo {
        PseudoType::Ret | PseudoType::Nop => "",
        PseudoType::J | PseudoType::B | PseudoType::Call => "label",
        PseudoType::Jr => "rs1",
        PseudoType::Beqz
        | PseudoType::Bnez
        | PseudoType::Bltz
        | PseudoType::Bgez
        | PseudoType::Bgtz
        | PseudoType::Blez => "rs1, label",
        PseudoType::Bgt | PseudoType::Ble | PseudoType::Bgtu | PseudoType::Bleu => {
            "rs1, rs2, label"
        }
        PseudoType::La => "rd, label",
        PseudoType::Li => "rd, imm",
        PseudoType::Mv
        | PseudoType::Neg
        | PseudoType::Not
        | PseudoType::Seqz
        | PseudoType::Snez
        | PseudoType::Sltz
        | PseudoType::Sgtz => "rd, rs1",
        PseudoType::Sgt | PseudoType::Sgtu => "rd, rs1, rs2",
        PseudoType::Csrr => "rd, csr",
        PseudoType::Csrc | PseudoType::Csrs | PseudoType::Csrw => "csr, rs1",
        PseudoType::Csrci | PseudoType::Csrsi | PseudoType::Csrwi => "csr, imm",
    }
}

/// The long name of the instruction, then other names it is searched by.
pub fn long_names(inst: RVInst) -> &'static str {
    match RVInstType::from(&inst) {
        RVInstType::Arith(arith) => arith_names(arith),
        RVInstType::IArith(arith) | RVInstType::UpperArith(arith) => iarith_names(arith),
        RVInstType::Basic(basic) => match basic {
            BasicType::Ebreak => "environment break, breakpoint",
            BasicType::Ecall => "environment call, system call, syscall",
            BasicType::Uret => "user return, return from interrupt handler",
        },
        RVInstType::JumpLink(jump) => match jump {
            JumpLinkType::Jal => "jump and link, call",
            JumpLinkType::Tail => "tail call",
        },
        RVInstType::JumpLinkR(JumpLinkRType::Jalr) => "jump and link register, indirect call",
        RVInstType::Load(load) => match load {
            LoadType::Lb => "load byte",
            LoadType::Lbu => "load byte unsigned",
            LoadType::Lh => "load halfword",
            LoadType::Lhu => "load halfword unsigned",
            LoadType::Lw => "load word",
            LoadType::Lwu => "load word unsigned",
        },
        RVInstType::Store(store) => match store {
            StoreType::Sb => "store byte",
            StoreType::Sh => "store halfword",
            StoreType::Sw => "store word",
        },
        RVInstType::Csr(csr) => match csr {
            CsrType::Csrrw => "control and status register read and write",
            CsrType::Csrrs => "control and status register read and set bits",
            CsrType::Csrrc => "control and status register read and clear bits",
        },
        RVInstType::CsrI(csr) => match csr {
            CsrIType::Csrrwi => "control and status register read and write immediate",
            CsrIType::Csrrsi => "control and status register read and set bits immediate",
            CsrIType::Csrrci => "control and status register read and clear bits immediate",
        },
        RVInstType::Ignore(ignore) => match ignore {
            IgnoreType::Fence => "memory fence",
            IgnoreType::Fencei => "instruction fence",
        },
        RVInstType::Branch(branch) => match branch {
            BranchType::Beq => "branch if equal",
            BranchType::Bge => "branch if greater than or equal",
            BranchType::Bgeu => "branch if greater than or equal unsigned",
            BranchType::Blt => "branch if less than",
            BranchType::Bltu => "branch if less than unsigned",
            BranchType::Bne => "branch if not equal",
        },
        RVInstType::Pseudo(pseudo) => pseudo_names(&pseudo),
        RVInstType::Float => "floating-point",
    }
}

fn arith_names(arith: ArithType) -> &'static str {
    match arith {
        ArithType::Add => "addition, plus",
        ArithType::Addw => "addition word",
        ArithType::And => "bitwise and",
        ArithType::Or => "bitwise or",
        ArithType::Sll => "shift left logical",
        ArithType::Sllw => "shift left logical word",
        ArithType::Slt => "set if less than",
        ArithType::Sltu => "set if less than unsigned",
        ArithType::Sra => "shift right arithmetic",
        ArithType::Sraw => "shift right arithmetic word",
        ArithType::Srl => "shift right logical",
        ArithType::Srlw => "shift right logical word",
        ArithType::Sub => "subtraction, minus",
        ArithType::Xor => "bitwise exclusive or",
        ArithType::Mul => "multiplication, times",
        ArithType::Mulh => "multiplication high",
        ArithType::Mulhsu => "multiplication high signed unsigned",
        ArithType::Mulhu => "multiplication high unsigned",
        ArithType::Div => "division, quotient",
        ArithType::Divu => "division unsigned, quotient",
        ArithType::Divw => "division word, quotient",
        ArithType::Rem => "remainder, modulus, mod",
        ArithType::Remu => "remainder unsigned, modulus, mod",
        ArithType::Remw => "remainder word, modulus, mod",
        ArithType::Remuw => "remainder unsigned word, modulus, mod",
    }
}

fn iarith_names(arith: IArithType) -> &'static str {
    match arith {
        IArithType::Addi => "addition immediate, plus",
        IArithType::Addiw => "addition immediate word",
        IArithType::Andi => "bitwise and immediate",
        IArithType::Ori => "bitwise or immediate",
        IArithType::Slli => "shift left logical immediate",
        IArithType::Slliw => "shift left logical immediate word",
        IArithType::Slti => "set if less than immediate",
        IArithType::Sltiu => "set if less than immediate unsigned",
        IArithType::Srai => "shift right arithmetic immediate",
        IArithType::Sraiw => "shift right arithmetic immediate word",
        IArithType::Srli => "shift right logical immediate",
        IArithType::Srliw => "shift right logical immediate word",
        IArithType::Xori => "bitwise exclusive or immediate",
        IArithType::Auipc => "add upper immediate to program counter",
        IArithType::Lui => "load upper immediate",
    }
}

fn pseudo_names(pseudo: &PseudoType) -> &'static str {
    match pseudo {
        PseudoType::Beqz => "branch if equal to zero",
        PseudoType::Bnez => "branch if not equal to zero",
        PseudoType::Bltz => "branch if less than zero, negative",
        PseudoType::Bgez => "branch if greater than or equal to zero",
        PseudoType::J => "jump, goto",
        PseudoType::Jr => "jump register",
        PseudoType::La => "load address",
        PseudoType::Li => "load immediate",
        PseudoType::Mv => "move, copy register",
        PseudoType::Neg => "negate, negative",
        PseudoType::Nop => "no operation",
        PseudoType::Not => "bitwise not, invert, complement",
        PseudoType::Ret => "return from function",
        PseudoType::Seqz => "set if equal to zero",
        PseudoType::Snez => "set if not equal to zero",
        PseudoType::Sgt => "set if greater than",
        PseudoType::Sgtz => "set if greater than zero, positive",
        PseudoType::Sgtu => "set if greater than unsigned",
        PseudoType::Sltz => "set if less than zero, negative",
        PseudoType::B => "branch, jump, goto",
        PseudoType::Call => "call function",
        PseudoType::Bgt => "branch if greater than",
        PseudoType::Ble => "branch if less than or equal",
        PseudoType::Bgtu => "branch if greater than unsigned",
        PseudoType::Bleu => "branch if less than or equal unsigned",
        PseudoType::Bgtz => "branch if greater than zero, positive",
        PseudoType::Blez => "branch if less than or equal to zero",
        PseudoType::Csrc => "control and status register clear bits",
        PseudoType::Csrr => "control and status register read",
        PseudoType::Csrs => "control and status register set bits",
        PseudoType::Csrw => "control and status register write",
        PseudoType::Csrci => "control and status register clear bits immediate",
        PseudoType::Csrsi => "control and status register set bits immediate",
        PseudoType::Csrwi => "control and status register write immediate",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use riscv_analysis::parser::{ParseError, RVDocument, RVFileParser};

    use crate::lsp::LSPFileReader;

    #[test]
    fn syntax_names_the_operands() {
        assert_eq!(syntax(RVInst::Rem), "rem rd, rs1, rs2");
        assert_eq!(syntax(RVInst::Lw), "lw rd, imm(rs1)");
        assert_eq!(syntax(RVInst::Ecall), "ecall");
    }

    #[test]
    fn the_parser_accepts_the_syntax_of_every_instruction() {
        for inst in RVInst::all() {
            if inst == RVInst::Auipc {
                continue;
            }
            let line = syntax(inst)
                .replace("rd", "t0")
                .replace("rs1", "t1")
                .replace("rs2", "t2")
                .replace("imm", "1")
                .replace(", csr", ", 64")
                .replace(" csr,", " 64,")
                .replace("label", "main");
            let uri = "file:///main.s".to_string();
            let text = format!("main:\n{line}\n");
            let docs = vec![RVDocument {
                uri: uri.clone(),
                text,
            }];
            let parsed = RVFileParser::new(LSPFileReader::new(docs))
                .parse_from_file(&uri, true)
                .unwrap();
            assert!(
                parsed
                    .errors
                    .iter()
                    .all(|error| matches!(error, ParseError::Unsupported(_))),
                "{line}: {:?}",
                parsed.errors
            );
        }
    }
}
