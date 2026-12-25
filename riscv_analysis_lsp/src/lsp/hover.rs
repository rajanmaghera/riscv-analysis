use super::{same_uri, LSPFileReader, RangeInto};
use lsp_types::{Hover, HoverContents, MarkupContent, MarkupKind, Position};
use riscv_analysis::analysis::{Location, Value};
use riscv_analysis::cfg::{CfgNode, Function};
use riscv_analysis::parser::{
    InstructionProperties, ProgramEntryType, RVDocument, RVFileParser, RVRegister, With,
};
use riscv_analysis::passes::{DiagnosticLocation, Manager};
use riscv_analysis::reader::FileReader;

/// Describe the instruction at `position` in the document `uri`, where `roots`
/// are the documents that no other document includes.
///
/// Returns `None` if there is no instruction there, or nothing is known about it.
pub fn hover<'a>(
    docs: &[RVDocument],
    roots: impl IntoIterator<Item = &'a RVDocument>,
    uri: &str,
    position: Position,
) -> Option<Hover> {
    roots
        .into_iter()
        .find_map(|root| hover_from_root(docs, root, uri, position))
}

fn hover_from_root(
    docs: &[RVDocument],
    root: &RVDocument,
    uri: &str,
    position: Position,
) -> Option<Hover> {
    let mut parser = RVFileParser::new(LSPFileReader::new(docs.to_vec()));
    let parsed = parser.parse_from_file(&root.uri, false).ok()?;
    let instruction = parsed.nodes.iter().find(|node| {
        let range = node.range().to_range();
        (range.start..range.end).contains(&position)
            && parser
                .reader
                .get_filename(node.file())
                .is_some_and(|file| same_uri(&file, uri))
    })?;
    let cfg = Manager::gen_full_cfg(&parsed, None, &ProgramEntryType::FirstInstruction).ok()?;
    let node = cfg.iter_source().find(|node| node.node() == *instruction)?;
    let value = describe(node)?;
    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: Some(instruction.range().to_range()),
    })
}

fn describe(node: &CfgNode) -> Option<String> {
    let mut functions: Vec<String> = node
        .functions()
        .iter()
        .map(|function| describe_function(function, node))
        .collect();
    functions.sort();

    let values = known_values(node);
    let mut sections = Vec::new();
    if !functions.is_empty() {
        sections.push(functions.join("\n\n"));
    }
    if !values.is_empty() {
        sections.push(format!(
            "Known values before this instruction:\n{}",
            values.join("\n")
        ));
    }
    (!sections.is_empty()).then(|| sections.join("\n\n"))
}

fn describe_function(function: &Function, node: &CfgNode) -> String {
    let mut names: Vec<String> = function
        .labels()
        .iter()
        .map(|label| format!("`{label}`"))
        .collect();
    names.sort();
    let place = match (
        *function.entry() == *node,
        function.exits().iter().any(|exit| **exit == *node),
    ) {
        (true, true) => " (entry and exit point)",
        (true, false) => " (entry point)",
        (false, true) => " (exit point)",
        (false, false) => "",
    };
    format!("Function {}{place}", names.join(", "))
}

