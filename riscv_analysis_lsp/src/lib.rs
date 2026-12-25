mod lsp;
use lsp::{
    resolve_include, same_uri, LSPDiag, LSPFileReader, LSPRVDiagnostic, LSPRVSingleDiagnostic,
    RVCompletionItem,
};
use lsp_types::Diagnostic;
use riscv_analysis::parser::{CanGetURIString, ProgramEntryType, RVDocument, RVFileParser};
use riscv_analysis::reader::FileReader;
use serde::Serialize;
use serde_wasm_bindgen::{to_value, Serializer};
use std::collections::{HashMap, HashSet};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn riscv_get_uncond_completions() -> Result<JsValue, JsError> {
    Ok(to_value(&RVCompletionItem::get_all())?)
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

/// The code actions for the lines of `range` in the document `uri`.
#[wasm_bindgen]
pub fn riscv_get_code_actions(
    docs: JsValue,
    uri: &str,
    range: JsValue,
) -> Result<JsValue, JsError> {
    let docs: Vec<RVDocument> = serde_wasm_bindgen::from_value(docs)?;
    let range: lsp_types::Range = serde_wasm_bindgen::from_value(range)?;

    let imported = imported_files(&docs);
    let mut actions = Vec::new();
    for root in &docs {
        if imported.iter().any(|include| same_uri(include, &root.uri)) {
            continue;
        }
        let reader = LSPFileReader::new(docs.clone());
        let found = lsp::stack_fix_actions(reader, &root.uri, uri, range)
            .map_err(|err| JsError::new(&format!("unable to read {}: {err}", root.uri)))?;
        for action in found {
            if !actions.contains(&action) {
                actions.push(action);
            }
        }
    }
    Ok(actions.serialize(&Serializer::json_compatible())?)
}

#[wasm_bindgen]
pub fn riscv_get_diagnostics(docs: JsValue) -> Result<JsValue, JsError> {
    let docs: Vec<RVDocument> = serde_wasm_bindgen::from_value(docs)?;

    let imported = imported_files(&docs);
    let root_docs = docs
        .iter()
        .filter(|doc| !imported.iter().any(|uri| same_uri(uri, &doc.uri)));

    let mut errs = Vec::new();
    for doc in root_docs {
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
