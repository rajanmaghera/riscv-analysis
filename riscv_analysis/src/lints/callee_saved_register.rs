use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, CfgNode, Function};
use crate::parser::{
    HasIdentity, HasRegisterSets, InstructionProperties, LoadType, RVInstructionNode, RVRegister,
    RegisterProperties, StoreType,
};
use crate::passes::{DiagnosticBuilder, DiagnosticCertainty, DiagnosticManager, LintPass};
use itertools::Itertools;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use uuid::Uuid;

// Check if the values of callee-saved registers are restored to the original value at the end of the function
#[non_exhaustive]
pub struct CalleeSavedRegisterPass;
impl CalleeSavedRegisterPass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for CalleeSavedRegisterPass {
    fn default() -> Self {
        Self::new()
    }
}

/// What is known about one location holding a copy of the original value
/// of a callee-saved register, over the paths into a node. A location with
/// no entry holds a copy on no path.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Held {
    /// It holds the copy on every path.
    on_every_path: bool,
    /// On every path where it may hold the copy, it definitely does.
    certain: bool,
}

impl Held {
    const KNOWN: Held = Held {
        on_every_path: true,
        certain: true,
    };
    const POSSIBLE: Held = Held {
        on_every_path: false,
        certain: false,
    };
}

type Copies = HashMap<Location, Held>;

fn join_copies(a: &Copies, b: &Copies) -> Copies {
    let mut out = Copies::new();
    for (loc, ca) in a {
        let joined = match b.get(loc) {
            Some(cb) => Held {
                on_every_path: ca.on_every_path && cb.on_every_path,
                certain: ca.certain && cb.certain,
            },
            None => Held {
                on_every_path: false,
                certain: ca.certain,
            },
        };
        out.insert(loc.clone(), joined);
    }
    for (loc, cb) in b {
        out.entry(loc.clone()).or_insert(Held {
            on_every_path: false,
            certain: cb.certain,
        });
    }
    out
}

/// How sure we are that a callee-saved register is not restored at a return.
enum NotRestored {
    /// Not restored on every path.
    Definitely,
    /// Not restored on at least one path.
    OnSomePath,
    /// It may hold its original value, but it cannot be shown to.
    Maybe,
}

/// The stack slot a load or store with base `base` and offset `imm`
/// accesses, if the value analysis knows it.
fn stack_slot(node: &CfgNode, base: RVRegister, imm: Option<i32>) -> Option<i32> {
    match (node.real_val_in().get(&Location::Register(base)), imm) {
        (Value::InitialStackPointer(x), Some(imm)) => Some(x + imm),
        _ => None,
    }
}

/// Apply the effect of `node` on the locations that may hold a copy of
/// `original`.
fn transfer(node: &CfgNode, original: Value, copies: &Copies) -> Copies {
    let mut out = copies.clone();
    let val_out = node.real_val_out();

    // A call may or may not overwrite the caller-saved registers and the
    // stack below sp.
    if node.calls_to().is_some() || node.is_indirect_call() || node.is_ecall() {
        for (loc, copy) in &mut out {
            let clobbered = match loc {
                Location::Register(r) => RVRegister::caller_saved_set().contains(r),
                Location::StackPointerOffset32(_) => true,
            };
            if clobbered {
                *copy = Held::POSSIBLE;
            }
        }
    }

    match node.node() {
        RVInstructionNode::Store(store) => {
            let value = copies.get(&Location::Register(*store.rs2.get())).copied();
            match stack_slot(node, *store.rs1.get(), store.imm.value()) {
                Some(slot) if slot % 4 == 0 && store.inst.get() == &StoreType::Sw => {
                    let loc = Location::StackPointerOffset32(slot);
                    match value {
                        Some(copy) => out.insert(loc, copy),
                        None => out.remove(&loc),
                    };
                }
                Some(slot) => {
                    // A partial write ruins any copy in the words it touches.
                    let start = slot.div_euclid(4) * 4;
                    out.remove(&Location::StackPointerOffset32(start));
                    out.remove(&Location::StackPointerOffset32(start + 4));
                }
                None => {
                    // An unknown address may overwrite any copy in memory.
                    for (loc, copy) in &mut out {
                        if let Location::StackPointerOffset32(_) = loc {
                            *copy = Held::POSSIBLE;
                        }
                    }
                }
            }
        }
        RVInstructionNode::Load(load) => {
            let rd = Location::Register(*load.rd.get());
            let full_word = matches!(load.inst.get(), LoadType::Lw | LoadType::Lwu);
            match stack_slot(node, *load.rs1.get(), load.imm.value()) {
                Some(slot) if full_word && slot % 4 == 0 => {
                    match copies.get(&Location::StackPointerOffset32(slot)) {
                        Some(copy) => out.insert(rd, *copy),
                        None => out.remove(&rd),
                    };
                }
                Some(_) => {
                    out.remove(&rd);
                }
                // A load from an address that is not tracked may read the
                // original value back.
                None => {
                    out.insert(rd, Held::POSSIBLE);
                }
            }
        }
        _ => {
            let reads_copy = node
                .reads_from()
                .iter()
                .any(|r| copies.contains_key(&Location::Register(*r.get())));
            for rd in node.writes_to() {
                let loc = Location::Register(*rd.get());
                if reads_copy {
                    out.insert(loc, Held::POSSIBLE);
                } else {
                    out.remove(&loc);
                }
            }
        }
    }

    // Anything the value analysis knows holds the original on every path.
    for loc in out.keys().cloned().collect::<Vec<_>>() {
        if val_out.get(&loc) == original {
            out.insert(loc, Held::KNOWN);
        }
    }
    for rd in node.writes_to() {
        let loc = Location::Register(*rd.get());
        if val_out.get(&loc) == original {
            out.insert(loc, Held::KNOWN);
        }
    }
    out
}

