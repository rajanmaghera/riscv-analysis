use std::collections::HashSet;
use std::fmt::Display;

use super::{
    ArithType, BasicType, BranchType, CsrIType, CsrImm, CsrType, DirectiveToken, IArithType,
    IgnoreType, Imm, JumpLinkRType, JumpLinkType, LabelStringToken, LoadType, Position, PseudoType,
    RVRegister, Range, RawToken, StoreType, With,
};
use crate::cfg::Segment;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Generate an empty token for testing purposes
///
/// This is ONLY to be used for testing. We should
/// NEVER generate empty tokens. Tokens should always
/// be valid.
pub(super) fn empty_token() -> RawToken {
    RawToken::new(
        "\n",
        Range::new(Position::new(0, 0, 0), Position::new(0, 1, 1)),
        Uuid::default(),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Arith {
    pub inst: With<ArithType>,
    pub rd: With<RVRegister>,
    pub rs1: With<RVRegister>,
    pub rs2: With<RVRegister>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IArith {
    pub inst: With<IArithType>,
    pub rd: With<RVRegister>,
    pub rs1: With<RVRegister>,
    pub imm: With<Imm>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Label {
    pub name: LabelStringToken,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JumpLink {
    pub inst: With<JumpLinkType>,
    pub rd: With<RVRegister>,
    pub name: LabelStringToken,
    /// A `jal ra` back into the function it is in (for example a loop written
    /// `jal loop`). It still writes ra, but it is a jump: its target is not a
    /// function and it does not fall through. Set by the CFG builder.
    #[serde(default)]
    pub as_jump: bool,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JumpLinkR {
    pub inst: With<JumpLinkRType>,
    pub rd: With<RVRegister>,
    pub rs1: With<RVRegister>,
    pub imm: With<Imm>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Basic {
    pub inst: With<BasicType>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Branch {
    pub inst: With<BranchType>,
    pub rs1: With<RVRegister>,
    pub rs2: With<RVRegister>,
    pub name: LabelStringToken,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Load {
    pub inst: With<LoadType>,
    pub rd: With<RVRegister>,
    pub rs1: With<RVRegister>,
    pub imm: With<Imm>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Store {
    pub inst: With<StoreType>,
    pub rs1: With<RVRegister>,
    pub rs2: With<RVRegister>,
    pub imm: With<Imm>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, PartialEq, Eq, Copy, Serialize, Deserialize)]
pub enum DataType {
    Byte,
    Half,
    Word,
    Double,
    Dword,
    Float,
}

impl Display for DataType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DataType::Byte => write!(f, "byte"),
            DataType::Half => write!(f, "half"),
            DataType::Word => write!(f, "word"),
            DataType::Double => write!(f, "double"),
            DataType::Dword => write!(f, "dword"),
            DataType::Float => write!(f, "float"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DirectiveType {
    Include(With<String>),
    Align(With<Imm>),
    Ascii { text: With<String>, null_term: bool },
    DataSection,
    TextSection,
    Data(DataType, Vec<With<Imm>>),
    Space(With<Imm>),
    Global(LabelStringToken),
    Other,
}

impl Display for DirectiveType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DirectiveType::Other => write!(f, "directive"),
            DirectiveType::Global(s) => write!(f, "global {s}"),
            DirectiveType::Include(s) => write!(f, "include {s}"),
            DirectiveType::Align(i) => write!(f, "align {}", i.get()),
            DirectiveType::Ascii { text, .. } => {
                write!(f, "ascii \"{text}\"")
            }
            DirectiveType::DataSection => write!(f, ".data"),
            DirectiveType::TextSection => write!(f, ".text"),
            DirectiveType::Data(dt, data) => {
                write!(f, "{dt} ")?;
                for d in data {
                    write!(f, "{}, ", d.get())?;
                }
                Ok(())
            }
            DirectiveType::Space(i) => write!(f, "space {}", i.get()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Directive {
    pub dir_token: With<DirectiveToken>,
    pub dir: DirectiveType,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Csr {
    pub inst: With<CsrType>,
    pub rd: With<RVRegister>,
    pub csr: With<CsrImm>,
    pub rs1: With<RVRegister>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CsrI {
    pub inst: With<CsrIType>,
    pub rd: With<RVRegister>,
    pub csr: With<CsrImm>,
    pub imm: With<Imm>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ignore {
    pub inst: With<IgnoreType>,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadAddr {
    pub inst: With<PseudoType>,
    pub rd: With<RVRegister>,
    pub name: LabelStringToken,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FuncEntry {
    #[serde(skip)]
    pub file: Uuid,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    #[serde(skip)]
    pub is_interrupt_handler: bool,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgramEntry {
    #[serde(skip)]
    pub file: Uuid,
    #[serde(skip)]
    pub key: Uuid,
    #[serde(skip, default = "empty_token")]
    pub token: RawToken,
    pub segment: Segment,
    pub labels: HashSet<LabelStringToken>,
}
