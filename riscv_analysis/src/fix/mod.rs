use std::rc::Rc;

use crate::{
    analysis::{Location, Value},
    cfg::{Cfg, CfgNode, Function},
    parser::{InstructionProperties, Position, RVRegister, Range},
    passes::DiagnosticLocation,
};
use itertools::Itertools;
use std::fmt::Write;

/// SUPPORT FOR STACK FIXES
///
/// On stack fix with an input function, we will:
/// - insert stack updates to entry
/// - find exit points of code, if there is one, insert stack updates
///
/// TODO if there are multiple exit points, convert to a single exit point by adding
///   a label in between
pub enum Manipulation {
    /// Insert text before the character at a given position
    ///
    /// (file, position, text, lines)
    Insert(uuid::Uuid, Position, String, usize),
    /// Replace the text in a given range
    ///
    /// (file, range, text)
    Replace(uuid::Uuid, Range, String),
}

impl Manipulation {
    #[must_use]
    pub fn line(&self) -> usize {
        match self {
            Manipulation::Insert(_, pos, _, _) => pos.zero_idx_line(),
            Manipulation::Replace(_, range, _) => range.start().zero_idx_line(),
        }
    }

    #[must_use]
    pub fn column(&self) -> usize {
        match self {
            Manipulation::Insert(_, pos, _, _) => pos.zero_idx_column(),
            Manipulation::Replace(_, range, _) => range.start().zero_idx_column(),
        }
    }

    #[must_use]
    pub fn raw_pos(&self) -> usize {
        match self {
            Manipulation::Insert(_, pos, _, _) => pos.raw_index(),
            Manipulation::Replace(_, range, _) => range.start().raw_index(),
        }
    }

    #[must_use]
    pub fn file(&self) -> uuid::Uuid {
        match self {
            Manipulation::Insert(file, _, _, _) | Manipulation::Replace(file, _, _) => *file,
        }
    }
}

/// Return the ranges of the function labels
///
/// This allows LSP servers to determine where we can mark
/// function actions.
#[must_use]
pub fn get_function_label_ranges(cfg: &Cfg) -> Vec<Range> {
    cfg.get_all_functions()
        .flat_map(|x| {
            x.labels()
                .iter()
                .map(DiagnosticLocation::range)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The stack frame size for saving `count` registers: one word each,
/// rounded up so that sp stays 16-byte aligned.
fn frame_size(count: usize) -> usize {
    (count * 4).div_ceil(16) * 16
}

/// Where to insert code that must run just before `node`, and whether the
/// inserted code needs to start on a new line.
///
/// Normally this is the start of the instruction's line. If a label shares
/// that line, the code goes after the label (right before the instruction),
/// so that jumps to the label still reach the inserted code.
fn insertion_point(node: &CfgNode) -> (Position, bool) {
    let start = *node.node().range().start();
    let label_on_line = node
        .labels()
        .iter()
        .any(|label| label.range().start().zero_idx_line() == start.zero_idx_line());
    if label_on_line {
        (start, true)
    } else {
        let mut line_start = start;
        line_start.decrement_to_beginning_of_line();
        (line_start, false)
    }
}

/// Insert `text` before `node`, at the point [`insertion_point`] picks.
/// `lines` is passed through as the insertion's line count.
fn insert_before(node: &CfgNode, text: &str, lines: usize) -> Manipulation {
    let (pos, new_line) = insertion_point(node);
    let text = if new_line {
        format!("\n{text}")
    } else {
        text.to_string()
    };
    Manipulation::Insert(node.node().file(), pos, text, lines)
}

/// Why the stack fix was not applied to a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixRefusal {
    /// At this return (1-based line), sp is not the value it had at the
    /// function entry, so the restores would read the wrong stack slots.
    UnbalancedStack(usize),
    /// This return (1-based line) also belongs to another function, so the
    /// restores would also run when that function returns.
    SharedReturn(usize),
    /// This instruction (1-based line) accesses memory at or above the entry
    /// sp, such as an argument passed on the stack. The new frame would move
    /// it to a different offset from sp.
    CallerFrameAccess(usize),
}

impl std::fmt::Display for FixRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FixRefusal::UnbalancedStack(line) => write!(
                f,
                "sp at the return on line {line} is not the same as at the entry"
            ),
            FixRefusal::SharedReturn(line) => write!(
                f,
                "the return on line {line} is also part of another function"
            ),
            FixRefusal::CallerFrameAccess(line) => write!(
                f,
                "line {line} accesses the stack at or above sp at the entry, \
                 which a new stack frame would shift"
            ),
        }
    }
}

fn line_of(node: &CfgNode) -> usize {
    node.node().range().start().zero_idx_line() + 1
}

/// Check that adding a frame at the entry and popping it at every return
/// keeps the function's behaviour.
fn check_fixable(func: &Function) -> Result<(), FixRefusal> {
    let sp = Location::Register(RVRegister::stack_pointer());
    let mut exits: Vec<_> = func.exits().iter().cloned().collect();
    exits.sort_by_key(|exit| line_of(exit));
    for exit in &exits {
        if exit.functions().len() > 1 {
            return Err(FixRefusal::SharedReturn(line_of(exit)));
        }
        if exit.real_val_in().get(&sp) != Value::InitialStackPointer(0) {
            return Err(FixRefusal::UnbalancedStack(line_of(exit)));
        }
    }
    for node in func.nodes().iter() {
        let Some((base, imm)) = node.node().uses_memory_location() else {
            continue;
        };
        let address = node.real_val_in().get(&Location::Register(base));
        if let (Value::InitialStackPointer(offset), Some(imm)) = (address, imm.value()) {
            if offset.saturating_add(imm) >= 0 {
                return Err(FixRefusal::CallerFrameAccess(line_of(node)));
            }
        }
    }
    Ok(())
}

