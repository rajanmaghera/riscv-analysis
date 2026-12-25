//! Conversions to LSP types, and the file reader the language server uses.

use lsp_types::{
    Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity, Location, Position, Range,
};
use riscv_analysis::parser::{CanGetURIString, RVDocument, RVFileParser, Range as MyRange};
use riscv_analysis::passes::DiagnosticItem;
use riscv_analysis::passes::SeverityLevel;
use riscv_analysis::reader::{FileReader, FileReaderError};
use std::collections::HashMap;
use std::str::FromStr;

mod completion;
pub use completion::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

trait RangeInto {
    fn to_range(&self) -> Range;
}

impl RangeInto for MyRange {
    fn to_range(&self) -> Range {
        lsp_types::Range {
            start: Position {
                line: self.start().zero_idx_line().try_into().unwrap_or(0),
                character: self.start().zero_idx_column().try_into().unwrap_or(0),
            },
            end: Position {
                line: self.end().zero_idx_line().try_into().unwrap_or(0),
                character: self.end().zero_idx_column().try_into().unwrap_or(0),
            },
        }
    }
}

trait WarningInto {
    fn to_severity(&self) -> DiagnosticSeverity;
}

impl WarningInto for SeverityLevel {
    fn to_severity(&self) -> DiagnosticSeverity {
        match self {
            SeverityLevel::Error => DiagnosticSeverity::ERROR,
            SeverityLevel::Warning => DiagnosticSeverity::WARNING,
            SeverityLevel::Information => DiagnosticSeverity::INFORMATION,
            SeverityLevel::Hint => DiagnosticSeverity::HINT,
        }
    }
}

pub trait LSPDiag {
    fn to_lsp_diag(&self, parser: &RVFileParser<LSPFileReader>) -> LSPRVSingleDiagnostic;
}

impl LSPDiag for DiagnosticItem {
    fn to_lsp_diag(&self, parser: &RVFileParser<LSPFileReader>) -> LSPRVSingleDiagnostic {
        LSPRVSingleDiagnostic {
            uri: parser.reader.get_filename(self.file).unwrap_or_default(),
            diagnostic: Diagnostic {
                range: self.range.to_range(),
                severity: Some(self.level.clone().to_severity()),
                code: None,
                code_description: None,
                source: None,
                message: message(self),
                related_information: self.related.clone().map(|f| {
                    f.into_iter()
                        .map(|f1| DiagnosticRelatedInformation {
                            location: Location {
                                uri: lsp_types::Uri::from_str(
                                    &parser.reader.get_filename(f1.file).unwrap_or_default(),
                                )
                                .unwrap(),
                                range: f1.range.to_range(),
                            },
                            message: f1.description,
                        })
                        .collect::<Vec<_>>()
                }),
                tags: None,
                data: None,
            },
        }
    }
}

fn message(item: &DiagnosticItem) -> String {
    if item.long_description.is_empty() {
        item.title.clone()
    } else if item.long_description.starts_with(&item.title) {
        item.long_description.clone()
    } else {
        format!("{}: {}", item.title, item.long_description)
    }
}

#[derive(Clone)]
pub struct LSPFileReader {
    pub file_uris: HashMap<Uuid, RVDocument>,
    pub base_file: Option<Uuid>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LSPRVDiagnostic {
    pub uri: String,
    pub diagnostics: Vec<Diagnostic>,
}

pub struct LSPRVSingleDiagnostic {
    pub uri: String,
    pub diagnostic: Diagnostic,
}

impl CanGetURIString for LSPFileReader {
    fn get_uri_string(&self, uuid: Uuid) -> RVDocument {
        self.file_uris.get(&uuid).unwrap().clone()
    }
}

impl FileReader for LSPFileReader {
    fn get_text(&self, uuid: uuid::Uuid) -> Option<String> {
        self.file_uris.get(&uuid).map(|x| x.text.clone())
    }
    fn get_filename(&self, uuid: uuid::Uuid) -> Option<String> {
        self.file_uris.get(&uuid).map(|x| x.uri.clone())
    }

    fn import_file(
        &mut self,
        path: &str,
        parent_file: Option<uuid::Uuid>,
    ) -> Result<(Uuid, String), FileReaderError> {
        let uri = self.resolve_import_uri(path, parent_file)?;
        let (uuid, doc) = self
            .file_uris
            .iter()
            .find(|(_, doc)| same_uri(&doc.uri, &uri))
            .ok_or(FileReaderError::InternalFileNotFound)?;
        Ok((*uuid, doc.text.clone()))
    }

