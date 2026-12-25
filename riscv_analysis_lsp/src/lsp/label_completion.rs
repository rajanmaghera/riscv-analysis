use std::collections::BTreeSet;

use riscv_analysis::parser::{InstructionProperties, LabelString, RVDocument, RVFileParser};
use riscv_analysis::reader::FileReaderError;

use super::{resolve_include, same_uri, LSPFileReader, RVCompletionItem};

/// The labels defined in the document at `uri` and in the files it includes.
/// A label that some instruction in those files calls is a function label.
pub fn label_completions(
    docs: &[RVDocument],
    uri: &str,
) -> Result<Vec<RVCompletionItem>, FileReaderError> {
    let mut parser = RVFileParser::new(LSPFileReader::new(docs.to_vec()));
    let mut defined = BTreeSet::new();
    let mut called = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut pending = vec![uri.to_string()];

    while let Some(next) = pending.pop() {
        let Some(doc) = docs.iter().find(|doc| same_uri(&doc.uri, &next)) else {
            continue;
        };
        if !visited.insert(&doc.uri) {
            continue;
        }
        let parsed = parser.parse_from_file(&doc.uri, true)?;
        defined.extend(
            parsed
                .all_defined_labels
                .iter()
                .map(|label| label.get().to_string()),
        );
        called.extend(
            parsed
                .nodes
                .iter()
                .filter_map(InstructionProperties::calls_to)
                .map(|label| label.get().to_string()),
        );
        pending.extend(
            parsed
                .include_strings
                .iter()
                .filter_map(|include| resolve_include(&doc.uri, include.get())),
        );
    }

    Ok(defined
        .into_iter()
        .map(|name| {
            if called.contains(&name) {
                RVCompletionItem::FunctionLabel(LabelString::new(name))
            } else {
                RVCompletionItem::Label(LabelString::new(name))
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{CompletionItem, CompletionItemKind};

    fn labels(docs: &[(&str, &str)], uri: &str) -> Vec<(String, CompletionItemKind)> {
        let docs: Vec<RVDocument> = docs
            .iter()
            .map(|(name, text)| RVDocument {
                uri: (*name).to_string(),
                text: (*text).to_string(),
            })
            .collect();
        label_completions(&docs, uri)
            .unwrap()
            .into_iter()
            .map(CompletionItem::from)
            .map(|item| (item.label, item.kind.unwrap()))
            .collect()
    }

    #[test]
    fn called_labels_are_functions() {
        let text = "main:\n  call helper\nloop:\n  j loop\nhelper:\n  ret\n";
        assert_eq!(
            labels(&[("file:///a.s", text)], "file:///a.s"),
            vec![
                ("helper".to_string(), CompletionItemKind::FUNCTION),
                ("loop".to_string(), CompletionItemKind::REFERENCE),
                ("main".to_string(), CompletionItemKind::REFERENCE),
            ]
        );
    }

    #[test]
    fn included_files_add_labels_even_in_a_cycle() {
        let docs = [
            (
                "file:///my%20dir/a.s",
                ".include \"b.s\"\nmain:\n  call helper\n",
            ),
            ("file:///my%20dir/b.s", ".include \"a.s\"\nhelper:\n  ret\n"),
            ("file:///my%20dir/other.s", "unrelated:\n  ret\n"),
        ];
        assert_eq!(
            labels(&docs, "file:///my%20dir/a.s"),
            vec![
                ("helper".to_string(), CompletionItemKind::FUNCTION),
                ("main".to_string(), CompletionItemKind::REFERENCE),
            ]
        );
    }
}