/// Pick a label for the body of a function that is not used in the program.
fn unused_label(cfg: &Cfg, base: &str) -> String {
    let mut name = format!("{base}_body");
    let mut n = 1;
    while cfg.label_node_map.contains_key(&name) {
        n += 1;
        name = format!("{base}_body{n}");
    }
    name
}

/// Save the callee-saved registers that `func` writes at its entry and
/// restore them before each of its returns.
///
/// # Errors
///
/// Returns why the function was left alone when the inserted frame would
/// change what the function does.
pub fn fix_stack(cfg: &Cfg, func: &Rc<Function>) -> Result<Vec<Manipulation>, FixRefusal> {
    let entry = &func.entry();
    let exits = &func.exits();
    // sorted to make the output nicer
    let regs = func.to_save().into_iter().sorted().collect_vec();
    let count = regs.len();
    if count == 0 {
        return Ok(Vec::new());
    }
    check_fixable(func)?;
    let frame_size = frame_size(count);
    let entry_text = format!(
        "# save to stack\naddi sp, sp, -{}\n{}",
        frame_size,
        regs.iter()
            .enumerate()
            .fold(String::new(), |mut out, (i, reg)| {
                writeln!(out, "sw {}, {}(sp)", reg, i * 4).unwrap();
                out
            })
    );
    let exit_text = format!(
        "# restore from stack\n{}addi sp, sp, {}\n",
        regs.iter()
            .enumerate()
            .fold(String::new(), |mut out, (i, reg)| {
                writeln!(out, "lw {}, {}(sp)", reg, i * 4).unwrap();
                out
            }),
        frame_size
    );

    let offset = count + 4;

    let mut manipulations = Vec::new();

    // Jumps inside the function back to its entry label must not run the
    // prologue again. Give the original body a new label right after the
    // prologue and send those jumps there instead.
    let entry_labels: Vec<String> = entry
        .labels()
        .iter()
        .map(|label| label.get().to_string())
        .sorted()
        .collect();
    let internal_jumps: Vec<_> = func
        .nodes()
        .iter()
        .filter_map(|node| node.node().jumps_to())
        .filter(|target| entry_labels.contains(&target.get().to_string()))
        .collect();
    let mut entry_text = entry_text;
    if let (false, Some(base)) = (internal_jumps.is_empty(), entry_labels.first()) {
        let body = unused_label(cfg, base);
        writeln!(entry_text, "{body}:").unwrap();
        for target in internal_jumps {
            manipulations.push(Manipulation::Replace(
                entry.node().file(),
                target.range(),
                body.clone(),
            ));
        }
    }

    manipulations.push(insert_before(entry, &entry_text, offset));
    for exit in exits.iter() {
        manipulations.push(insert_before(exit, &exit_text, offset));
    }

    Ok(manipulations)
}

/// Apply insertions and replacements to the text of one file.
///
/// They are applied from the end of the text towards the start, so each one
/// is placed at the position it was computed for regardless of the order
/// they are given in. Insertions at the same position keep their relative
/// order. Replaced ranges must not overlap other manipulations.
///
/// # Panics
///
/// Panics if a position is past the end of `text`.
#[must_use]
pub fn apply_manipulations(text: &str, manipulations: &[Manipulation]) -> String {
    let mut sorted: Vec<(usize, &Manipulation)> = manipulations.iter().enumerate().collect();
    sorted.sort_by_key(|(order, m)| (std::cmp::Reverse(m.raw_pos()), std::cmp::Reverse(*order)));
    let mut out = text.to_string();
    for (_, manipulation) in sorted {
        match manipulation {
            Manipulation::Insert(_, pos, new_text, _) => {
                out.insert_str(byte_offset(text, pos), new_text);
            }
            Manipulation::Replace(_, range, new_text) => {
                out.replace_range(
                    byte_offset(text, range.start())..byte_offset(text, range.end()),
                    new_text,
                );
            }
        }
    }
    out
}

/// The byte offset in `text` of `position`, whose raw index counts characters.
fn byte_offset(text: &str, position: &Position) -> usize {
    text.char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(text.len()))
        .nth(position.raw_index())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(raw: usize, text: &str) -> Manipulation {
        Manipulation::Insert(uuid::Uuid::nil(), Position::new(0, 0, raw), text.into(), 1)
    }

    #[test]
    fn frame_is_16_byte_aligned() {
        assert_eq!(frame_size(1), 16);
        assert_eq!(frame_size(4), 16);
        assert_eq!(frame_size(5), 32);
    }

    #[test]
    fn positions_count_characters_not_bytes() {
        let text = "é\nb\nç\n";
        let range = Range::new(Position::new(2, 0, 4), Position::new(2, 1, 5));
        let edits = [
            insert(2, "X\n"),
            Manipulation::Replace(uuid::Uuid::nil(), range, "ü".into()),
            insert(6, "Y\n"),
        ];
        assert_eq!(apply_manipulations(text, &edits), "é\nX\nb\nü\nY\n");
    }

    #[test]
    fn applies_in_any_order() {
        let text = "a\nb\nc\n";
        let expected = "a\nX\nb\nY\nc\n";
        let forward = [insert(2, "X\n"), insert(4, "Y\n")];
        let backward = [insert(4, "Y\n"), insert(2, "X\n")];
        assert_eq!(apply_manipulations(text, &forward), expected);
        assert_eq!(apply_manipulations(text, &backward), expected);
    }

    #[test]
    fn keeps_order_at_same_position() {
        let text = "a\n";
        let fixes = [insert(0, "1\n"), insert(0, "2\n")];
        assert_eq!(apply_manipulations(text, &fixes), "1\n2\na\n");
    }
}
