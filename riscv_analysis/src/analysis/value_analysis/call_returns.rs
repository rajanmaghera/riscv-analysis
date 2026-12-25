use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, CfgNode, Function, NodeId};
use crate::parser::{HasRegisterSets, InstructionProperties, LabelStringToken};
use crate::parser::{RVInstructionNode, RVRegister};

/// The values each function of the program leaves in the return registers.
///
/// Functions are identified by their entry node, because marking functions
/// again replaces them.
pub(super) struct CallReturns {
    /// The nodes where control may leave each function for its caller.
    exits: HashMap<NodeId, Vec<Rc<CfgNode>>>,
    /// The joined value of each return register over those nodes.
    values: HashMap<NodeId, Vec<(RVRegister, Value)>>,
    /// Return registers that no exit gave a value once the analysis settled,
    /// because the function does not seem to return.
    unresolved: HashSet<(NodeId, RVRegister)>,
}

impl CallReturns {
    pub(super) fn new(cfg: &Cfg) -> Self {
        let mut returns = Self {
            exits: HashMap::new(),
            values: HashMap::new(),
            unresolved: HashSet::new(),
        };
        returns.collect_exits(cfg);
        returns.update_all(cfg);
        returns
    }

    /// Find the exits of every function. This must be called again whenever
    /// functions are marked again, followed by `update_all`.
    pub(super) fn collect_exits(&mut self, cfg: &Cfg) {
        self.exits = cfg
            .get_all_functions()
            .map(|func| {
                let exits = func
                    .nodes()
                    .iter()
                    .filter(|node| may_leave_function(node))
                    .cloned()
                    .collect();
                (func.entry().node_id(), exits)
            })
            .collect();
    }

    /// Recompute the returned values of every function from the current values
    /// at the exits. Returns the calls to the functions whose values changed.
    pub(super) fn update_all(&mut self, cfg: &Cfg) -> Vec<Rc<CfgNode>> {
        self.update(cfg, cfg.get_all_functions())
    }

    /// Like `update_all`, but only for the functions that `node` may leave,
    /// after the values at `node` changed.
    pub(super) fn update_after(&mut self, cfg: &Cfg, node: &CfgNode) -> Vec<Rc<CfgNode>> {
        if may_leave_function(node) {
            self.update(cfg, node.functions().iter())
        } else {
            Vec::new()
        }
    }

    fn update<'a>(
        &mut self,
        cfg: &Cfg,
        functions: impl Iterator<Item = &'a Rc<Function>>,
    ) -> Vec<Rc<CfgNode>> {
        let mut calls = Vec::new();
        for func in functions {
            let entry = func.entry().node_id();
            let values = self.join_exits(entry);
            if self.values.get(&entry) != Some(&values) {
                self.values.insert(entry, values);
                calls.extend(cfg.get_call_sites(func).cloned());
            }
        }
        calls
    }

    fn join_exits(&self, entry: NodeId) -> Vec<(RVRegister, Value)> {
        let exits = self.exits.get(&entry).unwrap();
        RVRegister::return_set()
            .into_iter()
            .map(|reg| {
                let value = if self.unresolved.contains(&(entry, reg)) {
                    Value::UnknownConst
                } else {
                    exits
                        .iter()
                        .map(|exit| value_at_exit(exit, reg))
                        .fold(Value::Undefined, Value::join)
                };
                (reg, value)
            })
            .collect()
    }

    /// The return registers whose value after a call to `name` is a known
    /// constant, or is undefined because no exit has been reached yet.
    pub(super) fn known_after_call<'a>(
        &'a self,
        cfg: &Cfg,
        name: &LabelStringToken,
    ) -> impl Iterator<Item = (RVRegister, Value)> + 'a {
        cfg.get_function(name)
            .and_then(|func| self.values.get(&func.entry().node_id()))
            .into_iter()
            .flatten()
            .copied()
            .filter(|(_, value)| matches!(value, Value::Const(_) | Value::Undefined))
    }

    /// Stop waiting for return registers that are still undefined, and treat
    /// them as unknown from now on. Returns whether there were any.
    pub(super) fn give_up_on_undefined(&mut self) -> bool {
        let undefined = self.values.iter().flat_map(|(entry, values)| {
            values
                .iter()
                .filter(|(_, value)| *value == Value::Undefined)
                .map(|(reg, _)| (*entry, *reg))
        });
        let before = self.unresolved.len();
        self.unresolved.extend(undefined);
        self.unresolved.len() > before
    }
}

/// Whether control may leave the function for its caller at `node`.
fn may_leave_function(node: &CfgNode) -> bool {
    node.is_return() || node.is_indirect_jump()
}