/// Forward dataflow over the nodes of `func`: for every node, the locations
/// that may hold a copy of the original value of `reg` on entry to it.
fn copies_in(cfg: &Cfg, func: &Function, reg: RVRegister) -> HashMap<Uuid, Copies> {
    let original = Value::Initial(reg);
    let nodes: Vec<Rc<CfgNode>> = func.nodes().iter().cloned().collect();
    let in_func: HashSet<Uuid> = nodes.iter().map(|n| n.id()).collect();
    let entry = func.entry().id();

    // A node with no entry in `out` has not been reached yet, so it does
    // not constrain the join.
    let mut out: HashMap<Uuid, Copies> = HashMap::new();
    let mut ins: HashMap<Uuid, Copies> = HashMap::new();

    let mut changed = true;
    let mut rounds = 0;
    while changed && rounds < 1000 {
        changed = false;
        rounds += 1;
        for node in &nodes {
            let mut state_in: Option<Copies> = if node.id() == entry {
                Some(Copies::from([(Location::Register(reg), Held::KNOWN)]))
            } else {
                None
            };
            for prev in cfg.get_prevs(node) {
                if !in_func.contains(&prev.id()) {
                    continue;
                }
                if let Some(p) = out.get(&prev.id()) {
                    state_in = Some(match state_in {
                        Some(s) => join_copies(&s, p),
                        None => p.clone(),
                    });
                }
            }
            let Some(state_in) = state_in else {
                continue;
            };
            let state_out = transfer(node, original, &state_in);
            ins.insert(node.id(), state_in);
            if out.get(&node.id()) != Some(&state_out) {
                out.insert(node.id(), state_out);
                changed = true;
            }
        }
    }
    ins
}

fn register_list(registers: &HashSet<RVRegister>) -> String {
    registers
        .iter()
        .sorted()
        .map(std::string::ToString::to_string)
        .join(", ")
}

impl LintPass for CalleeSavedRegisterPass {
    fn get_pass_name(&self) -> &'static str {
        "callee-saved-register"
    }

    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        let registers_to_check = RVRegister::callee_saved_set();
        for func in cfg.get_all_functions() {
            let mut states: HashMap<RVRegister, HashMap<Uuid, Copies>> = HashMap::new();
            for exit in func.exits().iter() {
                let mut definite = HashSet::new();
                let mut some_path = HashSet::new();
                let mut maybe = HashSet::new();
                let exit_vals = exit.real_val_in();
                for reg in &registers_to_check {
                    let level = match exit_vals.get(&Location::Register(reg)) {
                        Value::Initial(r) if !reg.is_stack_pointer() && r == reg => None,
                        Value::InitialStackPointer(0) if reg.is_stack_pointer() => None,
                        Value::UnknownConst | Value::Unknown if reg.is_stack_pointer() => {
                            Some(NotRestored::Maybe)
                        }
                        Value::UnknownConst | Value::Unknown => {
                            // The value analysis cannot name the value. Use the
                            // copies of the original value to tell how sure we are.
                            let copy = states
                                .entry(reg)
                                .or_insert_with(|| copies_in(cfg, func, reg))
                                .get(&exit.id())
                                .and_then(|c| c.get(&Location::Register(reg)).copied());
                            Some(match copy {
                                None => NotRestored::Definitely,
                                Some(Held {
                                    on_every_path: false,
                                    certain: true,
                                }) => NotRestored::OnSomePath,
                                Some(_) => NotRestored::Maybe,
                            })
                        }
                        _ => Some(NotRestored::Definitely),
                    };
                    match level {
                        Some(NotRestored::Definitely) => definite.insert(reg),
                        Some(NotRestored::OnSomePath) => some_path.insert(reg),
                        Some(NotRestored::Maybe) => maybe.insert(reg),
                        None => false,
                    };
                }
                if !definite.is_empty() {
                    errors.push(
                        DiagnosticBuilder::new(
                            "callee-saved-register-not-restored",
                            "Callee saved register is not restored",
                        )
                        .description(format!(
                            "Registers {} is/are not restored",
                            register_list(&definite)
                        ))
                        .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                        .is_error_on(exit.as_ref()),
                    );
                }
                if !some_path.is_empty() {
                    errors.push(
                        DiagnosticBuilder::new(
                            "callee-saved-register-not-restored-on-some-path",
                            "Callee saved register is not restored on at least one path",
                        )
                        .description(format!(
                            "Registers {} is/are overwritten and not restored on at least one \
                             path to this return",
                            register_list(&some_path)
                        ))
                        .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                        .is_error_on(exit.as_ref()),
                    );
                }
                if !maybe.is_empty() {
                    errors.push(
                        DiagnosticBuilder::new(
                            "callee-saved-register-maybe-not-restored",
                            "Callee saved register may not be restored",
                        )
                        .description(format!(
                            "Registers {} is/are potentially not restored",
                            register_list(&maybe)
                        ))
                        .with_certainty(DiagnosticCertainty::MightBeTrue)
                        .is_warning_on(exit.as_ref()),
                    );
                }
            }
        }
    }
}
