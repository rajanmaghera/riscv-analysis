use super::HasGenKillInfo;
use crate::analysis::assumptions::{assumed, Assumption};
use crate::cfg::{Cfg, CfgNode, Function, RegisterSet};
use crate::parser::LabelStringToken;
use crate::{
    parser::{HasRegisterSets, InstructionProperties, RVRegister},
    passes::{CfgError, GenerationPass, ValuesAnalysed},
};

pub struct LivenessPass;
impl GenerationPass for LivenessPass {
    type Input = ValuesAnalysed;
    type Output = Cfg;

    fn run(ValuesAnalysed(cfg): ValuesAnalysed) -> Result<Cfg, Box<CfgError>> {
        let mut changed = true;
        while changed {
            changed = false;
            for node in cfg.iter_source().rev() {
                changed |= node.set_live_out(live_out(&cfg, node));
                if let Some((func, _)) = node.calls_to_from_cfg(&cfg) {
                    changed |= propagate_to_callee_exits(node, &func);
                }
                changed |= node.set_live_in(live_in(&cfg, node));
            }
        }
        Ok(cfg)
    }
}

fn live_out(cfg: &Cfg, node: &CfgNode) -> RegisterSet {
    if node.is_function_return() {
        function_exit_live_out(cfg, node)
    } else {
        cfg.get_nexts(node)
            .map(|x| x.live_in())
            .reduce(|acc, x| acc | x)
            .unwrap_or_default()
    }
}

/// At a return, the return registers live after it or after any call to
/// its function, and the callee-saved registers, which the caller expects
/// back.
fn function_exit_live_out(cfg: &Cfg, node: &CfgNode) -> RegisterSet {
    let live_after_calls = node
        .functions()
        .iter()
        .next()
        .and_then(|func| {
            cfg.get_call_sites(func)
                .map(|x| x.live_out())
                .reduce(|acc, x| acc | x)
        })
        .unwrap_or_default();
    ((node.live_out() | live_after_calls) & RVRegister::return_set())
        | RVRegister::callee_saved_set()
}

/// The return registers live after a call are live at each of the
/// callee's returns.
fn propagate_to_callee_exits(call: &CfgNode, func: &Function) -> bool {
    let mut changed = false;
    for exit in func.exits().iter() {
        changed |=
            exit.set_live_out((call.live_out() & RVRegister::return_set()) | exit.live_out());
    }
    changed
}

fn live_in(cfg: &Cfg, node: &CfgNode) -> RegisterSet {
    if let Some((func, _)) = node.calls_to_from_cfg(cfg) {
        func.arguments() | cfg.stated_arguments(&func).unwrap_or_default() | live_through_call(node)
    } else if let Some((ext_func, _)) = node.calls_to_some_external_function_from_cfg(cfg) {
        (ext_func.arguments() & RVRegister::argument_set()) | live_through_call(node)
    } else if node.is_indirect_call() {
        // Unknown callee: assume every argument register is read and
        // every caller-saved register is clobbered.
        RVRegister::argument_set() | live_through_call(node)
    } else if node.is_indirect_jump() && assumed(Assumption::IndirectJumpReadsArguments) {
        // Unknown target (e.g. indirect tail call): assume the argument
        // registers are read there.
        RVRegister::argument_set() | (node.live_out() - node.kill_reg()) | node.gen_reg()
    } else if node.is_ecall() {
        let (args, _) = node.known_ecall_signature().unwrap_or_default();
        (node.live_out() - RVRegister::caller_saved_set())
            | RVRegister::ecall_always_argument_set()
            | args
    } else {
        (node.live_out() - node.kill_reg()) | node.gen_reg()
    }
}

/// The registers live before a call because of what happens after it: those
/// live after the call that it preserves and does not write, and those the
/// call instruction itself reads.
fn live_through_call(node: &CfgNode) -> RegisterSet {
    (node.live_out() - RVRegister::caller_saved_set() - node.kill_reg()) | node.gen_reg()
}

impl LivenessPass {
    /// Given external information about a function's return registers, insert that information
    /// into the liveness passes.
    ///
    /// Some functions may be called externally, such as a "main" function. In order to ensure
    /// liveness analysis can correctly run, this function allows the user to insert extra information
    /// about the liveness of the return registers at the function's exit.
    ///
    /// Liveness analysis is a backwards analysis, that is it propagates information from the bottom
    /// to the top. Thus, it only needs return information and not argument registers.
    pub fn inject_return_registers_into_function(
        ValuesAnalysed(cfg): ValuesAnalysed,
        function_name_return: impl Iterator<Item = (LabelStringToken, RegisterSet, RegisterSet)>,
    ) -> ValuesAnalysed {
        for (func_name, _arguments, returns) in function_name_return {
            if let Some(func) = cfg.get_function(&func_name) {
                for exit_node in func.exits().iter() {
                    #[allow(unused_must_use)]
                    exit_node.set_live_out(exit_node.live_out() | returns);
                }
            }
        }
        ValuesAnalysed(cfg)
    }
}
