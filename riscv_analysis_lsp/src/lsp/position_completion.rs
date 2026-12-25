use lsp_types::{CompletionItem, Position};
use riscv_analysis::parser::{
    ExpectedType, LexError, ParseError, RVDocument, RVFileParser, RVInst, RVLexer, RVRegister,
    RVToken, TokenType,
};
use riscv_analysis::reader::FileReaderError;
use uuid::Uuid;

use super::label_completion::label_completions;
use super::{same_uri, LSPFileReader, RVCompletionItem};

/// The kinds of item that can go where the cursor is.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Wanted {
    instructions: bool,
    registers: bool,
    labels: bool,
}

const EVERYTHING: Wanted = Wanted {
    instructions: true,
    registers: true,
    labels: true,
};

const NOTHING: Wanted = Wanted {
    instructions: false,
    registers: false,
    labels: false,
};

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
    let before_word = before_word(line, position.character);
    let wanted = wanted_after(&doc.uri, before_word)?;
    *line = line
        .rfind(':')
        .map_or("", |colon| line.split_at(colon + 1).0);
    doc.text = lines.join("\n");

    let mut items = Vec::new();
    if wanted.labels {
        items.extend(label_completions(&docs, uri)?);
    }
    if wanted.registers {
        items.extend(RVRegister::all().into_iter().map(RVCompletionItem::from));
    }
    if wanted.instructions {
        items.extend(RVInst::all().into_iter().map(RVCompletionItem::from));
    }
    Ok(items.into_iter().map(CompletionItem::from).collect())
}

/// The text of `line` up to the start of the word that ends at `character`,
/// which counts UTF-16 units as LSP does.
fn before_word(line: &str, character: u32) -> &str {
    let mut units = 0;
    let cursor = line
        .char_indices()
        .find(|(_, c)| {
            let before_cursor = units < character;
            units += if u32::from(*c) > 0xFFFF { 2 } else { 1 };
            !before_cursor
        })
        .map_or(line.len(), |(index, _)| index);
    line.split_at(cursor)
        .0
        .trim_end_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '@'))
}

/// What the parser expects after `text`, the start of a line in the document
/// at `uri`. Where it has no expectation, everything is wanted.
fn wanted_after(uri: &str, text: &str) -> Result<Wanted, FileReaderError> {
    let last_token = RVLexer::new(text, Uuid::nil()).last();
    match last_token
        .as_ref()
        .map(|token| token.as_ref().map(RVToken::token_type))
    {
        None | Some(Ok(TokenType::Label(_))) => {
            return Ok(Wanted {
                instructions: true,
                ..NOTHING
            })
        }
        Some(Err(LexError::InvalidString(..)) | Ok(TokenType::Comment(_))) => return Ok(NOTHING),
        Some(_) => {}
    }

    let doc = RVDocument {
        uri: uri.to_string(),
        text: format!("{text}\n"),
    };
    let parsed = RVFileParser::new(LSPFileReader::new(vec![doc])).parse_from_file(uri, true)?;
    Ok(match parsed.errors.last() {
        Some(ParseError::Expected(types, _)) if !types.contains(&ExpectedType::Inst) => Wanted {
            instructions: false,
            registers: types.contains(&ExpectedType::Register),
            labels: types.contains(&ExpectedType::Label)
                || types.contains(&ExpectedType::FunctionLabel),
        },
        _ => EVERYTHING,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::CompletionItemKind;

    const REGISTERS: Wanted = Wanted {
        registers: true,
        ..NOTHING
    };
    const LABELS: Wanted = Wanted {
        labels: true,
        ..NOTHING
    };
    const INSTRUCTIONS: Wanted = Wanted {
        instructions: true,
        ..NOTHING
    };

    fn wanted(line: &str) -> Wanted {
        let end = u32::try_from(line.encode_utf16().count()).unwrap();
        wanted_after("file:///a.s", before_word(line, end)).unwrap()
    }

    #[test]
    fn a_statement_starts_with_an_instruction() {
        for line in ["", "  ", "ad", "loop: ad", "loop:"] {
            assert_eq!(wanted(line), INSTRUCTIONS, "{line:?}");
        }
    }

    #[test]
    fn registers_go_where_the_parser_expects_a_register() {
        for line in ["add ", "add t", "loop: add t0, t1, t", "lw a0, 4(s", "sw "] {
            assert_eq!(wanted(line), REGISTERS, "{line:?}");
        }
    }

    #[test]
    fn labels_go_where_the_parser_expects_a_label() {
        for line in ["j lo", "beq t0, t1, ", "la a0, st", ".globl ma", "lw a0, "] {
            assert_eq!(wanted(line), LABELS, "{line:?}");
        }
        assert_eq!(
            wanted("jal "),
            Wanted {
                registers: true,
                ..LABELS
            }
        );
    }

    #[test]
    fn immediates_comments_and_strings_have_no_completions() {
        for line in ["li a0, 1", "nop # ad", "# ad", ".string \"ad"] {
            assert_eq!(wanted(line), NOTHING, "{line:?}");
        }
    }

    #[test]
    fn everything_goes_where_the_parser_has_no_expectation() {
        for line in ["my_macro t", "jalr t0, t"] {
            assert_eq!(wanted(line), EVERYTHING, "{line:?}");
        }
    }

    #[test]
    fn the_cursor_is_counted_in_utf16_units() {
        assert_eq!(before_word("'\u{1F600}' add t0", 10), "'\u{1F600}' add ");
        assert_eq!(before_word("add t0, t1", 5), "add ");
    }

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
