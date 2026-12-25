use super::{CfgError, DiagnosticManager, GenerationPass, LintPass};
use crate::cfg::RegisterSet;
use crate::parser::{LabelString, ProgramEntryType, RVParserOutput, With};
use crate::{
    analysis::{AvailableValuePass, LivenessPass},
    cfg::Cfg,
    gen::{FunctionMarkupPass, NodeDirectionPass},
    lints::{
        AnalysisLimitPass, CalleeSavedRegisterPass, CallerFrameWritePass, ControlFlowPass,
        DeadValuePass, EcallPass, FallOffEndPass, GarbageInputValuePass, InstructionInTextPass,
        JumpIntoFunctionPass, JumpToDataPass, MisalignedStackAccessPass, OverlappingFunctionPass,
        OverwrittenStackStorePass, SaveToZeroPass, StackBelowSpPass, StackPass,
    },
};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Wall time of each analysis phase, in the order the phases ran.
///
/// A disabled `PhaseTimings` (the default) runs the phases without reading the clock, so it
/// also works where there is no clock, such as `wasm32-unknown-unknown` (the LSP), where
/// `Instant::now` panics.
#[derive(Clone, Debug, Default)]
pub struct PhaseTimings {
    enabled: bool,
    pub phases: Vec<(&'static str, Duration)>,
}

impl PhaseTimings {
    /// Timings that read the clock and record each phase.
    #[must_use]
    pub fn enabled() -> Self {
        Self {
            enabled: true,
            phases: Vec::new(),
        }
    }

    /// Run `f` and, if enabled, record its wall time as phase `name`.
    pub fn time<R>(&mut self, name: &'static str, f: impl FnOnce() -> R) -> R {
        if !self.enabled {
            return f();
        }
        let start = Instant::now();
        let result = f();
        self.phases.push((name, start.elapsed()));
        result
    }
}

#[derive(Default)]
pub struct DebugInfo {
    pub output: bool,
    pub yaml: bool,
}

pub struct Manager {
    passes: HashMap<&'static str, LintPassWrapper>,
}

struct LintPassWrapper {
    pass: Box<dyn LintPass>,
    enabled: bool,
}

impl Default for Manager {
    fn default() -> Self {
        Self::new()
    }
}

impl Manager {
    #[must_use]
    pub fn new() -> Self {
        Self {
            passes: HashMap::new(),
        }
    }

    pub fn gen_full_cfg(
        parser_output: &RVParserOutput,
        external_functions: Option<HashSet<(With<LabelString>, RegisterSet, RegisterSet)>>,
        program_entry: &ProgramEntryType,
    ) -> Result<Cfg, Box<CfgError>> {
        Self::gen_full_cfg_timed(
            parser_output,
            external_functions,
            program_entry,
            &mut PhaseTimings::default(),
        )
    }

    /// `gen_full_cfg`, recording the wall time of each phase in `timings`: building the
    /// CFG (`cfg`), finding functions (`functions`), value analysis (`values`) and liveness
    /// (`liveness`). Value analysis also re-runs function markup when it finds new edges.
    pub fn gen_full_cfg_timed(
        parser_output: &RVParserOutput,
        external_functions: Option<HashSet<(With<LabelString>, RegisterSet, RegisterSet)>>,
        program_entry: &ProgramEntryType,
        timings: &mut PhaseTimings,
    ) -> Result<Cfg, Box<CfgError>> {
        let predefined = parser_output.extra_labels.clone();
        let mut cfg = timings.time("cfg", || -> Result<Cfg, Box<CfgError>> {
            let mut cfg = Cfg::new(
                parser_output.clone(),
                Some(&predefined),
                &external_functions,
                program_entry,
            )?;
            NodeDirectionPass::run(&mut cfg)?;
            Ok(cfg)
        })?;
        timings.time("functions", || FunctionMarkupPass::run(&mut cfg))?;
        timings.time("values", || -> Result<(), Box<CfgError>> {
            AvailableValuePass::run(&mut cfg)?;
            FunctionMarkupPass::update_exits(&cfg);
            Ok(())
        })?;
        timings.time("liveness", || {
            LivenessPass::inject_return_registers_into_function(
                &mut cfg,
                external_functions
                    .into_iter()
                    .flat_map(std::iter::IntoIterator::into_iter),
            );
            LivenessPass::run(&mut cfg)
        })?;
        Ok(cfg)
    }

