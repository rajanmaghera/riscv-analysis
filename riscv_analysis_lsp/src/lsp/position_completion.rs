use lsp_types::{CompletionItem, Position};
use riscv_analysis::parser::{RVDocument, RVInst, RVRegister};
use riscv_analysis::reader::FileReaderError;

use super::label_completion::label_completions;
use super::{same_uri, RVCompletionItem};

/// The completions for the word that ends at `position` in the document at
/// `uri`.
pub fn completions_at(
    docs: &[RVDocument],
    uri: &str,
    position: Position,
) -> Result<Vec<CompletionItem>, FileReaderError> {
    let mut docs = docs.to_vec();
    let doc = docs
        .iter_mut()
        .find(|doc| same_uri(&doc.uri, uri))
        .ok_or(FileReaderError::InternalFileNotFound)?;

    let line_number = usize::try_from(position.line).map_err(|_| FileReaderError::Unexpected)?;
    let mut lines: Vec<&str> = doc.text.split('\n').collect();
    let line = lines
        .get_mut(line_number)
        .ok_or(FileReaderError::Unexpected)?;
    *line = line
        .rfind(':')
        .map_or("", |colon| line.split_at(colon + 1).0);
    doc.text = lines.join("\n");

    let mut items = label_completions(&docs, uri)?;
    items.extend(RVRegister::all().into_iter().map(RVCompletionItem::from));
    items.extend(RVInst::all().into_iter().map(RVCompletionItem::from));
    Ok(items.into_iter().map(CompletionItem::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::CompletionItemKind;

    #[test]
    fn an_unfinished_line_keeps_the_label_on_the_next_one() {
        let docs = [RVDocument {
            uri: "file:///a.s".to_string(),
            text: "main:\n  call helper\nstart: call \nhelper:\n  ret\n".to_string(),
        }];
        let items: Vec<_> = completions_at(&docs, "file:///a.s", Position::new(2, 12))
            .unwrap()
            .into_iter()
            .map(|item| (item.label, item.kind.unwrap()))
            .take(3)
            .collect();
        assert_eq!(
            items,
            vec![
                ("helper".to_string(), CompletionItemKind::FUNCTION),
                ("main".to_string(), CompletionItemKind::REFERENCE),
                ("start".to_string(), CompletionItemKind::REFERENCE),
            ]
        );
    }
}