    fn get_base_file(&self) -> Option<uuid::Uuid> {
        self.base_file
    }
}

impl LSPFileReader {
    fn resolve_import_uri(
        &self,
        path: &str,
        parent_file: Option<Uuid>,
    ) -> Result<String, FileReaderError> {
        match parent_file {
            Some(uuid) => {
                let parent = self
                    .file_uris
                    .get(&uuid)
                    .ok_or(FileReaderError::InternalFileNotFound)?;
                resolve_include(&parent.uri, path).ok_or(FileReaderError::InvalidPath)
            }
            None => lsp_types::Uri::from_str(path)
                .map(|uri| uri.to_string())
                .map_err(|_| FileReaderError::InvalidPath),
        }
    }

    pub fn new(docs: Vec<RVDocument>) -> Self {
        let mut map = HashMap::new();
        let mut base_file: Option<Uuid> = None;
        for doc in docs {
            let uuid = Uuid::new_v4();
            base_file.get_or_insert(uuid);
            map.insert(uuid, doc);
        }

        LSPFileReader {
            file_uris: map,
            base_file,
        }
    }
}

/// The URI of the file that `include` names, from the file at
/// `including_uri`, with percent-escapes decoded.
pub fn resolve_include(including_uri: &str, include: &str) -> Option<String> {
    let including_uri = percent_decode(including_uri)?;
    let (scheme, rest) = including_uri.split_once("://")?;
    let (authority, including_path) = rest.split_at(rest.find('/')?);

    let mut segments: Vec<&str> = if include.starts_with('/') {
        Vec::new()
    } else {
        let mut dir: Vec<&str> = including_path
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        dir.pop();
        dir
    };
    for segment in include.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            name => segments.push(name),
        }
    }
    Some(format!("{scheme}://{authority}/{}", segments.join("/")))
}

/// Whether two URIs name the same file, whatever characters each escapes.
pub fn same_uri(a: &str, b: &str) -> bool {
    percent_decode(a).is_some_and(|a| Some(a) == percent_decode(b))
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let hex = [rest.next()?, rest.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use riscv_analysis::parser::ProgramEntryType;

    fn reader_for(docs: &[(&str, &str)]) -> LSPFileReader {
        LSPFileReader::new(
            docs.iter()
                .map(|(uri, text)| RVDocument {
                    uri: (*uri).to_string(),
                    text: (*text).to_string(),
                })
                .collect(),
        )
    }

    fn messages(text: &str) -> Vec<String> {
        let mut parser = RVFileParser::new(reader_for(&[("file:///main.s", text)]));
        parser
            .run("file:///main.s", &ProgramEntryType::FirstInstruction)
            .unwrap()
            .iter()
            .map(|item| item.to_lsp_diag(&parser).diagnostic.message)
            .collect()
    }

    #[test]
    fn message_is_the_title_without_a_description() {
        assert_eq!(
            messages("main:\n li t0, 1\n li a7, 10\n ecall\n"),
            ["Unused value"]
        );
    }

    #[test]
    fn message_has_the_title_before_the_description() {
        assert_eq!(
            messages("main:\n li a7, 10\n ecall\n j main\n"),
            ["Unreachable line of code: There is no path to this instruction."]
        );
    }

    #[test]
    fn message_does_not_repeat_the_title() {
        let messages = messages("main:\n add a0, a1, 5\n li a7, 10\n ecall\n");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].matches("Expected").count(), 1);
    }

    #[test]
    fn include_resolves_next_to_the_including_file() {
        let mut reader = reader_for(&[
            ("file:///dir/main.s", ".include \"b.s\"\n"),
            ("file:///dir/b.s", "nop\n"),
        ]);
        let main = reader.get_base_file().unwrap();
        let (_, text) = reader.import_file("b.s", Some(main)).unwrap();
        assert_eq!(text, "nop\n");
    }

    #[test]
    fn include_resolves_parent_directories_and_spaces() {
        assert_eq!(
            resolve_include("file:///my%20dir/sub/main.s", "./../lib/my file.s").as_deref(),
            Some("file:///my dir/lib/my file.s")
        );
        assert_eq!(
            resolve_include("file:///c%3A/dir/main.s", "/other/b.s").as_deref(),
            Some("file:///other/b.s")
        );
    }

    #[test]
    fn include_matches_documents_whatever_they_escape() {
        let mut reader = reader_for(&[
            ("file:///c%3A/my%20dir/main.s", ".include \"lib/b#1.s\"\n"),
            ("file:///c%3A/my%20dir/lib/b%231.s", "nop\n"),
        ]);
        let main = reader.get_base_file().unwrap();
        let (_, text) = reader.import_file("lib/b#1.s", Some(main)).unwrap();
        assert_eq!(text, "nop\n");
    }
}
