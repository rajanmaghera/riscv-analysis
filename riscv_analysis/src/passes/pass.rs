use super::{CfgError, DiagnosticManager};
use crate::parser::{ProgramEntryType, RVParserOutput};
use crate::{cfg::Cfg, parser::RVInstructionNode};

/// A pass that takes the analysis of a [`Cfg`] from one stage to the next.
pub trait GenerationPass {
    /// The stage that this pass needs.
    type Input;
    /// The stage that this pass produces.
    type Output;

    fn run(cfg: Self::Input) -> Result<Self::Output, Box<CfgError>>;
}

/// A pass that only checks that earlier generation passes built the CFG
/// properly.
///
/// A failure is a bug in this library, not in the analyzed program, so `run`
/// panics instead of returning an error.
pub trait AssertionPass {
    fn run(cfg: &Cfg);
}

pub trait LintPass {
    /// Run a single pass along a set of `ParserNode`s and return the errors.
    ///
    /// # Example
    ///
    /// ```
    /// use riscv_analysis::passes::{LintPass, LintError, DiagnosticManager};
    /// use riscv_analysis::parser::{RVInstructionNode, RVStringParser};
    /// use riscv_analysis::cfg::Cfg;
    ///
    /// struct MyPass;
    /// impl MyPass {
    ///     fn new() -> Self {
    ///         Self
    ///     }
    /// }
    /// impl LintPass for MyPass {
    ///    fn get_pass_name(&self) -> &'static str {
    ///       "my-pass"
    ///    }
    ///    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
    ///       for node in cfg.iter_source() {
    ///         errors.push(LintError::InvalidSegment(node.node()));
    ///      }
    ///   }
    /// }
    ///
    /// let parsed = RVStringParser::parse_from_text("addi x1 x0 0");
    /// let errors = MyPass::new().run_single_pass_along_nodes(&parsed.nodes);
    /// assert_eq!(errors.len(), 1);
    /// assert_eq!(errors.iter().next().unwrap().get_error_code(), "invalid-segment");
    /// ```
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager);

    fn get_pass_name(&self) -> &'static str;

    #[must_use]
    fn run_single_pass_along_nodes(&self, nodes: &[RVInstructionNode]) -> DiagnosticManager {
        let cfg = Cfg::new(
            RVParserOutput {
                nodes: nodes.into(),
                ..Default::default()
            },
            None,
            &None,
            &ProgramEntryType::FirstInstruction,
        )
        .unwrap();
        self.run_single_pass_along_cfg(&cfg)
    }

    #[must_use]
    fn run_single_pass_along_cfg(&self, cfg: &Cfg) -> DiagnosticManager {
        let mut errors = DiagnosticManager::new();
        self.run(cfg, &mut errors);
        errors
    }
}