/// One Markdown list item for each register with a known value.
///
/// A register that still holds its value from entry is only listed if the
/// instruction reads it, as otherwise every untouched register would be.
fn known_values(node: &CfgNode) -> Vec<String> {
    let values = node.real_val_in();
    let reads: Vec<RVRegister> = node.reads_from().iter().map(With::get_cloned).collect();
    RVRegister::all()
        .into_iter()
        .filter(|register| *register != RVRegister::X0)
        .filter_map(|register| {
            let value = match values.get(&Location::Register(register)) {
                Value::Const(value) => format!("{value} (`{value:#x}`)"),
                Value::InitialStackPointer(0) => "`sp` on entry".to_string(),
                Value::InitialStackPointer(offset) => {
                    let sign = if offset < 0 { '-' } else { '+' };
                    format!("`sp` on entry {sign} {}", offset.unsigned_abs())
                }
                Value::Initial(source) if source != register || reads.contains(&register) => {
                    format!("`{source}` on entry")
                }
                Value::Initial(_) | Value::Unknown | Value::UnknownConst | Value::Undefined => {
                    return None
                }
            };
            Some(format!("- `{register}` = {value}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "file:///dir/main.s";

    fn doc(uri: &str, text: &str) -> RVDocument {
        RVDocument {
            uri: uri.to_string(),
            text: text.to_string(),
        }
    }

    fn hover_at(docs: &[RVDocument], uri: &str, line: u32, character: u32) -> Option<Hover> {
        hover(docs, &docs[..1], uri, Position { line, character })
    }

    fn text(hover: Option<Hover>) -> String {
        match hover.expect("there is a hover").contents {
            HoverContents::Markup(markup) => markup.value,
            other => panic!("expected markup, got {other:?}"),
        }
    }

    const PROGRAM: &str = "\
main:
    li a0, 5
    jal f
    li a7, 10
    ecall
f:
    addi sp, sp, -16
    li t0, -1
    mv t1, s0
    add a0, a0, t0
    addi sp, sp, 16
    ret
";

    #[test]
    fn shows_known_values_before_the_instruction() {
        let docs = [doc(MAIN, PROGRAM)];
        assert_eq!(
            text(hover_at(&docs, MAIN, 9, 5)),
            "Function `f`\n\nKnown values before this instruction:\n\
             - `sp` = `sp` on entry - 16\n\
             - `t0` = -1 (`0xffffffff`)\n\
             - `t1` = `s0` on entry"
        );
    }

    #[test]
    fn shows_function_entry_and_exit_points() {
        let docs = [doc(MAIN, PROGRAM)];
        assert!(text(hover_at(&docs, MAIN, 6, 4)).starts_with("Function `f` (entry point)\n"));
        let exit = text(hover_at(&docs, MAIN, 11, 4));
        assert!(exit.starts_with("Function `f` (exit point)\n"), "{exit}");
        assert!(exit.contains("- `ra` = `ra` on entry"), "{exit}");
    }

    #[test]
    fn an_instruction_in_no_function_shows_only_values() {
        let docs = [doc(MAIN, PROGRAM)];
        let main = text(hover_at(&docs, MAIN, 4, 4));
        assert!(!main.contains("Function"), "{main}");
        assert!(main.contains("- `a7` = 10 (`0xa`)"), "{main}");
    }

    #[test]
    fn covers_exactly_the_instruction() {
        let docs = [doc(MAIN, PROGRAM)];
        let range = hover_at(&docs, MAIN, 9, 17).unwrap().range.unwrap();
        assert_eq!((range.start.line, range.start.character), (9, 4));
        assert_eq!((range.end.line, range.end.character), (9, 18));
        assert!(hover_at(&docs, MAIN, 9, 18).is_none());
        assert!(hover_at(&docs, MAIN, 9, 3).is_none());
        assert!(hover_at(&docs, MAIN, 5, 0).is_none());
    }

    #[test]
    fn included_files_use_the_program_that_includes_them() {
        let included = "file:///dir/f.s";
        let docs = [
            doc(
                MAIN,
                "main:\n    jal f\n    li a7, 10\n    ecall\n.include \"f.s\"\n",
            ),
            doc(included, "f:\n    li a0, 1\n    ret\n"),
        ];
        let hovered = text(hover_at(&docs, included, 2, 4));
        assert!(
            hovered.starts_with("Function `f` (exit point)"),
            "{hovered}"
        );
        assert!(hovered.contains("- `a0` = 1 (`0x1`)"), "{hovered}");
    }

    #[test]
    fn unknown_document_has_no_hover() {
        assert!(hover_at(&[doc(MAIN, PROGRAM)], "file:///other.s", 1, 4).is_none());
    }
}
