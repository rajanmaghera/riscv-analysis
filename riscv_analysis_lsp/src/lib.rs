mod lsp;
use lsp::{
    resolve_include, same_uri, LSPDiag, LSPFileReader, LSPRVDiagnostic, LSPRVSingleDiagnostic,
    RVCompletionItem,
};
use lsp_types::Diagnostic;
use riscv_analysis::parser::{CanGetURIString, ProgramEntryType, RVDocument, RVFileParser};
use riscv_analysis::reader::FileReader;
use serde_wasm_bindgen::to_value;
use std::collections::{HashMap, HashSet};
use wasm_bindgen::prelude::*;

#[derive(Default)]
pub struct WrapperDiag(pub Vec<Diagnostic>);

impl From<WrapperDiag> for JsValue {
    fn from(w: WrapperDiag) -> Self {
        to_value(&w.0).unwrap()
    }
}

#[wasm_bindgen]
pub fn riscv_get_uncond_completions() -> JsValue {
    let items = RVCompletionItem::get_all();
    serde_wasm_bindgen::to_value(&items).unwrap()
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
                .map(|x| x.get_cloned())
                .collect()
        } else {
            HashSet::new()
        }
    }
}

#[wasm_bindgen]
pub fn riscv_get_diagnostics(docs: JsValue) -> JsValue {
    let docs: Vec<RVDocument> = serde_wasm_bindgen::from_value(docs).unwrap();

    let imported = imported_files(&docs);
    let root_docs = docs
        .iter()
        .filter(|doc| !imported.iter().any(|uri| same_uri(uri, &doc.uri)));

    let errs = root_docs
        .flat_map(|f| {
            let mut parser = RVFileParser::new(LSPFileReader::new(docs.clone()));
            let items = parser
                .run(&f.uri, &ProgramEntryType::FirstInstruction)
                .expect("filename not found");
            items
                .into_iter()
                .map(|f| f.to_lsp_diag(&parser))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<LSPRVSingleDiagnostic>>();

    let errs = diagnostics_by_uri(&docs, errs)
        .into_iter()
        .map(|(uri, diagnostics)| LSPRVDiagnostic { uri, diagnostics })
        .collect::<Vec<_>>();

    serde_wasm_bindgen::to_value(&errs).unwrap()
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
