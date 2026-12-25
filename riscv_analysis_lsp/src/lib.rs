mod lsp;
use lsp::{
    completions_at, hover, resolve_include, same_uri, LSPDiag, LSPFileReader, LSPRVDiagnostic,
    LSPRVSingleDiagnostic,
};
use lsp_types::{Diagnostic, Position};
use riscv_analysis::parser::{CanGetURIString, ProgramEntryType, RVDocument, RVFileParser};
use riscv_analysis::reader::FileReader;
use serde_wasm_bindgen::to_value;
use std::collections::{HashMap, HashSet};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn riscv_get_completions(
    docs: JsValue,
    uri: &str,
    line: u32,
    character: u32,
) -> Result<JsValue, JsError> {
    let docs: Vec<RVDocument> = serde_wasm_bindgen::from_value(docs)?;
    let items = completions_at(&docs, uri, Position::new(line, character))
        .map_err(|err| JsError::new(&format!("unable to complete in {uri}: {err}")))?;
    Ok(to_value(&items)?)
}

trait FileReading {
    fn get_imports(&mut self, base: &str) -> HashSet<String>;
}

impl<T> FileReading for RVFileParser<T>
where
    T: CanGetURIString + Clone + FileReader,
{
    /// Return the imported files of a file
    fn get_imports(&mut self, base: &str) -> HashSet<String> {
        if let Ok(parse) = self.parse_from_file(base, true) {
            parse
                .include_strings
                .iter()
                .map(riscv_analysis::parser::With::get_cloned)
                .collect()
        } else {
            HashSet::new()
        }
    }
}

#[wasm_bindgen]
pub fn riscv_get_diagnostics(docs: JsValue) -> Result<JsValue, JsError> {
    let docs: Vec<RVDocument> = serde_wasm_bindgen::from_value(docs)?;

    let mut errs = Vec::new();
    for doc in root_docs(&docs) {
        let mut parser = RVFileParser::new(LSPFileReader::new(docs.clone()));
        let items = parser
            .run(&doc.uri, &ProgramEntryType::FirstInstruction)
            .map_err(|err| JsError::new(&format!("unable to read {}: {err}", doc.uri)))?;
        errs.extend(items.iter().map(|item| item.to_lsp_diag(&parser)));
    }

    let errs = diagnostics_by_uri(&docs, errs)
        .into_iter()
        .map(|(uri, diagnostics)| LSPRVDiagnostic { uri, diagnostics })
        .collect::<Vec<_>>();

    Ok(to_value(&errs)?)
}

#[wasm_bindgen]
pub fn riscv_get_hover(docs: JsValue, uri: &str, position: JsValue) -> Result<JsValue, JsError> {
    let docs: Vec<RVDocument> = serde_wasm_bindgen::from_value(docs)?;
    let position: Position = serde_wasm_bindgen::from_value(position)?;
    Ok(to_value(&hover(&docs, root_docs(&docs), uri, position))?)
}

fn root_docs(docs: &[RVDocument]) -> Vec<&RVDocument> {
    let imported = imported_files(docs);
    docs.iter()
        .filter(|doc| !imported.iter().any(|uri| same_uri(uri, &doc.uri)))
        .collect()
}

fn imported_files(docs: &[RVDocument]) -> HashSet<String> {
    docs.iter()
        .flat_map(|doc| {
            RVFileParser::new(LSPFileReader::new(docs.to_vec()))
                .get_imports(&doc.uri)
                .into_iter()
                .filter_map(|include| resolve_include(&doc.uri, &include))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Every document gets an entry, even with no diagnostics, so that the
/// editor clears the ones it showed before.
fn diagnostics_by_uri(
    docs: &[RVDocument],
    diagnostics: Vec<LSPRVSingleDiagnostic>,
) -> HashMap<String, Vec<Diagnostic>> {
    let mut by_uri: HashMap<String, Vec<Diagnostic>> = docs
        .iter()
        .map(|doc| (doc.uri.clone(), Vec::new()))
        .collect();
    for item in diagnostics {
        by_uri.entry(item.uri).or_default().push(item.diagnostic);
    }
    by_uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn included_files_are_not_analysed_on_their_own() {
        let docs = vec![
            RVDocument {
                uri: "file:///dir/main.s".to_string(),
                text: ".include \"b.s\"\nmain:\n  li a7, 10\n  ecall\n".to_string(),
            },
            RVDocument {
                uri: "file:///dir/b.s".to_string(),
                text: "helper:\n  ret\n".to_string(),
            },
        ];
        assert_eq!(
            imported_files(&docs),
            HashSet::from(["file:///dir/b.s".to_string()])
        );
    }
}
