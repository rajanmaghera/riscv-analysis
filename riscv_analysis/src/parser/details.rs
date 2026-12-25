use std::collections::HashSet;

use super::{
    ArithType, BasicType, BranchType, CsrIType, CsrImm, CsrType, IArithType, Imm, JumpLinkRType,
    JumpLinkType, LabelStringToken, LoadType, Position, PseudoType, RVRegister, Range, RawToken,
    StoreType, With,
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
pub struct JumpLink {
    pub inst: With<JumpLinkType>,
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
