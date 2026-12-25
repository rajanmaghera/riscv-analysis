use std::rc::Rc;

use super::call_returns::CallReturns;
use super::worklist::Worklist;
use crate::analysis::assumptions::{assumed, Assumption};
use crate::analysis::{symbolically_execute, LocValueMap, Location, MemoryRangeMap, Value};
use crate::cfg::{environment_in_outs, CfgNode, RegisterSet};
use crate::gen::FunctionMarkupPass;
use crate::parser::RVRegister;
use crate::parser::{HasRegisterSets, InstructionProperties, RegisterProperties};
use crate::passes::{CfgError, FunctionsMarked, GenerationPass, ValuesAnalysed};

fn will_maybe_not_halt(node: &CfgNode, map: &LocValueMap) -> bool {
    if node.is_ecall() {
        !matches!(
            map.get(&Location::Register(RVRegister::ecall_type())),
            Value::Undefined | Value::Const(10 | 93)
        )
    } else {
        true
    }
}

/// The registers an ecall may write, given the values before it.
fn ecall_results(map: &LocValueMap) -> RegisterSet {
    let known = match map.get(&Location::Register(RVRegister::ecall_type())) {
        Value::Undefined => Some(RegisterSet::new()),
        Value::Const(call_num) => environment_in_outs(call_num).map(|(_, results)| results),
        _ => None,
    };
    known.unwrap_or_else(|| [RVRegister::X10, RVRegister::X11].into_iter().collect())
}

fn get_join_elements_for_function_entry_instructions() -> LocValueMap {
    let mut map = RVRegister::all()
        .into_iter()
        .map(|r| {
            if r.is_initial_register() {
                (r, Value::Initial(r))
            } else {
                (r, Value::UnknownConst)
            }
        })
        .collect::<LocValueMap>();
    map.join_memory_range_into_stack(i32::MIN..i32::MAX, Value::UnknownConst);
    debug_assert_eq!(
        map.get(&Location::Register(RVRegister::stack_pointer())),
        Value::InitialStackPointer(0)
    );
    map
}

pub struct AvailableValuePass;
impl GenerationPass for AvailableValuePass {
    type Input = FunctionsMarked;
    type Output = ValuesAnalysed;

    fn run(FunctionsMarked(mut cfg): FunctionsMarked) -> Result<ValuesAnalysed, Box<CfgError>> {
        let func_entry_map = get_join_elements_for_function_entry_instructions();
        let mut call_returns = CallReturns::new(&cfg);
        let mut worklist = Worklist::new(&cfg);
        loop {
            let mut nodes_to_promote = Vec::new();
            while let Some(node) = worklist.pop() {
                let mut val_in = cfg
                    .get_prevs(node.as_ref())
                    .map(|x| x.real_val_out())
                    .reduce(|mut acc, x| {
                        acc.join(&x);
                        acc
                    })
                    .unwrap_or_default();

                if node.is_function_entry() {
                    val_in.join(&func_entry_map);
                }

                // The program starts with a valid stack pointer: treat the
                // program entry's sp as the initial stack pointer.
                if node.is_program_entry() {
                    val_in.join_registers([(
                        RVRegister::stack_pointer(),
                        Value::InitialStackPointer(0),
                    )]);
                }

                let mut val_out = val_in.clone();
                symbolically_execute(&mut val_out, &node.node());

                if node.calls_to().is_some() || node.is_indirect_call() {
                    val_out.join_registers(
                        RVRegister::caller_saved_set()
                            .into_iter()
                            .map(|r| (r, Value::UnknownConst)),
                    );
                    match val_in.get(&Location::Register(RVRegister::stack_pointer())) {
                        _ if !assumed(Assumption::CallClobbersBelowSp) => {}
                        Value::Unknown => val_out
                            .join_memory_range_into_stack(i32::MIN..i32::MAX, Value::UnknownConst),
                        // The callee may write anything below the caller's sp,
                        // including the word at x - 4 (where it typically saves ra).
                        // A misaligned sp is rounded up, so every word that
                        // overlaps the callee's area is clobbered.
                        Value::InitialStackPointer(x) if MemoryRangeMap::align_up(x) > i32::MIN => {
                            val_out.join_memory_range_into_stack(
                                i32::MIN..MemoryRangeMap::align_up(x),
                                Value::UnknownConst,
                            );
                        }
                        _ => {}
                    }
                    if let Some(name) = node.calls_to() {
                        for (reg, value) in call_returns.known_after_call(&cfg, &name) {
                            val_out.insert(&Location::Register(reg), value);
                        }
                    }
                }

                if node.is_ecall() {
                    val_out.join_registers(
                        ecall_results(&val_in)
                            .into_iter()
                            .map(|r| (r, Value::UnknownConst)),
                    );
                }

                if node.might_terminate() && will_maybe_not_halt(&node, &val_out) {
                    nodes_to_promote.push(Rc::clone(&node));
                }

                if node.set_real_val_in(val_in) | node.set_real_val_out(val_out) {
                    worklist.extend(cfg.get_nexts(&node));
                    worklist.extend(&call_returns.update_after(&cfg, &node));
                }
            }
            nodes_to_promote.retain(|node| cfg.promote_provisional_nexts_to_real(node));
            if !nodes_to_promote.is_empty() {
                FunctionMarkupPass::mark_functions(&mut cfg);
                call_returns.collect_exits(&cfg);
                for node in &nodes_to_promote {
                    worklist.extend(cfg.get_nexts(node));
                }
            } else if !call_returns.give_up_on_undefined() {
                break;
            }
            worklist.extend(&call_returns.update_all(&cfg));
        }
        FunctionMarkupPass::update_exits(&cfg);
        Ok(ValuesAnalysed(cfg))
    }
}
