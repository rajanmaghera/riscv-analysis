use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use uuid::Uuid;

use super::caller_frame_write::may_write_caller_frame;
use super::stack_below_sp::{load_bytes, overlaps, sp_offset, store_bytes};
use crate::analysis::{symbolically_execute, LocValueMap, Location, Value};
use crate::cfg::{Cfg, CfgNode, Segment};
use crate::parser::{HasIdentity, InstructionProperties, RVRegister};
use crate::passes::{
    DiagnosticBuilder, DiagnosticCertainty, DiagnosticLocation, DiagnosticManager, LintPass,
};

/// Point out where the analysis loses track of the stack.
///
/// These are not problems in the program. They mark the places after which
/// other diagnostics may be wrong or missing, so they are reported at the
/// information level, with codes that start with `analysis-limit-`:
///
/// - `analysis-limit-stack-pointer`: the offset of sp stops being known.
/// - `analysis-limit-store`: a store through an unknown address may
///   overwrite a value that was saved on the stack and is read back later.
///   Inside a function, `caller-frame-maybe-write` marks these stores.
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
        report_unknown_stores(cfg, errors);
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

/// Values that a store has to agree with to leave a stack word known. A store
/// that may overwrite the stack cannot agree with both.
const PROBES: [Value; 2] = [Value::Const(0), Value::Const(1)];

/// The registers that a store through an unknown address reads, with their
/// values, if the store may overwrite any word of the stack. A store to a
/// global through `%lo(symbol)` has an unknown immediate, but it is not a
/// store to the stack unless its base may be a stack address.
fn unknown_store_inputs(node: &CfgNode, val_in: &LocValueMap) -> Option<LocValueMap> {
    let access = node.node().store_access()?;
    let may_be_stack = match val_in.get(&Location::Register(access.base)) {
        Value::InitialStackPointer(_) if access.imm.is_some() => return None,
        Value::InitialStackPointer(_) | Value::Unknown => true,
        _ => false,
    };
    if access.imm.is_none() && !may_be_stack {
        return None;
    }
    let mut inputs = LocValueMap::new();
    for reg in node.reads_from() {
        let location = Location::Register(*reg.get());
        inputs.insert(&location, val_in.get(&location));
    }
    PROBES
        .into_iter()
        .any(|probe| forgets_value(node, &inputs, 0, probe))
        .then_some(inputs)
}

/// Whether running the store at `node` with `inputs` makes the analysis
/// forget `value` in the stack word at `offset`.
fn forgets_value(node: &CfgNode, inputs: &LocValueMap, offset: i32, value: Value) -> bool {
    let slot = Location::StackPointerOffset32(offset);
    let mut map = inputs.clone();
    map.insert(&slot, value);
    symbolically_execute(&mut map, &node.node());
    matches!(map.get(&slot), Value::Unknown | Value::UnknownConst)
}

/// What the search for unknown stores needs to know about one node.
struct Step {
    node: Rc<CfgNode>,
    /// The nodes after this one, last in the source first, so that a search
    /// that pops them visits them in the same order on every run.
    nexts: Vec<Uuid>,
    is_return: bool,
    stored: Option<Range<i32>>,
    loaded: Option<Range<i32>>,
    unknown_store: Option<LocValueMap>,
}

impl Step {
    fn new(cfg: &Cfg, node: &Rc<CfgNode>) -> Self {
        let mut nexts: Vec<&Rc<CfgNode>> = cfg.get_nexts(node).collect();
        nexts.sort_by_key(|next| Reverse(next.node().range()));
        Self {
            node: Rc::clone(node),
            nexts: nexts.into_iter().map(|next| next.id()).collect(),
            is_return: node.is_return(),
            stored: store_bytes(node),
            loaded: load_bytes(node),
            unknown_store: unknown_store_inputs(node, &node.real_val_in()),
        }
    }

    /// Whether a value saved in `bytes` is not followed past this node.
    fn ends_value(&self, bytes: &Range<i32>) -> bool {
        self.is_return || self.stored.as_ref().is_some_and(|b| overlaps(b, bytes))
    }
}

/// The unknown stores that are the first on some path from `save` to make
/// the analysis forget `value`, which `save` stored in `bytes`.
fn first_forgetting_stores<'a>(
    steps: &'a HashMap<Uuid, Step>,
    save: &Step,
    bytes: &Range<i32>,
    value: Value,
) -> Vec<&'a Step> {
    let mut found = Vec::new();
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut work = save.nexts.clone();
    while let Some(id) = work.pop() {
        if !seen.insert(id) {
            continue;
        }
        let step = steps.get(&id).unwrap();
        if step.ends_value(bytes) {
            continue;
        }
        if step
            .unknown_store
            .as_ref()
            .is_some_and(|inputs| forgets_value(&step.node, inputs, bytes.start, value))
        {
            found.push(step);
        } else {
            work.extend(&step.nexts);
        }
    }
    found
}

