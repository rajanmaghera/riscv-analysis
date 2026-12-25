use std::collections::HashSet;
use std::rc::Rc;

use crate::{
    cfg::{Cfg, CfgNode, Function},
    parser::InstructionProperties,
    passes::{DiagnosticBuilder, DiagnosticLocation, DiagnosticManager, LintPass},
};

/// A lint to warn about jumps from outside a function to an instruction after
/// its first one.
///
/// Such a jump skips the start of the function, and the `ret` that ends it
/// uses whatever is in `ra`. Jumps to code that never returns, such as a
/// shared exit block, are accepted. So is a jump from another function to a
/// block after a `ret`, since that block may be a shared epilogue.
///
/// Jumps to the first instruction are left to `ControlFlowPass`, and a
/// function that contains the whole of another to `OverlappingFunctionPass`.
#[non_exhaustive]
pub struct JumpIntoFunctionPass;
impl JumpIntoFunctionPass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for JumpIntoFunctionPass {
    fn default() -> Self {
        Self::new()
    }
}

fn is_in(node: &CfgNode, function: &Rc<Function>) -> bool {
    node.functions().iter().any(|f| Rc::ptr_eq(f, function))
}

fn jumps_to(from: &CfgNode, target: &CfgNode) -> bool {
    from.jumps_to()
        .is_some_and(|label| target.labels().contains(&label))
}

fn reaches_return(cfg: &Cfg, node: &Rc<CfgNode>) -> bool {
    cfg.iter_breadth_first(node)
        .any(|node| node.is_function_return())
}

impl LintPass for JumpIntoFunctionPass {
    fn get_pass_name(&self) -> &'static str {
        "jump-into-function"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        let program_code: HashSet<_> = cfg
            .iter_source()
            .filter(|node| node.is_program_entry())
            .flat_map(|entry| cfg.iter_breadth_first(entry))
            .filter(|node| node.functions().is_empty())
            .collect();

