use std::rc::Rc;

use super::{
    ArithType, BasicType, BranchType, CsrIType, CsrImm, CsrType, FloatKind, IArithType, Imm,
    JumpLinkRType, JumpLinkType, LabelString, LoadType, PseudoType, RVInstructionNode, RVRegister,
    StoreType, With,
};

/// The data of an [`RVInstructionNode`]: its instruction and operands.
///
/// Two `RVInstructionNode`s are equal only if they have the same id (a generated UUID).
/// Compare their `ParserNodeDataWrapper`s to check that they are the same instruction
/// with the same operands. The id, source location, segment and labels are not part of
/// the data.
///
/// This is needed for testing, where the expected nodes have different ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParserNodeDataWrapper {
    Arith {
        inst: ArithType,
        rd: RVRegister,
        rs1: RVRegister,
        rs2: RVRegister,
    },
    IArith {
        inst: IArithType,
        rd: RVRegister,
        rs1: RVRegister,
        imm: Imm,
    },
    JumpLink {
        inst: JumpLinkType,
        rd: RVRegister,
        name: LabelString,
    },
    JumpLinkR {
        inst: JumpLinkRType,
        rd: RVRegister,
        rs1: RVRegister,
        imm: Imm,
    },
    Basic {
        inst: BasicType,
    },
    Branch {
        inst: BranchType,
        rs1: RVRegister,
        rs2: RVRegister,
        name: LabelString,
    },
    Store {
        inst: StoreType,
        rs1: RVRegister,
        rs2: RVRegister,
        imm: Imm,
    },
    Load {
        inst: LoadType,
        rd: RVRegister,
        rs1: RVRegister,
        imm: Imm,
    },
    LoadAddr {
        inst: PseudoType,
        rd: RVRegister,
        name: LabelString,
    },
    Csr {
        inst: CsrType,
        rd: RVRegister,
        csr: CsrImm,
        rs1: RVRegister,
    },
    CsrI {
        inst: CsrIType,
        rd: RVRegister,
        csr: CsrImm,
        imm: Imm,
    },
    Float {
        inst: String,
        kind: FloatKind,
        rd: Option<RVRegister>,
        rs1: Option<RVRegister>,
        imm: Option<Imm>,
        width: i32,
    },
}

impl From<&RVInstructionNode> for ParserNodeDataWrapper {
    fn from(node: &RVInstructionNode) -> Self {
        match node {
            RVInstructionNode::Arith(x) => Self::Arith {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                rs1: x.rs1.get_cloned(),
                rs2: x.rs2.get_cloned(),
            },
            RVInstructionNode::IArith(x) => Self::IArith {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                rs1: x.rs1.get_cloned(),
                imm: x.imm.get_cloned(),
            },
            RVInstructionNode::JumpLink(x) => Self::JumpLink {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                name: x.name.get_cloned(),
            },
            RVInstructionNode::JumpLinkR(x) => Self::JumpLinkR {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                rs1: x.rs1.get_cloned(),
                imm: x.imm.get_cloned(),
            },
            RVInstructionNode::Basic(x) => Self::Basic {
                inst: x.inst.get_cloned(),
            },
            RVInstructionNode::Branch(x) => Self::Branch {
                inst: x.inst.get_cloned(),
                rs1: x.rs1.get_cloned(),
                rs2: x.rs2.get_cloned(),
                name: x.name.get_cloned(),
            },
            RVInstructionNode::Store(x) => Self::Store {
                inst: x.inst.get_cloned(),
                rs1: x.rs1.get_cloned(),
                rs2: x.rs2.get_cloned(),
                imm: x.imm.get_cloned(),
            },
            RVInstructionNode::Load(x) => Self::Load {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                rs1: x.rs1.get_cloned(),
                imm: x.imm.get_cloned(),
            },
            RVInstructionNode::LoadAddr(x) => Self::LoadAddr {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                name: x.name.get_cloned(),
            },
            RVInstructionNode::Csr(x) => Self::Csr {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                csr: x.csr.get_cloned(),
                rs1: x.rs1.get_cloned(),
            },
            RVInstructionNode::CsrI(x) => Self::CsrI {
                inst: x.inst.get_cloned(),
                rd: x.rd.get_cloned(),
                csr: x.csr.get_cloned(),
                imm: x.imm.get_cloned(),
            },
            RVInstructionNode::Float(x) => Self::Float {
                inst: x.inst.get_cloned(),
                kind: x.kind,
                rd: x.rd.as_ref().map(With::get_cloned),
                rs1: x.rs1.as_ref().map(With::get_cloned),
                imm: x.imm.as_ref().map(With::get_cloned),
                width: x.width,
            },
        }
    }
}

pub trait ParserNodeData {
    fn data(&self) -> ParserNodeDataWrapper;
}

pub trait VecParserNodeData {
    fn data(&self) -> Vec<ParserNodeDataWrapper>;
}

impl ParserNodeData for RVInstructionNode {
    fn data(&self) -> ParserNodeDataWrapper {
        self.into()
    }
}

impl VecParserNodeData for Vec<RVInstructionNode> {
    fn data(&self) -> Vec<ParserNodeDataWrapper> {
        self.iter().map(ParserNodeData::data).collect()
    }
}

impl VecParserNodeData for Vec<Rc<RVInstructionNode>> {
    fn data(&self) -> Vec<ParserNodeDataWrapper> {
        self.iter().map(|x| x.data()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::RVStringParser;

    fn data(text: &str) -> Vec<ParserNodeDataWrapper> {
        let output = RVStringParser::parse_from_text(text);
        assert!(output.errors.is_empty(), "{text:?}: {:?}", output.errors);
        assert_eq!(output.nodes.len(), 1, "{text:?}");
        output.nodes.data()
    }

    #[test]
    fn same_instruction_has_equal_data() {
        for text in [
            "add a0, a1, a2",
            "addi a0, a1, 4",
            "jal t0, f",
            "jalr ra, t0, 0",
            "ecall",
            "beq a0, a1, f",
            "sw a0, 4(sp)",
            "lw a0, 4(sp)",
            "la a0, f",
            "csrrw a0, 0x300, a1",
            "csrrwi a0, 0x300, 1",
            "flw fa0, 4(sp)",
        ] {
            let first = data(&format!("{text}\n"));
            let second = data(&format!("\n    {text}\n"));
            assert_eq!(first, second, "{text}");
        }
    }

    #[test]
    fn different_operands_have_different_data() {
        for (first, second) in [
            ("add a0, a1, a2\n", "add a0, a2, a1\n"),
            ("add a0, a1, a2\n", "sub a0, a1, a2\n"),
            ("jal t0, f\n", "jal ra, f\n"),
            ("lw a0, 4(sp)\n", "sw a0, 4(sp)\n"),
            ("csrrwi a0, 0x300, 1\n", "csrrwi a0, 0x300, 2\n"),
            ("flw fa0, 4(sp)\n", "flw fa0, 8(sp)\n"),
        ] {
            assert_ne!(data(first), data(second), "{first:?} {second:?}");
        }
    }
}
