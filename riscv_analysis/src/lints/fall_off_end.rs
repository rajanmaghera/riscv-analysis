use std::rc::Rc;

use crate::{
    cfg::{Cfg, CfgNode, Segment},
    parser::{BasicType, InstructionProperties, RVInstructionNode, RVRegister},
    passes::{DiagnosticManager, LintError, LintPass},
};

/// Reports a program or function that can run past its last instruction.
///
/// Whatever is in memory after the last instruction is then executed. The code
/// should instead end in a return, a jump, a program exit or an `ebreak`.
///
/// Nothing is reported if a statement after the last instruction failed to
/// parse, since it may be an instruction that ends the code, such as `mret`.
#[non_exhaustive]
pub struct FallOffEndPass;
impl FallOffEndPass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for FallOffEndPass {
    fn default() -> Self {
        Self::new()
    }
}

fn is_reachable(cfg: &Cfg, node: &Rc<CfgNode>) -> bool {
    cfg.iter_source()
        .filter(|entry| entry.is_any_entry())
        .any(|entry| cfg.iter_breadth_first(entry).any(|n| Rc::ptr_eq(n, node)))
}

/// Whether execution can continue after `node`.
///
/// An ecall with an unknown call number is left to the `ecall` pass. A call to
/// an external function may never return, so it does not count.
fn can_continue(cfg: &Cfg, node: &CfgNode) -> bool {
    if node.is_ecall() {
        return node.known_ecall().is_some() && !node.is_program_exit();
    }
    if let Some(name) = node.calls_to() {
        return cfg
            .get_function(&name)
            .is_some_and(|callee| !callee.exits().is_empty());
    }
    let jumps_to_ra =
        matches!(node.node(), RVInstructionNode::JumpLinkR(x) if x.rs1 == RVRegister::X1);
    let is_ebreak =
        matches!(node.node(), RVInstructionNode::Basic(x) if x.inst == BasicType::Ebreak);
    node.falls_through() && !is_ebreak && !jumps_to_ra
}

impl LintPass for FallOffEndPass {
    fn get_pass_name(&self) -> &'static str {
        "fall-off-end"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        if cfg.ends_with_unparsed() {
            return;
        }
        let last = cfg
            .iter_source()
            .rev()
            .find(|node| node.is_instruction() && node.segment() == Segment::Text);
        if let Some(node) = last {
            if can_continue(cfg, node) && is_reachable(cfg, node) {
                errors.push(LintError::FallOffEnd(node.node()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::Manager;

    const NOTHING: [&str; 0] = [];

    fn reported(input: &str) -> Vec<String> {
        reported_with_errors(input, 0)
    }

    fn reported_with_errors(input: &str, parse_errors: usize) -> Vec<String> {
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), parse_errors);
        let cfg = Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction)
            .unwrap();
        FallOffEndPass::new()
            .run_single_pass_along_cfg(&cfg)
            .iter()
            .map(|lint| {
                assert_eq!(lint.get_error_code(), "fall-off-end");
                lint.raw_text()
            })
            .collect()
    }

    #[test]
    fn program_without_exit() {
        assert_eq!(
            reported("main:\nli a0, 1\naddi a0, a0, 2\n"),
            ["addi a0, a0, 2"]
        );
    }

    #[test]
    fn function_without_return() {
        let input = "main:\njal f\nli a7, 10\necall\nf:\naddi a0, a0, 1\n";
        assert_eq!(reported(input), ["addi a0, a0, 1"]);
    }

    #[test]
    fn last_branch_can_be_not_taken() {
        let input = "main:\nli a0, 5\nloop:\naddi a0, a0, -1\nbnez a0, loop\n";
        assert_eq!(reported(input), ["bnez a0, loop"]);
    }

    #[test]
    fn last_ecall_does_not_exit() {
        let input = "main:\nli a0, 5\nli a7, 1\necall\n";
        assert_eq!(reported(input), ["ecall"]);
    }

    #[test]
    fn last_call_returns() {
        let input = "j main\nf:\nret\nmain:\njal f\n";
        assert_eq!(reported(input), ["jal f"]);
    }

    #[test]
    fn data_after_the_code_is_not_an_instruction() {
        let input = "main:\nli a0, 5\n.data\nx: .word 1\n";
        assert_eq!(reported(input), ["li a0, 5"]);
    }

    #[test]
    fn last_call_never_returns() {
        let input = "j main\nquit:\nli a7, 10\necall\nmain:\njal quit\n";
        assert_eq!(reported(input), NOTHING);
    }

    #[test]
    fn last_jump_goes_to_a_function() {
        for input in [
            "main:\njal f\nli a7, 10\necall\nf:\nbeqz a0, done\nj step\ndone:\nret\nstep:\naddi a0, a0, -1\nj f\n",
            "main:\njal f\njal g\nli a7, 10\necall\nf:\nli a0, 1\nret\ng:\nli a0, 2\nj f\n",
        ] {
            assert_eq!(reported(input), NOTHING, "{input}");
        }
    }

    #[test]
    fn last_jalr_goes_back_to_the_caller() {
        let input = "main:\njal f\nli a7, 10\necall\nf:\naddi a0, a0, 1\njalr ra\n";
        assert_eq!(reported(input), NOTHING);
    }

    #[test]
    fn code_that_ends_properly() {
        for input in [
            "main:\nli a7, 10\necall\n",
            "main:\nli a0, 1\nli a7, 93\necall\n",
            "main:\nli a0, 1\nret\n",
            "main:\nli a0, 1\njr t0\n",
            "main:\nj main\n",
            "main:\nbeq x0, x0, main\n",
            "main:\nli a0, 1\nebreak\n",
        ] {
            assert_eq!(reported(input), NOTHING, "{input}");
        }
    }

    #[test]
    fn unparsed_statement_after_the_code_may_end_it() {
        for input in [
            "main:\nli sp, 0x7ffffff0\njal f\nli a7, 10\necall\nf:\nli a0, 1\nmret\n",
            "main:\nli a0, 1\n.align 2\nmret\n",
        ] {
            assert_eq!(reported_with_errors(input, 1), NOTHING, "{input}");
        }
    }

    #[test]
    fn unparsed_statement_elsewhere_does_not_end_the_code() {
        for input in ["main:\nmret\nli a0, 1\n", "main:\nli a0, 1\n.data\nmret\n"] {
            assert_eq!(reported_with_errors(input, 1), ["li a0, 1"], "{input}");
        }
    }

    #[test]
    fn unknown_ecall_is_left_to_the_ecall_pass() {
        assert_eq!(reported("main:\nlw a7, 0(sp)\necall\n"), NOTHING);
    }

    #[test]
    fn unreachable_end_is_not_reported() {
        assert_eq!(
            reported("main:\nli a7, 10\necall\naddi a0, a0, 1\n"),
            NOTHING
        );
    }
}
