use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, CfgNode, Function};
use crate::parser::{
    HasIdentity, HasRegisterSets, InstructionProperties, LoadType, RVInstructionNode, RVRegister,
    RegisterProperties, StoreType,
};
use crate::passes::{
    DiagnosticBuilder, DiagnosticCertainty, DiagnosticLocation, DiagnosticManager, LintPass,
};
use itertools::Itertools;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use uuid::Uuid;

/// Checks that callee-saved registers hold their original values at every
/// function return.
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
        (Value::InitialStackPointer(x), Some(imm)) => Some(x.wrapping_add(imm)),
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
        let sp_at_call = match node
            .real_val_in()
            .get(&Location::Register(RVRegister::stack_pointer()))
        {
            Value::InitialStackPointer(x) => Some(x),
            _ => None,
        };
        for (loc, copy) in &mut out {
            let clobbered = match loc {
                Location::Register(r) => RVRegister::caller_saved_set().contains(r),
                // Only the memory below sp at the call.
                Location::StackPointerOffset32(k) => sp_at_call.is_none_or(|sp| *k < sp),
            };
            if clobbered {
                *copy = Held::POSSIBLE;
            }
        }
    }

    match node.node() {
        RVInstructionNode::Store(store) => {
            let value = copies.get(&Location::Register(*store.rs2.get())).copied();
            let width = match store.inst.get() {
                StoreType::Sb => 1,
                StoreType::Sh => 2,
                StoreType::Sw => 4,
            };
            match stack_slot(node, *store.rs1.get(), store.imm.value()) {
                Some(slot) => {
                    // The store replaces any copy in the bytes it writes. A
                    // copy is kept by the 4-byte word it starts at, which need
                    // not be aligned.
                    out.retain(|loc, _| match loc {
                        Location::StackPointerOffset32(k) => {
                            !(*k < slot.saturating_add(width) && slot < k.saturating_add(4))
                        }
                        Location::Register(_) => true,
                    });
                    if let (StoreType::Sw, Some(copy)) = (store.inst.get(), value) {
                        out.insert(Location::StackPointerOffset32(slot), copy);
                    }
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
                Some(slot) if full_word => {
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

/// The copies of the original value of a register on entry to and exit
/// from each node of a function.
struct CopyStates {
    ins: HashMap<Uuid, Copies>,
    outs: HashMap<Uuid, Copies>,
}

/// Forward dataflow over the nodes of `func`: for every node, the locations
/// that may hold a copy of the original value of `reg` on entry to it and
/// on exit from it.
fn copy_states(cfg: &Cfg, func: &Function, reg: RVRegister) -> CopyStates {
    let original = Value::Initial(reg);
    let nodes: Vec<Rc<CfgNode>> = func.nodes().iter().cloned().collect();
    let in_func: HashSet<Uuid> = nodes.iter().map(|n| n.id()).collect();
    let entry = func.entry().id();

    // A node with no entry in `out` has not been reached yet, so it does
    // not constrain the join.
    let mut out: HashMap<Uuid, Copies> = HashMap::new();
    let mut ins: HashMap<Uuid, Copies> = HashMap::new();

    for _round in 0..1000 {
        let mut changed = false;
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
        if !changed {
            break;
        }
    }
    CopyStates { ins, outs: out }
}

/// Why a node is a possible origin of a register not being restored.
enum Origin {
    /// The node overwrote the register with something that is not the
    /// original value.
    Overwritten,
    /// The node loaded the register from memory that does not hold the
    /// original value.
    ReloadedWrongValue,
    /// The node wrote the register with a value that may not be the
    /// original.
    MaybeOverwritten,
    /// The node restores the register on some of the paths into it only.
    RestoredOnSomePaths,
    /// The node moves sp, and it is not moved back before the return.
    StackPointerMoved,
}

/// Walk back from `exit` through `func` to the writes of `reg` that may
/// leave it without its original value at `exit`. A path ends at the first
/// write of `reg` found on it.
fn origins(
    cfg: &Cfg,
    func: &Function,
    reg: RVRegister,
    exit: &CfgNode,
    states: &CopyStates,
) -> Vec<(Rc<CfgNode>, Origin)> {
    let in_func: HashSet<Uuid> = func.nodes().iter().map(|n| n.id()).collect();
    let mut found = Vec::new();
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut work: Vec<Rc<CfgNode>> = cfg
        .get_prevs(exit)
        .filter(|n| in_func.contains(&n.id()))
        .cloned()
        .collect();
    while let Some(node) = work.pop() {
        if !seen.insert(node.id()) {
            continue;
        }
        if node.writes_to().iter().any(|r| *r.get() == reg) {
            let held = states
                .outs
                .get(&node.id())
                .and_then(|c| c.get(&Location::Register(reg)));
            let is_load = matches!(node.node(), RVInstructionNode::Load(_));
            match held {
                None if is_load => found.push((Rc::clone(&node), Origin::ReloadedWrongValue)),
                None => found.push((Rc::clone(&node), Origin::Overwritten)),
                Some(h) if !h.certain => found.push((Rc::clone(&node), Origin::MaybeOverwritten)),
                Some(h) if !h.on_every_path => {
                    // Keep looking for where the value was lost on the
                    // other paths.
                    found.push((Rc::clone(&node), Origin::RestoredOnSomePaths));
                    for prev in cfg.get_prevs(&node) {
                        if in_func.contains(&prev.id()) {
                            work.push(Rc::clone(prev));
                        }
                    }
                }
                Some(_) => {}
            }
            continue;
        }
        for prev in cfg.get_prevs(&node) {
            if in_func.contains(&prev.id()) {
                work.push(Rc::clone(prev));
            }
        }
    }
    sort_in_program_order(&mut found);
    found
}

fn sort_in_program_order(origins: &mut [(Rc<CfgNode>, Origin)]) {
    origins.sort_by_key(|(node, _)| node.range().start().raw_index());
}

/// Checks if any path through `func` to `exit` writes `reg`.
fn writes_on_paths_to(cfg: &Cfg, func: &Function, exit: &CfgNode, reg: RVRegister) -> bool {
    let in_func: HashSet<Uuid> = func.nodes().iter().map(|n| n.id()).collect();
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut work: Vec<Rc<CfgNode>> = cfg
        .get_prevs(exit)
        .filter(|n| in_func.contains(&n.id()))
        .cloned()
        .collect();
    while let Some(node) = work.pop() {
        if !seen.insert(node.id()) {
            continue;
        }
        if node.writes_to().iter().any(|r| *r.get() == reg) {
            return true;
        }
        for prev in cfg.get_prevs(&node) {
            if in_func.contains(&prev.id()) {
                work.push(Rc::clone(prev));
            }
        }
    }
    false
}

/// Walk back from `exit` through `func` to the last writes of sp on each
/// path that leave it away from its value at the start of the function.
/// A write whose result the value analysis does not know is passed over,
/// so the walk finds the adjustments before it.
fn sp_origins(cfg: &Cfg, func: &Function, exit: &CfgNode) -> SpOrigins {
    let sp = RVRegister::stack_pointer();
    let in_func: HashSet<Uuid> = func.nodes().iter().map(|n| n.id()).collect();
    let mut found = Vec::new();
    let mut all_moves_known = true;
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut work: Vec<Rc<CfgNode>> = cfg
        .get_prevs(exit)
        .filter(|n| in_func.contains(&n.id()))
        .cloned()
        .collect();
    while let Some(node) = work.pop() {
        if !seen.insert(node.id()) {
            continue;
        }
        if node.writes_to().iter().any(|r| *r.get() == sp) {
            match node.real_val_out().get(&Location::Register(sp)) {
                Value::InitialStackPointer(0) => continue,
                Value::InitialStackPointer(_) | Value::Const(_) | Value::Initial(_) => {
                    found.push((Rc::clone(&node), Origin::StackPointerMoved));
                    continue;
                }
                _ => all_moves_known = false,
            }
        }
        for prev in cfg.get_prevs(&node) {
            if in_func.contains(&prev.id()) {
                work.push(Rc::clone(prev));
            }
        }
    }
    sort_in_program_order(&mut found);
    SpOrigins {
        origins: found,
        all_moves_known,
    }
}

struct SpOrigins {
    origins: Vec<(Rc<CfgNode>, Origin)>,
    /// Whether every path's last move of sp is known exactly. If so, the
    /// origins found are certain.
    all_moves_known: bool,
}

/// Where each of `registers` may have lost its original value on the way
/// to `exit`.
fn origins_of_unrestored<'a>(
    cfg: &Cfg,
    func: &Function,
    exit: &CfgNode,
    registers: impl Iterator<Item = &'a RVRegister>,
    states: &mut HashMap<RVRegister, CopyStates>,
) -> HashMap<RVRegister, Vec<(Rc<CfgNode>, Origin)>> {
    let mut origins_of = HashMap::new();
    for reg in registers {
        if reg.is_stack_pointer() {
            origins_of.insert(*reg, sp_origins(cfg, func, exit).origins);
            continue;
        }
        let state = states
            .entry(*reg)
            .or_insert_with(|| copy_states(cfg, func, *reg));
        origins_of.insert(*reg, origins(cfg, func, *reg, exit, state));
    }
    origins_of
}

/// Attach the possible origins of each register in `registers` to `builder`.
fn with_origins(
    mut builder: DiagnosticBuilder,
    registers: &HashSet<RVRegister>,
    origins_of: &HashMap<RVRegister, Vec<(Rc<CfgNode>, Origin)>>,
) -> DiagnosticBuilder {
    for reg in registers.iter().sorted() {
        for (node, origin) in origins_of.get(reg).into_iter().flatten() {
            let description = match origin {
                Origin::Overwritten => format!("{reg} is overwritten here"),
                Origin::ReloadedWrongValue => format!(
                    "{reg} is reloaded here, but this stack slot does not hold its original value"
                ),
                Origin::MaybeOverwritten => {
                    format!("{reg} may not get its original value back here")
                }
                Origin::RestoredOnSomePaths => {
                    format!("{reg} is restored here on some paths only")
                }
                Origin::StackPointerMoved => {
                    format!("{reg} is moved here and not moved back before the return")
                }
            };
            builder = builder.related(description, node.as_raw_token());
        }
    }
    builder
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

    #[allow(clippy::too_many_lines)]
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        let registers_to_check = RVRegister::callee_saved_set();
        for func in cfg.get_all_functions() {
            let mut states: HashMap<RVRegister, CopyStates> = HashMap::new();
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
                            // If no path in this function moves sp, the value
                            // analysis lost it only because these instructions
                            // are shared with another function.
                            if !writes_on_paths_to(cfg, func, exit, reg) {
                                None
                            } else if let SpOrigins {
                                origins,
                                all_moves_known: true,
                            } = sp_origins(cfg, func, exit)
                            {
                                (!origins.is_empty()).then_some(NotRestored::OnSomePath)
                            } else {
                                Some(NotRestored::Maybe)
                            }
                        }
                        Value::UnknownConst | Value::Unknown => {
                            // The value analysis cannot name the value. Use the
                            // copies of the original value to tell how sure we are.
                            let copy = states
                                .entry(reg)
                                .or_insert_with(|| copy_states(cfg, func, reg))
                                .ins
                                .get(&exit.id())
                                .and_then(|c| c.get(&Location::Register(reg)).copied());
                            match copy {
                                None => Some(NotRestored::Definitely),
                                Some(Held {
                                    on_every_path: false,
                                    certain: true,
                                }) => Some(NotRestored::OnSomePath),
                                // Every path keeps the original value. The value
                                // analysis lost it only because these instructions
                                // are shared with another function.
                                Some(Held::KNOWN) => None,
                                Some(_) => Some(NotRestored::Maybe),
                            }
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
                let origins_of = origins_of_unrestored(
                    cfg,
                    func,
                    exit,
                    definite.iter().chain(&some_path).chain(&maybe),
                    &mut states,
                );
                if !definite.is_empty() {
                    let builder = DiagnosticBuilder::new(
                        "callee-saved-register-not-restored",
                        "Callee saved register is not restored",
                    )
                    .description(format!(
                        "Registers {} is/are not restored",
                        register_list(&definite)
                    ))
                    .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet);
                    errors.push(
                        with_origins(builder, &definite, &origins_of).is_error_on(exit.as_ref()),
                    );
                }
                if !some_path.is_empty() {
                    let builder = DiagnosticBuilder::new(
                        "callee-saved-register-not-restored-on-some-path",
                        "Callee saved register is not restored on at least one path",
                    )
                    .description(format!(
                        "Registers {} is/are overwritten and not restored on at least one \
                         path to this return",
                        register_list(&some_path)
                    ))
                    .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet);
                    errors.push(
                        with_origins(builder, &some_path, &origins_of).is_error_on(exit.as_ref()),
                    );
                }
                if !maybe.is_empty() {
                    let builder = DiagnosticBuilder::new(
                        "callee-saved-register-maybe-not-restored",
                        "Callee saved register may not be restored",
                    )
                    .description(format!(
                        "Registers {} is/are potentially not restored",
                        register_list(&maybe)
                    ))
                    .with_certainty(DiagnosticCertainty::MightBeTrue);
                    errors.push(
                        with_origins(builder, &maybe, &origins_of).is_warning_on(exit.as_ref()),
                    );
                }
            }
        }
    }
}
