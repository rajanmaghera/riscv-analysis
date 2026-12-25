use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, Segment};
use crate::lints::StackPass;
use crate::parser::MemoryAccess;
use crate::passes::{DiagnosticBuilder, DiagnosticCertainty, DiagnosticManager, LintPass};

/// Check that stack loads and stores are aligned to their access width.
///
/// An access is only reported when its offset from sp's value at the start of
/// the function is known. That starting value is taken to be a multiple of
/// [`StackPass::DEFAULT_ALIGNMENT`], so a wider access is only checked
/// against that alignment.
#[non_exhaustive]
pub struct MisalignedStackAccessPass;
impl MisalignedStackAccessPass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for MisalignedStackAccessPass {
    fn default() -> Self {
        Self::new()
    }
}

impl LintPass for MisalignedStackAccessPass {
    fn get_pass_name(&self) -> &'static str {
        "misaligned-stack-access"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for node in cfg.iter_source() {
            if node.segment() != Segment::Text {
                continue;
            }
            let Some(MemoryAccess {
                base,
                imm: Some(imm),
                width,
            }) = node.node().store_access().or(node.node().load_access())
            else {
                continue;
            };
            let Value::InitialStackPointer(x) = node.real_val_in().get(&Location::Register(base))
            else {
                continue;
            };
            let offset = x.wrapping_add(imm);
            if offset % width.min(StackPass::DEFAULT_ALIGNMENT) == 0 {
                continue;
            }
            errors.push(
                DiagnosticBuilder::new("misaligned-stack-access", "Stack access is misaligned")
                    .description(format!(
                        "This accesses {width} bytes at offset {offset} from sp's value at the \
                         start of the function, which is not aligned to the size of the access."
                    ))
                    .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                    .is_warning_on(node.as_ref()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::Manager;

    fn misaligned_lines(body: &str) -> Vec<usize> {
        let input = format!("main:\njal f\nli a7, 10\necall\nf:\n{body}\nret\n");
        let parser_output = RVStringParser::parse_from_text(&input);
        assert!(
            parser_output.errors.is_empty(),
            "{:?}",
            parser_output.errors
        );
        let cfg = Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction)
            .unwrap();
        let mut errors = DiagnosticManager::new();
        MisalignedStackAccessPass::new().run(&cfg, &mut errors);
        errors
            .iter()
            .map(|e| e.range().start().zero_idx_line() - 5)
            .collect()
    }

    #[test]
    fn reports_loads_and_stores_off_their_width() {
        let lines = misaligned_lines(
            "addi sp, sp, -16\nsw a0, 2(sp)\nlw t0, 2(sp)\nsh a0, 5(sp)\nlhu t0, 5(sp)\naddi sp, sp, 16",
        );
        assert_eq!(lines, vec![1, 2, 3, 4]);
    }

    #[test]
    fn allows_aligned_and_narrow_accesses() {
        let lines = misaligned_lines(
            "addi sp, sp, -16\nsw a0, 4(sp)\nsh a0, 2(sp)\nsb a0, 1(sp)\nlb t0, 1(sp)\nfsd fa0, 4(sp)\naddi sp, sp, 16",
        );
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn uses_the_full_address_not_the_immediate() {
        let lines = misaligned_lines(
            "addi sp, sp, -18\nsw a0, 2(sp)\nsw a0, 4(sp)\naddi t0, sp, 1\nsw a0, 1(t0)\nsw a0, 4(t0)\naddi sp, sp, 18",
        );
        assert_eq!(lines, vec![2, 5]);
    }

    #[test]
    fn ignores_addresses_that_are_not_known() {
        let lines = misaligned_lines("lw t0, 2(a0)\nadd t1, sp, a1\nlw t0, 2(t1)");
        assert!(lines.is_empty(), "{lines:?}");
    }
}