    /// Register many passes with the pass manager.
    pub fn register_passes(&mut self, passes: impl IntoIterator<Item = Box<dyn LintPass>>) {
        self.passes.extend(passes.into_iter().map(|x| {
            (
                x.get_pass_name(),
                LintPassWrapper {
                    pass: x,
                    enabled: false,
                },
            )
        }));
    }

    /// Register a pass with the pass manager.
    pub fn register_pass(&mut self, pass: Box<dyn LintPass>) {
        self.register_passes([pass]);
    }

    /// Register all built in passes.
    pub fn register_and_enable_built_in_passes(&mut self) {
        let diags: [Box<dyn LintPass>; 17] = [
            Box::new(SaveToZeroPass::new()),
            Box::new(DeadValuePass::new()),
            Box::new(InstructionInTextPass::new()),
            Box::new(EcallPass::new()),
            Box::new(ControlFlowPass::new()),
            Box::new(FallOffEndPass::new()),
            Box::new(JumpToDataPass::new()),
            Box::new(JumpIntoFunctionPass::new()),
            Box::new(GarbageInputValuePass::new()),
            Box::new(StackPass::new()),
            Box::new(AnalysisLimitPass::new()),
            Box::new(CallerFrameWritePass::new()),
            Box::new(MisalignedStackAccessPass::new()),
            Box::new(OverwrittenStackStorePass::new()),
            Box::new(StackBelowSpPass::new()),
            Box::new(CalleeSavedRegisterPass::new()),
            Box::new(OverlappingFunctionPass::new()),
        ];
        let keys = diags
            .iter()
            .map(|x| x.get_pass_name())
            .collect::<Vec<&'static str>>();
        self.register_passes(diags);
        for key in &keys {
            self.enable_pass(key);
        }
    }

    /// Enable a pass.
    ///
    /// Function returns true if the pass name exists, false
    /// otherwise.
    pub fn enable_pass(&mut self, pass_name: &'static str) -> bool {
        if let Some(pass) = self.passes.get_mut(pass_name) {
            pass.enabled = true;
            true
        } else {
            false
        }
    }

    /// Disable a pass.
    ///
    /// Function returns true if the pass name exists, false
    /// otherwise.
    pub fn disable_pass(&mut self, pass_name: &'static str) -> bool {
        if let Some(pass) = self.passes.get_mut(pass_name) {
            pass.enabled = false;
            true
        } else {
            false
        }
    }

    /// Run lint passes and generate diagnostics.
    pub fn run_diagnostics(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for diag in self.passes.values().filter(|p| p.enabled) {
            diag.pass.run(cfg, errors);
        }
    }

    pub fn run(
        parser_output: &RVParserOutput,
        program_entry: &ProgramEntryType,
    ) -> Result<DiagnosticManager, Box<CfgError>> {
        let mut errors = DiagnosticManager::new();
        let cfg = Self::gen_full_cfg(parser_output, None, program_entry)?;
        let mut manager = Self::new();
        manager.register_and_enable_built_in_passes();
        manager.run_diagnostics(&cfg, &mut errors);
        Ok(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::RVStringParser;

    #[test]
    fn run_reports_lint_diagnostics() {
        let input = "\
            main:                      \n\
                jal    f               \n\
                addi   a7, zero, 10    \n\
                ecall                  \n\
            f:                         \n\
                li     s0, 1           \n\
                ret                    \n";
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), 0);
        let errors = Manager::run(&parser_output, &ProgramEntryType::FirstInstruction).unwrap();
        assert!(errors
            .iter()
            .any(|e| e.get_title() == "Callee saved register is not restored"));
    }

    #[test]
    fn disabled_pass_does_not_run() {
        let input = "\
            main:                      \n\
                jal    f               \n\
                addi   a7, zero, 10    \n\
                ecall                  \n\
            f:                         \n\
                li     s0, 1           \n\
                ret                    \n";
        let parser_output = RVStringParser::parse_from_text(input);
        let cfg = Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction)
            .unwrap();
        let mut manager = Manager::new();
        manager.register_and_enable_built_in_passes();
        assert!(manager.disable_pass("callee-saved-register"));
        let mut errors = DiagnosticManager::new();
        manager.run_diagnostics(&cfg, &mut errors);
        assert!(!errors
            .iter()
            .any(|e| e.get_title() == "Callee saved register is not restored"));
    }
}
