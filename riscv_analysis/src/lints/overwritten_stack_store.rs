use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use uuid::Uuid;

use crate::analysis::{Location, Value};
use crate::cfg::{Cfg, CfgNode, Segment};
use crate::parser::{
    HasIdentity, InstructionProperties, MemoryAccess, RVInstructionNode, RVRegister,
};
use crate::passes::{
    DiagnosticBuilder, DiagnosticCertainty, DiagnosticLocation, DiagnosticManager, LintPass,
};

/// Check for stack values that are overwritten before they are read.
///
/// A store is reported when every path from it reaches another store to the
/// same bytes, and nothing on the way may read them. Calls, environment calls,
/// jumps through a register, loads from an address that is not known,
/// instructions that save a stack address somewhere and statements that failed
/// to parse are all taken to read the value.
#[non_exhaustive]
pub struct OverwrittenStackStorePass;
impl OverwrittenStackStorePass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for OverwrittenStackStorePass {
    fn default() -> Self {
        Self::new()
    }
}

/// The stack bytes that an access touches, relative to sp at the start of the
/// function, if the value analysis knows them.
fn stack_bytes(node: &CfgNode, access: MemoryAccess) -> Option<Range<i32>> {
    let Value::InitialStackPointer(x) = node.real_val_in().get(&Location::Register(access.base))
    else {
        return None;
    };
    let start = x.checked_add(access.imm?)?;
    Some(start..start.checked_add(access.width)?)
}

fn store_bytes(node: &CfgNode) -> Option<Range<i32>> {
    stack_bytes(node, node.node().store_access()?)
}

fn may_hold_stack_address(node: &CfgNode, register: RVRegister) -> bool {
    matches!(
        node.real_val_in().get(&Location::Register(register)),
        Value::InitialStackPointer(_) | Value::Unknown
    )
}

fn may_read(node: &CfgNode, bytes: &Range<i32>) -> bool {
    let instruction = node.node();
    if let Some(access) = instruction.load_access() {
        return stack_bytes(node, access)
            .is_none_or(|read| read.start < bytes.end && bytes.start < read.end);
    }
    match instruction {
        RVInstructionNode::Basic(_) | RVInstructionNode::JumpLinkR(_) => true,
        RVInstructionNode::JumpLink(jump) => jump.rd != RVRegister::X0,
        RVInstructionNode::Store(store) => may_hold_stack_address(node, *store.rs2.get()),
        RVInstructionNode::Csr(csr) => may_hold_stack_address(node, *csr.rs1.get()),
        _ => false,
    }
}

/// Whether `node` can jump to a label outside the program, such as a tail call
/// to an external function.
fn leaves_program(cfg: &Cfg, node: &CfgNode) -> bool {
    node.jumps_to().is_some_and(|label| {
        !cfg.get_nexts(node)
            .any(|next| next.labels().contains(&label))
    })
}

/// The stores that overwrite the value `store` puts in `bytes`, if it is
/// overwritten on every path before anything may read it.
fn overwriting_stores(cfg: &Cfg, store: &Rc<CfgNode>, bytes: &Range<i32>) -> Option<HashSet<Uuid>> {
    let mut overwrites = HashSet::new();
    let mut seen = HashSet::new();
    let mut work = vec![Rc::clone(store)];
    while let Some(node) = work.pop() {
        if cfg.get_nexts(&node).len() == 0 || leaves_program(cfg, &node) {
            return None;
        }
        for next in cfg.get_nexts(&node) {
            if next.id() == store.id() || next.is_any_entry() || cfg.follows_unparsed(next) {
                return None;
            }
            if store_bytes(next).as_ref() == Some(bytes) {
                overwrites.insert(next.id());
            } else if may_read(next, bytes) {
                return None;
            } else if seen.insert(next.id()) {
                work.push(Rc::clone(next));
            }
        }
    }
    (!overwrites.is_empty()).then_some(overwrites)
}

impl LintPass for OverwrittenStackStorePass {
    fn get_pass_name(&self) -> &'static str {
        "overwritten-stack-store"
    }

    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for store in cfg.iter_source() {
            if store.segment() != Segment::Text {
                continue;
            }
            let Some(bytes) = store_bytes(store) else {
                continue;
            };
            let Some(overwrites) = overwriting_stores(cfg, store, &bytes) else {
                continue;
            };
            let builder = DiagnosticBuilder::new(
                "overwritten-stack-store",
                "Stack value is overwritten before it is read",
            )
            .description(
                "Every path from this store reaches another store to the same stack location \
                 before the value is read, so this store has no effect. Remove it, or check \
                 that both stores use the right offset.",
            )
            .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet);
            let builder = cfg
                .iter_source()
                .filter(|node| overwrites.contains(&node.id()))
                .fold(builder, |builder, node| {
                    builder.related("Overwritten here", node.as_raw_token())
                });
            errors.push(builder.is_warning_on(store.as_ref()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::Manager;

    fn reported(between_stores: &str, after_stores: &str, parse_errors: usize) -> Vec<String> {
        let input = format!(
            ".text\nmain:\njal f\nli a0, 0\nli a7, 93\necall\nf:\naddi sp, sp, -16\n\
             sw a0, 0(sp)\n{between_stores}sw a1, 0(sp)\n{after_stores}lw a0, 0(sp)\n\
             addi sp, sp, 16\nret\n"
        );
        let parser_output = RVStringParser::parse_from_text(&input);
        assert_eq!(parser_output.errors.len(), parse_errors);
        let cfg = Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction)
            .unwrap();
        OverwrittenStackStorePass::new()
            .run_single_pass_along_cfg(&cfg)
            .iter()
            .map(DiagnosticLocation::raw_text)
            .collect()
    }

    #[test]
    fn unparsed_statement_between_the_stores_may_read_the_value() {
        const NOTHING: [&str; 0] = [];
        let amoadd = "amoadd.w t1, t0, (sp)\n";
        assert_eq!(reported(amoadd, "", 1), NOTHING);
        let after_a_branch = format!("beqz a1, skip\n{amoadd}skip:\n");
        assert_eq!(reported(&after_a_branch, "", 1), NOTHING);
    }

    #[test]
    fn unparsed_statement_after_the_overwrite_does_not_hide_it() {
        assert_eq!(reported("", "", 0), ["sw a0, 0(sp)"]);
        assert_eq!(reported("", "amoadd.w t1, t0, (sp)\n", 1), ["sw a0, 0(sp)"]);
    }
}
