//! Code actions that insert the stack code `rva fix` inserts.

use lsp_types::{CodeAction, CodeActionKind, Position, Range, TextEdit, Uri, WorkspaceEdit};
use riscv_analysis::cfg::{Cfg, Function};
use riscv_analysis::fix::{fix_stack, Manipulation};
use riscv_analysis::lints::CalleeSavedRegisterPass;
use riscv_analysis::parser::{Position as SourcePosition, ProgramEntryType, RVFileParser};
use riscv_analysis::passes::{DiagnosticLocation, DiagnosticManager, LintPass, Manager};
use riscv_analysis::reader::{FileReader, FileReaderError};
use std::collections::HashMap;
use std::rc::Rc;
use std::str::FromStr;

use super::{same_uri, LSPFileReader};

/// The stack fixes for the functions on the lines of `range` in the document
/// `uri`, when the program starting at `root` is analysed.
///
/// A function gets an action if it does not restore a callee-saved register,
/// and if `rva fix` would agree to change it.
pub fn stack_fix_actions(
    reader: LSPFileReader,
    root: &str,
    uri: &str,
    range: Range,
) -> Result<Vec<CodeAction>, FileReaderError> {
    let mut parser = RVFileParser::new(reader);
    let parsed = parser.parse_from_file(root, false)?;
    if !parsed.errors.is_empty() {
        return Ok(Vec::new());
    }
    let Ok(cfg) = Manager::gen_full_cfg(&parsed, None, &ProgramEntryType::FirstInstruction) else {
        return Ok(Vec::new());
    };
    let mut unrestored = DiagnosticManager::new();
    CalleeSavedRegisterPass::new().run(&cfg, &mut unrestored);

    let mut functions: Vec<_> = cfg
        .get_all_functions()
        .filter(|func| is_on_lines(func, &parser.reader, uri, range))
        .filter(|func| is_flagged(func, &unrestored))
        .collect();
    functions.sort_by_key(|func| func.entry().range().start().raw_index());
    Ok(functions
        .into_iter()
        .filter_map(|func| stack_fix_action(&cfg, func, &parser.reader))
        .collect())
}

fn is_on_lines(func: &Function, reader: &LSPFileReader, uri: &str, range: Range) -> bool {
    let on_lines = |item: &dyn DiagnosticLocation| {
        let line = to_u32(item.range().start().zero_idx_line());
        (range.start.line..=range.end.line).contains(&line)
            && reader
                .get_filename(item.file())
                .is_some_and(|name| same_uri(&name, uri))
    };
    func.labels().iter().any(|label| on_lines(label))
        || func.nodes().iter().any(|node| on_lines(&node.node()))
}

fn is_flagged(func: &Function, unrestored: &DiagnosticManager) -> bool {
    func.exits().iter().any(|exit| {
        unrestored
            .iter()
            .any(|item| item.file() == exit.file() && item.range() == exit.range())
    })
}

fn stack_fix_action(cfg: &Cfg, func: &Rc<Function>, reader: &LSPFileReader) -> Option<CodeAction> {
    let mut manipulations = fix_stack(cfg, func).ok()?;
    if manipulations.is_empty() {
        return None;
    }
    manipulations.sort_by_key(Manipulation::raw_pos);

    let mut changes: HashMap<Uri, Vec<TextEdit>> = HashMap::new();
    for manipulation in &manipulations {
        let doc = reader.file_uris.get(&manipulation.file()).unwrap();
        changes
            .entry(Uri::from_str(&doc.uri).unwrap())
            .or_default()
            .push(to_text_edit(manipulation, &doc.text));
    }

    let mut registers: Vec<_> = func.to_save().into_iter().collect();
    registers.sort();
    let registers: Vec<String> = registers.iter().map(ToString::to_string).collect();
    let mut names: Vec<String> = func.labels().iter().map(|l| l.get().to_string()).collect();
    names.sort();
    Some(CodeAction {
        title: format!(
            "Save and restore {} in {}",
            registers.join(", "),
            names.join(", ")
        ),
        kind: Some(CodeActionKind::QUICKFIX),
        edit: Some(WorkspaceEdit::new(changes)),
        ..CodeAction::default()
    })
}

fn to_text_edit(manipulation: &Manipulation, text: &str) -> TextEdit {
    match manipulation {
        Manipulation::Insert(_, position, new_text, _) => {
            let position = to_utf16_position(text, position);
            TextEdit::new(Range::new(position, position), new_text.clone())
        }
        Manipulation::Replace(_, range, new_text) => TextEdit::new(
            Range::new(
                to_utf16_position(text, range.start()),
                to_utf16_position(text, range.end()),
            ),
            new_text.clone(),
        ),
    }
}

/// The LSP position of `position` in `text`. LSP columns count UTF-16 code
/// units, and the parser's count characters.
fn to_utf16_position(text: &str, position: &SourcePosition) -> Position {
    let line = text.split('\n').nth(position.zero_idx_line()).unwrap();
    let character = line
        .chars()
        .take(position.zero_idx_column())
        .map(char::len_utf16)
        .sum();
    Position::new(to_u32(position.zero_idx_line()), to_u32(character))
}