/// The value of `reg` that the caller sees if the function leaves through
/// `exit`. A jump to an unknown address may be a tail call, whose target can
/// return anything.
fn value_at_exit(exit: &CfgNode, reg: RVRegister) -> Value {
    if exit.is_function_return() && !exit.is_ureturn() {
        return exit.real_val_out().get(&Location::Register(reg));
    }
    match exit.node() {
        RVInstructionNode::JumpLinkR(jump)
            if exit
                .real_val_in()
                .get(&Location::Register(jump.rs1.get_cloned()))
                == Value::Undefined =>
        {
            Value::Undefined
        }
        _ => Value::UnknownConst,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::analysis::{Location, Value};
    use crate::cfg::{Cfg, RegisterSet};
    use crate::parser::{InstructionProperties, ProgramEntryType, RVRegister, RVStringParser};
    use crate::passes::Manager;

    fn gen_cfg(input: &str) -> Cfg {
        let parser_output = RVStringParser::parse_from_text(input);
        assert!(parser_output.errors.is_empty());
        Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction).unwrap()
    }

    /// The value of a0 after the first call in the program.
    fn a0_after_first_call(cfg: &Cfg) -> Value {
        cfg.iter_source()
            .find(|node| node.is_call())
            .unwrap()
            .real_val_out()
            .get(&Location::Register(RVRegister::X10))
    }

    fn returned(function: &str) -> Value {
        let main = "main:\n jal f\n li a7, 10\n ecall\n";
        a0_after_first_call(&gen_cfg(&format!("{main}{function}")))
    }

    #[test]
    fn constant_is_known_after_call() {
        assert_eq!(returned("f:\n li a0, 5\n ret\n"), Value::Const(5));
    }

    #[test]
    fn same_constant_on_every_exit_is_known() {
        let f = "f:\n beqz a0, other\n li a0, 5\n ret\nother:\n li a0, 5\n ret\n";
        assert_eq!(returned(f), Value::Const(5));
    }

    #[test]
    fn different_constants_are_unknown() {
        let f = "f:\n beqz a0, other\n li a0, 5\n ret\nother:\n li a0, 6\n ret\n";
        assert_eq!(returned(f), Value::UnknownConst);
    }

    #[test]
    fn argument_left_in_place_is_unknown() {
        assert_eq!(returned("f:\n ret\n"), Value::UnknownConst);
    }

    #[test]
    fn constant_passes_through_nested_calls() {
        let functions = "\
            f:\n addi sp, sp, -16\n sw ra, 12(sp)\n jal g\n addi a0, a0, 1\n\
             lw ra, 12(sp)\n addi sp, sp, 16\n ret\n\
            g:\n li a0, 5\n ret\n";
        assert_eq!(returned(functions), Value::Const(6));
    }

    #[test]
    fn recursion_with_one_constant_is_known() {
        let f = "\
            f:\n addi sp, sp, -16\n sw ra, 12(sp)\n beqz a0, base\n addi a0, a0, -1\n\
             jal f\n j end\nbase:\n li a0, 5\nend:\n\
             lw ra, 12(sp)\n addi sp, sp, 16\n ret\n";
        assert_eq!(returned(f), Value::Const(5));
    }

    #[test]
    fn recursion_that_changes_the_result_is_unknown() {
        let f = "\
            f:\n addi sp, sp, -16\n sw ra, 12(sp)\n beqz a0, base\n addi a0, a0, -1\n\
             jal f\n addi a0, a0, 1\n j end\nbase:\n li a0, 5\nend:\n\
             lw ra, 12(sp)\n addi sp, sp, 16\n ret\n";
        assert_eq!(returned(f), Value::UnknownConst);
    }

    #[test]
    fn mutual_recursion_without_base_case_is_unknown() {
        assert_eq!(
            returned("f:\n jal g\n ret\ng:\n jal f\n ret\n"),
            Value::UnknownConst
        );
    }

    #[test]
    fn function_that_never_returns_is_unknown() {
        assert_eq!(returned("f:\n j f\n"), Value::UnknownConst);
        assert_eq!(
            returned("f:\n li a0, 5\n li a7, 10\n ecall\n"),
            Value::UnknownConst
        );
    }

    #[test]
    fn return_through_copy_of_ra_counts_as_an_exit() {
        assert_eq!(
            returned("f:\n mv t0, ra\n li a0, 5\n jr t0\n"),
            Value::Const(5)
        );
        let f = "f:\n mv t0, ra\n beqz a0, other\n li a0, 5\n ret\nother:\n li a0, 6\n jr t0\n";
        assert_eq!(returned(f), Value::UnknownConst);
    }

    #[test]
    fn indirect_tail_call_makes_the_result_unknown() {
        let f = "f:\n beqz a0, other\n li a0, 5\n ret\nother:\n li a0, 5\n jr a1\n";
        assert_eq!(returned(f), Value::UnknownConst);
    }

    #[test]
    fn ecall_result_is_not_the_old_constant() {
        let read_int = "f:\n li a0, 5\n li a7, 5\n ecall\n ret\n";
        assert_eq!(returned(read_int), Value::UnknownConst);
        let unknown = "f:\n mv a7, a0\n li a0, 5\n ecall\n ret\n";
        assert_eq!(returned(unknown), Value::UnknownConst);
        let print_int = "f:\n li a0, 5\n li a7, 1\n ecall\n ret\n";
        assert_eq!(returned(print_int), Value::Const(5));
    }

    #[test]
    fn external_function_result_is_unknown() {
        let parser_output =
            RVStringParser::parse_from_text("main:\n li a0, 5\n jal ext\n li a7, 10\n ecall\n");
        let name = parser_output
            .nodes
            .iter()
            .find_map(InstructionProperties::calls_to)
            .unwrap();
        let external = HashSet::from([(
            name,
            RegisterSet::new(),
            RegisterSet::from_register(RVRegister::X10),
        )]);
        let cfg = Manager::gen_full_cfg(
            &parser_output,
            Some(external),
            &ProgramEntryType::FirstInstruction,
        )
        .unwrap();
        assert_eq!(a0_after_first_call(&cfg), Value::UnknownConst);
    }
}
