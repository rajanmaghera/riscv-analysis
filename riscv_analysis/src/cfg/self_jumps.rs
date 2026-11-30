//! Find `jal ra` instructions that jump back into the function they are in.
//!
//! Students sometimes close a loop with `jal loop` (which is `jal ra, loop`) instead of
//! `j loop`. Taken as a call, it makes the loop head a function of its own: the loop body
//! then belongs to two functions, and the value analysis restarts at the loop head with a
//! fresh stack pointer, so the enclosing function's saved registers look lost.
//!
//! Such a `jal` is treated as a jump that writes ra (`JumpLink::as_jump`) when:
//! - its target is reachable from the entry of every function the `jal` is in, by the
//!   function's own control flow (not through calls), and is not that entry;
//! - the `jal` is reachable from its target, so it closes a loop; and
//! - every `jal ra` to that target satisfies both, so the target is not also called as a
//!   function from somewhere else, and the target is not the program entry or a function
//!   named on the command line.
//!
//! The link still overwrites ra, so a function that loops this way without saving ra is
//! still reported.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::parser::{
    InstructionProperties, LabelStringToken, ProgramEntryType, RVInstructionNode, RVRegister,
};

fn label_index(nodes: &[RVInstructionNode]) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        for label in node.label_names() {
            map.entry(label.to_string()).or_insert(i);
        }
    }
    map
}

/// Successors of each instruction within its function: calls fall through, and do not
/// enter the callee.
fn successors(nodes: &[RVInstructionNode], labels: &HashMap<String, usize>) -> Vec<Vec<usize>> {
    nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let mut next = Vec::new();
            if let Some(target) = node.jumps_to() {
                if let Some(&t) = labels.get(target.get().as_str()) {
                    next.push(t);
                }
            }
            let stops = node.is_return()
                || node.is_unconditional_jump()
                || matches!(node, RVInstructionNode::JumpLinkR(x) if x.rd == RVRegister::X0);
            if !stops && i + 1 < nodes.len() {
                next.push(i + 1);
            }
            next
        })
        .collect()
}

fn reachable(succ: &[Vec<usize>], start: usize) -> HashSet<usize> {
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(i) = queue.pop_front() {
        for &n in succ.get(i).into_iter().flatten() {
            if seen.insert(n) {
                queue.push_back(n);
            }
        }
    }
    seen
}

/// Mark the `jal ra` loop back-edges in `nodes` as jumps. Returns how many were marked.
pub fn mark_jumps_into_own_function(
    nodes: &mut [RVInstructionNode],
    predefined_call_names: Option<&HashSet<LabelStringToken>>,
    program_entry: &ProgramEntryType,
) -> usize {
    let mut marked = 0;
    // Marking one target can change which functions exist, so repeat until nothing changes.
    loop {
        let labels = label_index(nodes);
        let succ = successors(nodes, &labels);
        let protected: HashSet<String> = predefined_call_names
            .into_iter()
            .flatten()
            .map(|l| l.get().to_string())
            .chain(match program_entry {
                ProgramEntryType::LookForLabel(l) => Some(l.get().to_string()),
                _ => None,
            })
            .collect();

        // Function entries: call targets and the program entry.
        let mut calls: HashMap<usize, Vec<usize>> = HashMap::new(); // target -> call sites
        for (i, node) in nodes.iter().enumerate() {
            if let Some(target) = node.calls_to() {
                if let Some(&t) = labels.get(target.get().as_str()) {
                    calls.entry(t).or_default().push(i);
                }
            }
        }
        let mut entries: Vec<usize> = calls.keys().copied().collect();
        if matches!(program_entry, ProgramEntryType::FirstInstruction) && !nodes.is_empty() {
            entries.push(0);
        }
        if let ProgramEntryType::LookForLabel(l) = program_entry {
            if let Some(&i) = labels.get(l.get().as_str()) {
                entries.push(i);
            }
        }
        let bodies: HashMap<usize, HashSet<usize>> =
            entries.iter().map(|&e| (e, reachable(&succ, e))).collect();

        let mut to_mark = Vec::new();
        for (&target, sites) in &calls {
            let name_protected = nodes
                .get(target)
                .is_none_or(|n| n.label_names().any(|l| protected.contains(&l.to_string())));
            if name_protected {
                continue;
            }
            let from_target = reachable(&succ, target);
            let all_inside = sites.iter().all(|&site| {
                let owners: Vec<usize> = bodies
                    .iter()
                    .filter(|(&e, body)| e != target && body.contains(&site))
                    .map(|(&e, _)| e)
                    .collect();
                !owners.is_empty()
                    && owners
                        .iter()
                        .all(|e| bodies.get(e).is_some_and(|b| b.contains(&target)))
                    && from_target.contains(&site)
            });
            if all_inside {
                to_mark.extend(sites.iter().copied());
            }
        }
        if to_mark.is_empty() {
            return marked;
        }
        for i in to_mark {
            if let Some(RVInstructionNode::JumpLink(x)) = nodes.get_mut(i) {
                x.as_jump = true;
                marked += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::RVStringParser;

    fn marked(input: &str) -> Vec<usize> {
        let mut out = RVStringParser::parse_from_text(input);
        assert!(out.errors.is_empty());
        mark_jumps_into_own_function(&mut out.nodes, None, &ProgramEntryType::FirstInstruction);
        out.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, RVInstructionNode::JumpLink(x) if x.as_jump))
            .map(|(i, _)| i)
            .collect()
    }

    #[test]
    fn loop_closed_with_jal_is_a_jump() {
        let input = "main:\n jal f\n li a7, 10\n ecall\nf:\n li t0, 3\nloop:\n addi t0, t0, -1\n beqz t0, done\n jal loop\ndone:\n ret\n";
        assert_eq!(marked(input), vec![6]);
    }

    #[test]
    fn real_call_is_not_a_jump() {
        let input = "main:\n jal f\n jal f\n li a7, 10\n ecall\nf:\n ret\n";
        assert!(marked(input).is_empty());
    }

    #[test]
    fn helper_called_from_two_functions_is_not_a_jump() {
        // g's body is reached by f's loop, but main also calls g.
        let input = "main:\n jal f\n jal g\n li a7, 10\n ecall\nf:\n li t0, 1\ng:\n addi t0, t0, -1\n bnez t0, out\n jal g\nout:\n ret\n";
        assert!(marked(input).is_empty());
    }

    #[test]
    fn recursion_is_not_a_jump() {
        // f calls itself: the target is the function's own entry.
        let input = "main:\n jal f\n li a7, 10\n ecall\nf:\n addi sp, sp, -4\n sw ra, 0(sp)\n beqz a0, base\n addi a0, a0, -1\n jal f\nbase:\n lw ra, 0(sp)\n addi sp, sp, 4\n ret\n";
        assert!(marked(input).is_empty());
    }
}
