use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use uuid::Uuid;

use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, CfgNode, Segment};
use crate::parser::{HasIdentity, InstructionProperties, MemoryAccess, RVRegister};
use crate::passes::{
    DiagnosticBuilder, DiagnosticCertainty, DiagnosticLocation, DiagnosticManager, LintPass,
};

/// Check for values stored below the stack pointer.
///
/// Memory below sp does not belong to anyone, so a call is allowed to
/// overwrite it. A value stored there and read back after a call may have
/// been lost. That read is reported, with the store and the call attached.
/// A store below sp that is not read back after a call gets a hint.
#[non_exhaustive]
pub struct StackBelowSpPass;
impl StackBelowSpPass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for StackBelowSpPass {
    fn default() -> Self {
        Self::new()
    }
}

/// The offset of sp from its value at the start of the function, before
/// `node` runs.
fn sp_offset(node: &CfgNode) -> Option<i32> {
    match node
        .real_val_in()
        .get(&Location::Register(RVRegister::stack_pointer()))
    {
        Value::InitialStackPointer(x) => Some(x),
        _ => None,
    }
}

/// The stack bytes a load or store accesses, if the value analysis knows
/// them.
fn stack_bytes(node: &CfgNode, access: Option<MemoryAccess>) -> Option<Range<i32>> {
    let MemoryAccess {
        base,
        imm: Some(imm),
        width,
    } = access?
    else {
        return None;
    };
    match node.real_val_in().get(&Location::Register(base)) {
        Value::InitialStackPointer(x) => {
            let start = x.wrapping_add(imm);
            Some(start..start.saturating_add(width))
        }
        _ => None,
    }
}

fn store_bytes(node: &CfgNode) -> Option<Range<i32>> {
    stack_bytes(node, node.node().store_access())
}

fn load_bytes(node: &CfgNode) -> Option<Range<i32>> {
    stack_bytes(node, node.node().load_access())
}

fn overlaps(a: &Range<i32>, b: &Range<i32>) -> bool {
    a.start < b.end && b.start < a.end
}

/// A read, after a call, of a value stored below sp.
struct ClobberedRead {
    load: Rc<CfgNode>,
    stores: Vec<Rc<CfgNode>>,
    calls: Vec<Rc<CfgNode>>,
}

impl LintPass for StackBelowSpPass {
    fn get_pass_name(&self) -> &'static str {
        "stack-below-sp"
    }

    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        let mut reads: HashMap<Uuid, ClobberedRead> = HashMap::new();
        let mut order: Vec<Uuid> = Vec::new();
        let mut unread_stores: Vec<Rc<CfgNode>> = Vec::new();

        for store in cfg.iter_source() {
            if store.segment() != Segment::Text {
                continue;
            }
            let (Some(bytes), Some(sp)) = (store_bytes(store), sp_offset(store)) else {
                continue;
            };
            if bytes.end > sp {
                continue;
            }

            // Walk forward from the store. The state is the first call
            // passed while the bytes were below sp, if any.
            let mut found = false;
            let mut seen: HashSet<(Uuid, Option<Uuid>)> = HashSet::new();
            let mut work: Vec<(Rc<CfgNode>, Option<Rc<CfgNode>>)> =
                cfg.get_nexts(store).map(|n| (Rc::clone(n), None)).collect();
            while let Some((node, call)) = work.pop() {
                if !seen.insert((node.id(), call.as_ref().map(|c| c.id()))) {
                    continue;
                }
                if let (Some(call), Some(read)) = (&call, load_bytes(&node)) {
                    if overlaps(&read, &bytes) {
                        let entry = reads.entry(node.id()).or_insert_with(|| {
                            order.push(node.id());
                            ClobberedRead {
                                load: Rc::clone(&node),
                                stores: Vec::new(),
                                calls: Vec::new(),
                            }
                        });
                        if !entry.stores.contains(store) {
                            entry.stores.push(Rc::clone(store));
                        }
                        if !entry.calls.contains(call) {
                            entry.calls.push(Rc::clone(call));
                        }
                        found = true;
                        continue;
                    }
                }
                // Another store to the same bytes replaces the value.
                if store_bytes(&node).is_some_and(|b| overlaps(&b, &bytes)) {
                    continue;
                }
                if node.is_return() {
                    continue;
                }
                let call = match call {
                    Some(c) => Some(c),
                    None if node.is_call()
                        && sp_offset(&node).is_some_and(|call_sp| bytes.start < call_sp) =>
                    {
                        Some(Rc::clone(&node))
                    }
                    None => None,
                };
                for next in cfg.get_nexts(&node) {
                    work.push((Rc::clone(next), call.clone()));
                }
            }
            if !found {
                unread_stores.push(Rc::clone(store));
            }
        }

        for id in order {
            let Some(read) = reads.get(&id) else {
                continue;
            };
            let mut builder = DiagnosticBuilder::new(
                "stack-value-overwritten-by-call",
                "Value below the stack pointer may be overwritten by a call",
            )
            .description(
                "This reads a value that was stored below sp, and a call made in between may \
                 have overwritten it. Allocate a frame (addi sp, sp, -N) before storing it.",
            )
            .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet);
            for store in &read.stores {
                builder = builder.related("Stored below sp here", store.as_raw_token());
            }
            for call in &read.calls {
                builder = builder.related("This call may overwrite it", call.as_raw_token());
            }
            errors.push(builder.is_warning_on(read.load.as_ref()));
        }

        for store in unread_stores {
            errors.push(
                DiagnosticBuilder::new(
                    "store-below-stack-pointer",
                    "Value stored below the stack pointer",
                )
                .description(
                    "Memory below sp can be overwritten by any call. Allocate a frame \
                         (addi sp, sp, -N) before storing values on the stack.",
                )
                .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                .is_hint_on(store.as_ref()),
            );
        }
    }
}