fn to_u32(n: usize) -> u32 {
    n.try_into().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use riscv_analysis::parser::RVDocument;

    const MAIN: &str = "file:///dir/main.s";

    fn actions_in(docs: &[(&str, &str)], uri: &str, line: u32) -> Vec<CodeAction> {
        let docs = docs
            .iter()
            .map(|(doc_uri, text)| RVDocument {
                uri: (*doc_uri).to_string(),
                text: (*text).to_string(),
            })
            .collect();
        let cursor = Position::new(line, 0);
        stack_fix_actions(
            LSPFileReader::new(docs),
            MAIN,
            uri,
            Range::new(cursor, cursor),
        )
        .unwrap()
    }

    fn actions(text: &str, line: u32) -> Vec<CodeAction> {
        actions_in(&[(MAIN, text)], MAIN, line)
    }

    fn edits(action: &CodeAction, uri: &str) -> Vec<TextEdit> {
        let changes = action.edit.clone().unwrap().changes.unwrap();
        assert_eq!(changes.len(), 1);
        changes[&Uri::from_str(uri).unwrap()].clone()
    }

    fn insert(line: u32, character: u32, text: &str) -> TextEdit {
        let position = Position::new(line, character);
        TextEdit::new(Range::new(position, position), text.to_string())
    }

    const SAVE_S0: &str = "# save to stack\naddi sp, sp, -16\nsw s0, 0(sp)\n";
    const RESTORE_S0: &str = "# restore from stack\nlw s0, 0(sp)\naddi sp, sp, 16\n";

    const UNSAVED: &str = "\
main:
    jal f
    li a7, 10
    ecall
f:
    li s0, 1
    mv a0, s0
    ret
";

    #[test]
    fn saves_at_the_entry_and_restores_at_the_return() {
        let actions = actions(UNSAVED, 4);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].title, "Save and restore s0 in f");
        assert_eq!(actions[0].kind, Some(CodeActionKind::QUICKFIX));
        assert_eq!(
            edits(&actions[0], MAIN),
            [insert(5, 0, SAVE_S0), insert(7, 0, RESTORE_S0)]
        );
    }

    #[test]
    fn is_offered_on_every_line_of_the_function_only() {
        for line in 0..4 {
            assert_eq!(actions(UNSAVED, line), []);
        }
        for line in 4..8 {
            assert_eq!(actions(UNSAVED, line).len(), 1);
        }
    }

    #[test]
    fn is_not_offered_when_registers_are_already_restored() {
        let text = "\
main:
    jal f
    li a7, 10
    ecall
f:
    addi sp, sp, -16
    sw s0, 0(sp)
    li s0, 1
    mv a0, s0
    lw s0, 0(sp)
    addi sp, sp, 16
    ret
";
        assert_eq!(actions(text, 4), []);
    }

    #[test]
    fn is_not_offered_when_the_fix_is_refused() {
        let text = "\
main:
    jal f
    li a7, 10
    ecall
f:
    li s0, 1
    lw a0, 0(sp)
    add a0, a0, s0
    ret
";
        assert_eq!(actions(text, 4), []);
    }

    #[test]
    fn is_not_offered_when_the_program_has_parse_errors() {
        assert_eq!(actions(&format!("{UNSAVED}    addi a0,\n"), 4), []);
    }

    #[test]
    fn columns_count_utf16_code_units() {
        let text = "\
main:
    li a0, 3
    jal f
    li a7, 10
    ecall
f:  addi s0, a0, -1
    mv a0, s0
    bnez a0, f # 🎉
    ret
";
        let actions = actions(text, 5);
        assert_eq!(
            edits(&actions[0], MAIN),
            [
                insert(5, 4, &format!("\n{SAVE_S0}f_body:\n")),
                TextEdit::new(
                    Range::new(Position::new(7, 13), Position::new(7, 14)),
                    "f_body".to_string()
                ),
                insert(8, 0, RESTORE_S0),
            ]
        );
        assert_eq!(
            to_utf16_position("a\né🎉b", &SourcePosition::new(1, 2, 4)),
            Position::new(1, 3)
        );
    }

    #[test]
    fn edits_the_included_file_that_has_the_function() {
        let main = ".include \"my lib.s\"\n";
        let docs = [
            (MAIN, format!("main:\n jal f\n li a7, 10\n ecall\n{main}")),
            (
                "file:///dir/my%20lib.s",
                "f:\n li s0, 1\n ret\n".to_string(),
            ),
        ];
        let docs: Vec<_> = docs
            .iter()
            .map(|(doc_uri, text)| (*doc_uri, &**text))
            .collect();
        assert_eq!(actions_in(&docs, MAIN, 1), []);
        let actions = actions_in(&docs, "file:///dir/my%20lib.s", 1);
        assert_eq!(
            edits(&actions[0], "file:///dir/my%20lib.s"),
            [insert(1, 0, SAVE_S0), insert(2, 0, RESTORE_S0)]
        );
    }

    fn assert_edits_both_files(blank_lines: u32) {
        let lib_uri = "file:///dir/b.s";
        let main = "main:\n jal f\n li a7, 10\n ecall\nf:\n li s0, 1\n.include \"b.s\"";
        let lib = format!(
            "{} addi a0, a0, -1\n mv t1, s0\n bnez a0, f\n ret",
            "\n".repeat(blank_lines as usize)
        );
        let actions = actions_in(&[(MAIN, main), (lib_uri, &lib)], MAIN, 4);
        assert_eq!(actions.len(), 1);
        let changes = actions[0].edit.clone().unwrap().changes.unwrap();
        let jump = blank_lines + 2;
        assert_eq!(
            changes,
            HashMap::from([
                (
                    Uri::from_str(MAIN).unwrap(),
                    vec![insert(5, 0, &format!("{SAVE_S0}f_body:\n"))]
                ),
                (
                    Uri::from_str(lib_uri).unwrap(),
                    vec![
                        TextEdit::new(
                            Range::new(Position::new(jump, 10), Position::new(jump, 11)),
                            "f_body".to_string()
                        ),
                        insert(jump + 1, 0, RESTORE_S0),
                    ]
                ),
            ])
        );
    }

    #[test]
    fn edits_every_file_a_function_spans() {
        assert_edits_both_files(0);
    }

    #[test]
    fn edits_an_included_file_longer_than_the_one_including_it() {
        assert_edits_both_files(10);
    }
}
