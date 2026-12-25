use std::rc::Rc;

use crate::{
    cfg::{Cfg, CfgNode, RegisterSet},
    parser::{HasRegisterSets, InstructionProperties, RVRegister},
    passes::{DiagnosticManager, LintError, LintPass},
};

// TODO deprecate
/// Reports registers read before they are written: at the start of a
/// function, those that are not its arguments or callee-saved registers, and
/// at the start of the program, those not set up before it starts.
#[non_exhaustive]
pub struct GarbageInputValuePass;
impl GarbageInputValuePass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }

    /// Report the first read of each register in `garbage` after `node`.
    ///
    /// A read that only spills a callee-saved or argument register to the
    /// stack is not reported. Compiled code saves registers it does not
    /// know the value of (callee-saved registers in `main`, unused
    /// argument registers in variadic functions), and the spill alone does
    /// not use the value.
    fn report_garbage_reads(
        cfg: &Cfg,
        node: &Rc<CfgNode>,
        garbage: RegisterSet,
        errors: &mut DiagnosticManager,
    ) {
        let spillable = RVRegister::callee_saved_set() | RVRegister::argument_set();
        for reg in &garbage {
            for (user, range) in cfg.first_usages_from(node, reg) {
                if let Some((src, (base, _))) = user.stores_to_memory() {
                    if src == reg && spillable.contains(&src) && base == RVRegister::stack_pointer()
                    {
                        continue;
                    }
                }
                errors.push(LintError::InvalidUseBeforeAssignment(range));
            }
        }
    }
}

impl Default for GarbageInputValuePass {
    fn default() -> Self {
        Self::new()
    }
}

impl LintPass for GarbageInputValuePass {
    fn get_pass_name(&self) -> &'static str {
        "garbage-input-value"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for node in cfg.iter_source() {
            let function = node.is_function_entry_with_func();
            let stated = function
                .as_ref()
                .and_then(|function| cfg.stated_arguments(function));
            if node.is_program_entry() && stated.is_none() {
                // sp, gp and ra are set up before the program starts.
                let garbage = node.live_in()
                    - RVRegister::program_args_set()
                    - RVRegister::sp_ra_set()
                    - RegisterSet::from_register(RVRegister::X3);
                Self::report_garbage_reads(cfg, node, garbage, errors);
            } else if let Some(function) = function {
                let args = stated.unwrap_or_else(|| function.arguments());
                let garbage = node.live_in() - args - RVRegister::callee_saved_set();
                Self::report_garbage_reads(cfg, node, garbage, errors);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::DiagnosticLocation;
    use crate::passes::Manager;

    fn run_pass(input: &str) -> DiagnosticManager {
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), 0);
        let cfg = Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction)
            .unwrap();
        GarbageInputValuePass::new().run_single_pass_along_cfg(&cfg)
    }

    #[test]
    fn stated_arguments_apply_to_the_first_function() {
        let complete = "\
            # @signature a0,a1,a2:a0   \n\
            sum:                       \n\
                add    a0, a0, a1      \n\
                add    a0, a0, a2      \n\
                ret                    \n";
        assert_eq!(run_pass(complete).len(), 0);
        let incomplete = "\
            # @signature a0:a0         \n\
            sum:                       \n\
                add    a0, a0, a1      \n\
                ret                    \n";
        assert_eq!(run_pass(incomplete).len(), 1);
    }

    #[test]
    fn compiled_main_prologue_is_not_a_use() {
        // A compiled `main` saves ra and s0 before it knows their values.
        let input = "\
            main:                      \n\
                addi   sp, sp, -16     \n\
                sw     ra, 12(sp)      \n\
                sw     s0, 8(sp)       \n\
                addi   s0, sp, 16      \n\
                li     a0, 0           \n\
                lw     s0, 8(sp)       \n\
                lw     ra, 12(sp)      \n\
                addi   sp, sp, 16      \n\
                ret                    \n";
        let lints = run_pass(input);
        assert_eq!(lints.len(), 0);
    }

    #[test]
    fn spilling_an_unset_argument_is_not_a_use() {
        let input = "\
            main:                      \n\
                li     a0, 1           \n\
                jal    fn_a            \n\
                addi   a7, zero, 10    \n\
                ecall                  \n\
            fn_a:                      \n\
                addi   sp, sp, -16     \n\
                sw     a1, 4(sp)       \n\
                addi   a0, a0, 1       \n\
                addi   sp, sp, 16      \n\
                ret                    \n";
        let lints = run_pass(input);
        assert_eq!(lints.len(), 0);
    }

    #[test]
    fn reading_an_unset_register_is_reported_on_every_path() {
        let input = "\
            main:                      \n\
                beqz   a0, other       \n\
                sw     t0, 0(sp)       \n\
                j      end             \n\
            other:                     \n\
                sw     t0, 4(sp)       \n\
            end:                       \n\
                addi   a7, zero, 10    \n\
                ecall                  \n";
        let lints = run_pass(input);
        let reported_lines: Vec<_> = lints
            .iter()
            .map(|lint| lint.range().start().zero_idx_line())
            .collect();
        assert_eq!(reported_lines, [2, 5]);
    }

    #[test]
    fn reading_an_unset_register_is_still_reported() {
        let input = "\
            main:                      \n\
                addi   a0, s1, 1       \n\
                sw     t0, 0(sp)       \n\
                addi   a7, zero, 10    \n\
                ecall                  \n";
        let lints = run_pass(input);
        let codes: Vec<_> = lints.iter().map(DiagnosticLocation::raw_text).collect();
        assert_eq!(lints.len(), 2, "{codes:?}");
    }
}