        for (index, entry) in cfg.iter_source().enumerate() {
            let Some(function) = entry.is_function_entry_with_func() else {
                continue;
            };
            let body = cfg
                .iter_source()
                .skip(index + 1)
                .take_while(|node| !node.is_function_entry())
                .take_while(|node| {
                    is_in(node, &function)
                        || (node.functions().is_empty() && !program_code.contains(node))
                });

            let mut after_return = false;
            for target in body {
                let jumps = cfg.get_prevs(target).filter(|from| {
                    let outside = if from.functions().is_empty() {
                        program_code.contains(from)
                    } else {
                        !after_return
                            && !is_in(from, &function)
                            && from.functions().is_disjoint(&entry.functions())
                    };
                    outside && jumps_to(from, target) && reaches_return(cfg, target)
                });
                for jump in jumps {
                    errors.push(
                        DiagnosticBuilder::new(
                            "jump-into-function",
                            "Jump to the middle of a function",
                        )
                        .description(format!(
                            "This jumps past the start of function {} from outside it. \
                            The start of the function, which may set up its \
                            stack frame or save registers, does not run.",
                            function.name()
                        ))
                        .related(
                            format!("Function {} starts here", function.name()),
                            entry.as_raw_token(),
                        )
                        .is_warning_on(jump.as_ref()),
                    );
                }
                after_return |= target.is_function_return();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::Manager;

    fn gen_cfg(input: &str) -> Cfg {
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), 0);
        Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction).unwrap()
    }

    fn reported_jumps(input: &str) -> Vec<String> {
        let mut lines: Vec<_> = JumpIntoFunctionPass::new()
            .run_single_pass_along_cfg(&gen_cfg(input))
            .iter()
            .map(DiagnosticLocation::raw_text)
            .collect();
        lines.sort();
        lines
    }

    #[test]
    fn program_jumps_and_branches_into_function() {
        let input = "\
            main:                      \n\
                li     a0, 3           \n\
                jal    fn_a            \n\
                beqz   a0, base        \n\
                j      loop            \n\
            fn_a:                      \n\
                mv     t0, a0          \n\
            loop:                      \n\
                addi   t0, t0, -1      \n\
                bnez   t0, loop        \n\
                beqz   a0, base        \n\
                ret                    \n\
            base:                      \n\
                li     a0, 1           \n\
                ret                    \n";

        assert_eq!(reported_jumps(input), ["beqz   a0, base", "j      loop"]);
    }

    #[test]
    fn function_jumps_into_other_function() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                jal    fn_b            \n\
                li     a7, 10          \n\
                ecall                  \n\
            fn_a:                      \n\
                li     t0, 4           \n\
                j      loop            \n\
            fn_b:                      \n\
                li     t0, 8           \n\
            loop:                      \n\
                addi   t0, t0, -1      \n\
                bnez   t0, loop        \n\
                ret                    \n";

        assert_eq!(reported_jumps(input), ["j      loop"]);
    }

    #[test]
    fn shared_epilogue_is_accepted() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                jal    fn_b            \n\
                li     a7, 10          \n\
                ecall                  \n\
            fn_a:                      \n\
                beqz   a0, fail        \n\
                ret                    \n\
            fn_b:                      \n\
                bnez   a0, fail        \n\
                ret                    \n\
            fail:                      \n\
                li     a0, -1          \n\
                ret                    \n";

        assert_eq!(reported_jumps(input), [""; 0]);
    }

    #[test]
    fn shared_exit_is_accepted() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                beqz   a0, fatal       \n\
                li     a7, 10          \n\
                ecall                  \n\
            fn_a:                      \n\
                beqz   a0, fatal       \n\
                ret                    \n\
            fatal:                     \n\
                li     a7, 10          \n\
                ecall                  \n";

        assert_eq!(reported_jumps(input), [""; 0]);
    }

    #[test]
    fn function_jumping_to_program_code_is_not_entered_by_it() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                beqz   a0, done        \n\
                li     a0, 2           \n\
            done:                      \n\
                li     a7, 10          \n\
                ecall                  \n\
            fn_a:                      \n\
                beqz   a0, done        \n\
                ret                    \n";

        assert_eq!(reported_jumps(input), [""; 0]);
    }

    #[test]
    fn unreachable_jump_in_the_same_function_is_accepted() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                li     a7, 10          \n\
                ecall                  \n\
            fn_a:                      \n\
                li     t0, 4           \n\
            loop:                      \n\
                addi   t0, t0, -1      \n\
                bnez   t0, loop        \n\
                ret                    \n\
                j      loop            \n";

        assert_eq!(reported_jumps(input), [""; 0]);
    }

    #[test]
    fn overlapping_function_is_not_reported_again() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                jal    fn_b            \n\
                li     a7, 10          \n\
                ecall                  \n\
            fn_a:                      \n\
                beqz   a0, rest        \n\
            fn_b:                      \n\
                addi   a0, a0, 1       \n\
            rest:                      \n\
                addi   a0, a0, 2       \n\
                ret                    \n";

        assert_eq!(reported_jumps(input), [""; 0]);
    }

    #[test]
    fn jump_to_function_start_is_not_reported_here() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                j      fn_a            \n\
            fn_a:                      \n\
                addi   a0, a0, 1       \n\
                ret                    \n";

        assert_eq!(reported_jumps(input), [""; 0]);
    }

    #[test]
    fn interleaved_function_is_accepted() {
        let input = "\
            main:                      \n\
                jal    fn_a            \n\
                jal    fn_b            \n\
                li     a7, 10          \n\
                ecall                  \n\
            fn_a:                      \n\
                addi   a0, a0, 1       \n\
                j      fn_a_rest       \n\
            fn_b:                      \n\
                addi   a0, a0, 2       \n\
                ret                    \n\
            fn_a_rest:                 \n\
                addi   a0, a0, 3       \n\
                ret                    \n";

        assert_eq!(reported_jumps(input), [""; 0]);
    }
}
