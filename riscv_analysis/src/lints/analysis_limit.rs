use std::collections::HashSet;
use std::rc::Rc;

use uuid::Uuid;

use super::stack_below_sp::sp_offset;
use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, CfgNode, Segment};
use crate::parser::{HasIdentity, InstructionProperties, RVRegister};
use crate::passes::{DiagnosticBuilder, DiagnosticCertainty, DiagnosticManager, LintPass};

/// Point out where the analysis loses track of the stack.
///
/// These are not problems in the program. They mark the places after which
/// other diagnostics may be wrong or missing, so they are reported at the
/// information level, with codes that start with `analysis-limit-`:
///
/// - `analysis-limit-stack-pointer`: the offset of sp stops being known.
#[non_exhaustive]
pub struct AnalysisLimitPass;
impl AnalysisLimitPass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for AnalysisLimitPass {
    fn default() -> Self {
        Self::new()
    }
}

impl LintPass for AnalysisLimitPass {
    fn get_pass_name(&self) -> &'static str {
        "analysis-limit"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        report_lost_stack_pointer(cfg, errors);
    }
}

fn sp_after(node: &CfgNode) -> Value {
    node.real_val_out()
        .get(&Location::Register(RVRegister::stack_pointer()))
}

/// Whether sp has a value before `node` runs, but not a known offset from
/// its value at the start of the function.
fn is_sp_lost_before(node: &CfgNode) -> bool {
    !matches!(
        node.real_val_in()
            .get(&Location::Register(RVRegister::stack_pointer())),
        Value::InitialStackPointer(_) | Value::Undefined
    )
}

/// Why sp stops being known at `node`, if it does.
fn sp_loss_reason(cfg: &Cfg, node: &CfgNode) -> Option<&'static str> {
    if is_sp_lost_before(node) {
        let known_on_some_path = node.is_function_entry()
            || node.is_program_entry()
            || cfg
                .get_prevs(node)
                .any(|prev| matches!(sp_after(prev), Value::InitialStackPointer(_)));
        known_on_some_path.then_some(
            "sp is not the same on every path that reaches this instruction, for example \
             because a loop moves it.",
        )
    } else {
        let known_before = sp_offset(node).is_some();
        let known_after = matches!(
            sp_after(node),
            Value::InitialStackPointer(_) | Value::Undefined
        );
        (known_before && !known_after)
            .then_some("This instruction sets sp to a value that the analysis cannot work out.")
    }
}

/// Report each place where sp stops being known, once: code that is reached
/// with sp already lost is not reported again. Nothing in the function runs
/// after a return, so losing sp there is not reported either.
fn report_lost_stack_pointer(cfg: &Cfg, errors: &mut DiagnosticManager) {
    let mut covered: HashSet<Uuid> = HashSet::new();
    for node in cfg.iter_source() {
        if node.segment() != Segment::Text || node.is_return() || covered.contains(&node.id()) {
            continue;
        }
        let Some(reason) = sp_loss_reason(cfg, node) else {
            continue;
        };
        errors.push(
            DiagnosticBuilder::new(
                "analysis-limit-stack-pointer",
                "Stack pointer cannot be tracked from here",
            )
            .description(format!(
                "{reason} Until sp is restored, checks of the stack and of saved registers may \
                 be wrong or missing."
            ))
            .with_certainty(DiagnosticCertainty::MightBeTrue)
            .is_information_on(node.as_ref()),
        );
        let mut work: Vec<Rc<CfgNode>> = cfg.get_nexts(node).map(Rc::clone).collect();
        while let Some(next) = work.pop() {
            if is_sp_lost_before(&next) && covered.insert(next.id()) {
                work.extend(cfg.get_nexts(&next).map(Rc::clone));
            }
        }
    }
}
