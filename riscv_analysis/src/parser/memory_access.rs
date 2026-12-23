use super::{FloatKind, LoadType, RVInstructionNode, RVRegister, StoreType};

/// The bytes a load or store accesses: `width` bytes at `imm` from `base`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryAccess {
    pub base: RVRegister,
    pub imm: Option<i32>,
    pub width: i32,
}

impl RVInstructionNode {
    #[must_use]
    pub fn store_access(&self) -> Option<MemoryAccess> {
        match self {
            RVInstructionNode::Store(store) => Some(MemoryAccess {
                base: *store.rs1.get(),
                imm: store.imm.value(),
                width: match store.inst.get() {
                    StoreType::Sb => 1,
                    StoreType::Sh => 2,
                    StoreType::Sw => 4,
                },
            }),
            RVInstructionNode::Float(float) if float.kind == FloatKind::Store => {
                Self::float_access(float)
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn load_access(&self) -> Option<MemoryAccess> {
        match self {
            RVInstructionNode::Load(load) => Some(MemoryAccess {
                base: *load.rs1.get(),
                imm: load.imm.value(),
                width: match load.inst.get() {
                    LoadType::Lb | LoadType::Lbu => 1,
                    LoadType::Lh | LoadType::Lhu => 2,
                    LoadType::Lw | LoadType::Lwu => 4,
                },
            }),
            RVInstructionNode::Float(float) if float.kind == FloatKind::Load => {
                Self::float_access(float)
            }
            _ => None,
        }
    }

    fn float_access(float: &super::Float) -> Option<MemoryAccess> {
        match (&float.rs1, &float.imm) {
            (Some(rs1), Some(imm)) => Some(MemoryAccess {
                base: *rs1.get(),
                imm: imm.value(),
                width: float.width,
            }),
            _ => None,
        }
    }
}