/// The first load after `store` that reads `bytes` back. If there is none,
/// the nodes that were searched are added to `unread`, and nodes that are
/// already there are not searched again.
fn read_back<'a>(
    steps: &'a HashMap<Uuid, Step>,
    store: &Step,
    bytes: &Range<i32>,
    unread: &mut HashSet<Uuid>,
) -> Option<&'a Step> {
    let mut searched: Vec<Uuid> = Vec::new();
    let mut work = store.nexts.clone();
    while let Some(id) = work.pop() {
        if !unread.insert(id) {
            continue;
        }
        searched.push(id);
        let step = steps.get(&id).unwrap();
        if step.loaded.as_ref().is_some_and(|b| overlaps(b, bytes)) {
            for reached in searched {
                unread.remove(&reached);
            }
            return Some(step);
        }
        if !step.ends_value(bytes) {
            work.extend(&step.nexts);
        }
    }
    None
}

/// Report each store through an unknown address that comes between saving a
/// value on the stack and reading it back. A store that is already reported
/// as a possible write into the caller's frame is not reported again.
fn report_unknown_stores(cfg: &Cfg, errors: &mut DiagnosticManager) {
    let steps: HashMap<Uuid, Step> = cfg
        .iter_source()
        .map(|node| (node.id(), Step::new(cfg, node)))
        .collect();
    let mut unreported: HashSet<Uuid> = steps
        .iter()
        .filter(|(_, step)| step.unknown_store.is_some() && !may_write_caller_frame(&step.node))
        .map(|(id, _)| *id)
        .collect();

    for node in cfg.iter_source() {
        if unreported.is_empty() {
            break;
        }
        let save = steps.get(&node.id()).unwrap();
        let Some(bytes) = &save.stored else {
            continue;
        };
        let value = node
            .real_val_out()
            .get(&Location::StackPointerOffset32(bytes.start));
        if node.segment() != Segment::Text
            || matches!(
                value,
                Value::Unknown | Value::UnknownConst | Value::Undefined
            )
        {
            continue;
        }

        let mut unread: HashSet<Uuid> = HashSet::new();
        for store in first_forgetting_stores(&steps, save, bytes, value) {
            if !unreported.contains(&store.node.id()) {
                continue;
            }
            let Some(read) = read_back(&steps, store, bytes, &mut unread) else {
                continue;
            };
            unreported.remove(&store.node.id());
            errors.push(
                DiagnosticBuilder::new(
                    "analysis-limit-store",
                    "Store may overwrite a value saved on the stack",
                )
                .description(
                    "The analysis cannot work out the address of this store, so it assumes that \
                     values saved on the stack may have changed. Checks that depend on them may \
                     be wrong or missing.",
                )
                .related("Value saved here", node.as_raw_token())
                .related("Read back here", read.node.as_raw_token())
                .with_certainty(DiagnosticCertainty::MightBeTrue)
                .is_information_on(store.node.as_ref()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::Manager;

    /// The zero-based lines of each store report: the store, the save and
    /// the read.
    fn store_reports(input: &str) -> Vec<Vec<usize>> {
        let parsed = RVStringParser::parse_from_text(input);
        assert_eq!(parsed.errors.len(), 0);
        let cfg =
            Manager::gen_full_cfg(&parsed, None, &ProgramEntryType::FirstInstruction).unwrap();
        let mut errors = DiagnosticManager::new();
        AnalysisLimitPass::new().run(&cfg, &mut errors);
        errors
            .iter()
            .filter(|e| e.get_error_code() == "analysis-limit-store")
            .map(|e| {
                std::iter::once(e.range())
                    .chain(e.related_items().into_iter().map(|item| item.range))
                    .map(|range| range.start().zero_idx_line())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn many_saves_and_unknown_stores_are_each_reported_once() {
        let mut input = String::from("main:\nla a4, tbl\nlw a1, 0(a4)\naddi sp, sp, -2000\n");
        for i in 0..250 {
            write!(input, "li t0, {}\nsw t0, {}(sp)\n", i + 2, i * 4).unwrap();
        }
        for i in 0..250 {
            write!(
                input,
                "add t1, sp, a1\nbeqz a1, L{i}\nsw a4, 0(t1)\nL{i}:\n"
            )
            .unwrap();
        }
        for i in 0..250 {
            write!(input, "lw t0, {}(sp)\nsw t0, 0(a4)\n", i * 4).unwrap();
        }
        input.push_str("li a7, 10\necall\n.data\ntbl: .word 0\n");
        assert_eq!(store_reports(&input).len(), 250);
    }

    #[test]
    fn first_read_in_the_source_is_attached() {
        let input = "main:\n\
            la a4, tbl\n\
            lw a1, 0(a4)\n\
            addi sp, sp, -16\n\
            li t0, 7\n\
            sw t0, 0(sp)\n\
            add t1, sp, a1\n\
            sw a4, 0(t1)\n\
            beqz a1, other\n\
            lw a0, 0(sp)\n\
            j done\n\
            other:\n\
            lw a0, 0(sp)\n\
            done:\n\
            li a7, 10\n\
            ecall\n\
            .data\n\
            tbl: .word 0\n";
        for _ in 0..20 {
            assert_eq!(store_reports(input), vec![vec![7, 5, 9]]);
        }
    }
}
