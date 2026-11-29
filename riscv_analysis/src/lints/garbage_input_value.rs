use crate::{
    cfg::{Cfg, RegisterSet},
    parser::{HasRegisterSets, RVRegister},
    passes::{DiagnosticManager, LintError, LintPass},
};

// TODO deprecate
// Check if there are any in values to the start of functions that are not args or saved registers
// Check if there are any in values at the start of a program
#[non_exhaustive]
pub struct GarbageInputValuePass;
impl GarbageInputValuePass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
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
            if node.is_program_entry() {
                // get registers
                // sp and gp are set up before the program starts.
                let garbage = node.live_in()
                    - RVRegister::program_args_set()
                    - [RVRegister::stack_pointer(), RVRegister::X3]
                        .into_iter()
                        .collect::<RegisterSet>();
                if !garbage.is_empty() {
                    let mut ranges = Vec::new();
                    for reg in &garbage {
                        let mut ranges_tmp = cfg.error_ranges_for_first_usage_from(node, reg);
                        ranges.append(&mut ranges_tmp);
                    }
                    for range in ranges {
                        errors.push(LintError::InvalidUseBeforeAssignment(range.clone()));
                    }
                }
            } else if let Some(func) = node.is_function_entry_with_func() {
                let args = func.arguments();
                let garbage = node.live_in() - args - RVRegister::callee_saved_set();
                if !garbage.is_empty() {
                    let mut ranges = Vec::new();
                    for reg in &garbage {
                        let mut ranges_tmp = cfg.error_ranges_for_first_usage_from(node, reg);
                        ranges.append(&mut ranges_tmp);
                    }
                    for range in ranges {
                        errors.push(LintError::InvalidUseBeforeAssignment(range.clone()));
                    }
                }
            }
        }
    }
}
