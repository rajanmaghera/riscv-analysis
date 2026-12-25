use std::rc::Rc;

use crate::{
    cfg::{Cfg, CfgNode, RegisterSet},
    parser::{
        HasRegisterSets, InstructionProperties, LabelString, LabelStringToken, RVRegister,
        RegisterProperties,
    },
    passes::{
        DiagnosticBuilder, DiagnosticCertainty, DiagnosticLocation, DiagnosticManager, LintError,
        LintPass,
    },
};

/// External functions that never return, so no register is read after a call
/// to them.
const NEVER_RETURN: [&str; 9] = [
    "abort",
    "exit",
    "_exit",
    "_Exit",
    "quick_exit",
    "longjmp",
    "__assert_fail",
    "__assert_func",
    "__stack_chk_fail",
];

#[non_exhaustive]
pub struct DeadValuePass;
impl DeadValuePass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for DeadValuePass {
    fn default() -> Self {
        Self::new()
    }
}

impl LintPass for DeadValuePass {
    fn get_pass_name(&self) -> &'static str {
        "dead-value"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for node in cfg.iter_source() {
            if let Some((function, call_site)) = node.calls_to_from_cfg(cfg) {
                report_uses_after_call(
                    cfg,
                    node,
                    function.returns(),
                    &function.name(),
                    &call_site,
                    errors,
                );
            } else if let Some((function, call_site)) =
                node.calls_to_some_external_function_from_cfg(cfg)
            {
                if !NEVER_RETURN.contains(&function.name().as_str()) {
                    report_uses_after_call(
                        cfg,
                        node,
                        function.returns(),
                        &function.name(),
                        &call_site,
                        errors,
                    );
                }
            } else if node.is_indirect_call() {
                // Unknown callee: any a-register may hold a return value, but
                // temporaries are clobbered under the calling convention.
                let out =
                    (RVRegister::caller_saved_set() - RVRegister::return_set()) & node.live_out();
                for item in &out {
                    for range in cfg.error_ranges_for_first_usage(node, item) {
                        errors.push(
                            DiagnosticBuilder::new(
                                "invalid-use-after-indirect-call",
                                "Invalid use after indirect call",
                            )
                            .description(format!(
                                "{item} is caller-saved and may be overwritten by the indirect call"
                            ))
                            .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                            .related("Indirect call occurs here", node.as_raw_token())
                            .is_error_on(&range),
                        );
                    }
                }
            } else {
                report_dead_assignments(node, errors);
            }
        }
    }
}

fn report_uses_after_call(
    cfg: &Cfg,
    call: &Rc<CfgNode>,
    returns: RegisterSet,
    function_name: &LabelString,
    call_site: &LabelStringToken,
    errors: &mut DiagnosticManager,
) {
    let clobbered_but_live = (RVRegister::caller_saved_set() - returns) & call.live_out();
    for item in &clobbered_but_live {
        for usage in cfg.error_ranges_for_first_usage(call, item) {
            errors.push(LintError::InvalidUseAfterCall(
                usage,
                function_name.clone(),
                call_site.clone(),
            ));
        }
    }
}

fn report_dead_assignments(node: &CfgNode, errors: &mut DiagnosticManager) {
    for def in node.writes_to() {
        // A write to x0 is discarded, so it never holds a value
        // that could go unused. Liveness never tracks x0 either.
        if def.get().is_const_zero() {
            continue;
        }
        if !node.live_out().contains(def.get()) && !node.can_skip_save_checks() {
            errors.push(LintError::DeadAssignment(def.clone()));
        }
    }
}
