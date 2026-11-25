use std::rc::Rc;

use crate::{
    cfg::{Cfg, CfgNode, Function},
    parser::{InstructionProperties, Position, Range},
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
#[must_use] pub fn get_function_label_ranges(cfg: &Cfg) -> Vec<Range> {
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

#[must_use]
pub fn fix_stack(cfg: &Cfg, func: &Rc<Function>) -> Vec<Manipulation> {
    // go to the beginning of the function
    let entry = &func.entry();
    let exits = &func.exits();
    // sorted to make the output nicer
    let regs = func.to_save().into_iter().sorted().collect_vec();
    let count = regs.len();
    if count == 0 {
        return Vec::new();
    }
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

    let (entry_pos, new_line) = insertion_point(entry);
    let entry_text = if new_line {
        format!("\n{entry_text}")
    } else {
        entry_text
    };
    manipulations.push(Manipulation::Insert(
        entry.node().file(),
        entry_pos,
        entry_text,
        offset,
    ));

    for exit in exits.iter() {
        let (exit_pos, new_line) = insertion_point(exit);
        let text = if new_line {
            format!("\n{exit_text}")
        } else {
            exit_text.clone()
        };
        manipulations.push(Manipulation::Insert(
            exit.node().file(),
            exit_pos,
            text,
            offset,
        ));
    }

    manipulations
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
/// Panics if a position is past the end of `text` or not on a character
/// boundary.
#[must_use]
pub fn apply_manipulations(text: &str, manipulations: &[Manipulation]) -> String {
    let mut sorted: Vec<(usize, &Manipulation)> = manipulations.iter().enumerate().collect();
    sorted.sort_by_key(|(order, m)| (std::cmp::Reverse(m.raw_pos()), std::cmp::Reverse(*order)));
    let mut out = text.to_string();
    for (_, manipulation) in sorted {
        match manipulation {
            Manipulation::Insert(_, pos, new_text, _) => {
                out.insert_str(pos.raw_index(), new_text);
            }
            Manipulation::Replace(_, range, new_text) => {
                out.replace_range(range.start().raw_index()..range.end().raw_index(), new_text);
            }
        }
    }
    out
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
