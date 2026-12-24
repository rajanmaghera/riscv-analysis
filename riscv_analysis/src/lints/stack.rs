use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, Segment};
use crate::parser::{InstructionProperties, RVRegister};
use crate::passes::{DiagnosticBuilder, DiagnosticCertainty, DiagnosticManager, LintPass};

/// Checks sp at every call: it must not be above its value on entry, and
/// must have moved by a multiple of the alignment.
#[non_exhaustive]
pub struct StackPass {
    /// The alignment, in bytes, that sp must have at a call.
    alignment: i32,
}
impl StackPass {
    /// The default alignment of sp at a call, in bytes.
    pub const DEFAULT_ALIGNMENT: i32 = 4;

    #[must_use]
    pub fn new() -> Self {
        Self::with_alignment(Self::DEFAULT_ALIGNMENT)
    }

    /// Check sp at calls against `alignment` bytes instead of the default.
    /// The RISC-V psABI requires 16.
    ///
    /// # Panics
    ///
    /// Panics if `alignment` is not positive.
    #[must_use]
    pub fn with_alignment(alignment: i32) -> Self {
        assert!(alignment > 0, "stack alignment must be positive");
        Self { alignment }
    }

    fn is_aligned(&self, offset: i32) -> bool {
        offset
            .unsigned_abs()
            .is_multiple_of(self.alignment.unsigned_abs())
    }
}

impl Default for StackPass {
    fn default() -> Self {
        Self::new()
    }
}

impl LintPass for StackPass {
    fn get_pass_name(&self) -> &'static str {
        "stack"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for node in cfg.iter_source() {
            if node.segment() != Segment::Text {
                continue;
            }
            if node.is_call() {
                match node
                    .real_val_in()
                    .get(&Location::Register(RVRegister::stack_pointer()))
                {
                    Value::InitialStackPointer(offset)
                        if self.is_aligned(offset) && offset <= 0 => {}
                    Value::InitialStackPointer(offset) if offset > 0 => {
                        errors.push(
                            DiagnosticBuilder::new(
                                "caller-stack-frame-corruption",
                                "Caller stack frame will be corrupted",
                            )
                            .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                            .is_error_on(node.as_ref()),
                        );
                    }
                    Value::InitialStackPointer(offset) if !self.is_aligned(offset) => errors.push(
                        DiagnosticBuilder::new(
                            "stack-pointer-misalignment",
                            "Stack pointer is misaligned",
                        )
                        .description(format!(
                            "sp must move in multiples of {} bytes before a call, \
                             but it has moved by {offset} bytes",
                            self.alignment
                        ))
                        .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                        .is_error_on(node.as_ref()),
                    ),
                    Value::Unknown => errors.push(
                        DiagnosticBuilder::new(
                            "stack-pointer-maybe-invalid",
                            "Stack pointer may be incorrect",
                        )
                        .with_certainty(DiagnosticCertainty::MightBeTrue)
                        .is_warning_on(node.as_ref()),
                    ),
                    x => errors.push(
                        DiagnosticBuilder::new("stack-pointer-invalid", "Stack pointer is invalid")
                            .description(format!(
                                "The stack pointer should be sp - x, but it is {x}"
                            ))
                            .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                            .is_error_on(node.as_ref()),
                    ),
                }
            }
        }
    }
}
