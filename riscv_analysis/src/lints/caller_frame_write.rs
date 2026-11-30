use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, Segment};
use crate::parser::{FloatKind, RVInstructionNode, StoreType};
use crate::passes::{DiagnosticBuilder, DiagnosticCertainty, DiagnosticManager, LintPass};

/// Check that a function never stores into its caller's stack frame.
///
/// Memory at or above a function's entry sp belongs to its caller. Under the
/// calling convention a call preserves that memory, and the rest of the
/// analysis relies on that assumption, so a store there is reported where it
/// happens.
#[non_exhaustive]
pub struct CallerFrameWritePass;
impl CallerFrameWritePass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for CallerFrameWritePass {
    fn default() -> Self {
        Self::new()
    }
}

impl LintPass for CallerFrameWritePass {
    fn get_pass_name(&self) -> &'static str {
        "caller-frame-write"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for node in cfg.iter_source() {
            if node.segment() != Segment::Text || node.functions().is_empty() {
                continue;
            }
            // (base register, immediate, width in bytes) of a store
            let store = match node.node() {
                RVInstructionNode::Store(store) => {
                    let width = match store.inst.get() {
                        StoreType::Sb => 1,
                        StoreType::Sh => 2,
                        StoreType::Sw => 4,
                    };
                    Some((*store.rs1.get(), store.imm.value(), width))
                }
                RVInstructionNode::Float(float) if float.kind == FloatKind::Store => {
                    match (&float.rs1, &float.imm) {
                        (Some(rs1), Some(imm)) => Some((*rs1.get(), imm.value(), float.width)),
                        _ => None,
                    }
                }
                _ => None,
            };
            let Some((base, Some(imm), width)) = store else {
                continue;
            };
            let x = match node.real_val_in().get(&Location::Register(base)) {
                Value::InitialStackPointer(x) => x,
                // The address may be built from sp, but its offset is not known (sp
                // was lost, or a stack address was combined with an unknown value):
                // the store may land in the caller's frame.
                Value::Unknown => {
                    errors.push(
                        DiagnosticBuilder::new(
                            "caller-frame-maybe-write",
                            "Store may write into the caller's stack frame",
                        )
                        .description(
                            "This store's address may be derived from sp, but its offset from \
                             sp's value at the start of the function is not known, so it may \
                             write into the caller's stack frame."
                                .to_string(),
                        )
                        .with_certainty(DiagnosticCertainty::MightBeTrue)
                        .is_warning_on(node.as_ref()),
                    );
                    continue;
                }
                _ => continue,
            };
            let offset = x + imm;
            // The bytes written are offset..offset + width, relative to the
            // function's entry sp. Any byte at or above 0 is the caller's.
            if offset + width > 0 {
                errors.push(
                    DiagnosticBuilder::new(
                        "caller-frame-write",
                        "Write into the caller's stack frame",
                    )
                    .description(format!(
                        "This store writes at offset {offset} from sp's value at the start of \
                         the function, which is in the caller's stack frame. Allocate a frame \
                         first, for example with addi sp, sp, -16."
                    ))
                    .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                    .is_error_on(node.as_ref()),
                );
            }
        }
    }
}
