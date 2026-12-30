use crate::parser::lexer::PeekStatus::HasLookedAhead;
use crate::parser::token::RVToken;
use crate::passes::DiagnosticLocation;
use std::str::FromStr;
use uuid::Uuid;

use super::{LexError, Position, RawToken};
use super::{Range, TokenType};

/// Possible errors when lexing a string.
#[derive(Clone, Debug, PartialEq)]
pub enum StringLexErrorType {
    InvalidEscapeSequence,
    Unclosed,
    ContainsNewline,
}

#[derive(Clone, Debug)]
pub struct StringLexError {
    pub pos: Position,
    pub kind: StringLexErrorType,
}

impl StringLexError {
    #[must_use]
    pub fn new(pos: Position, kind: StringLexErrorType) -> Self {
        Self { pos, kind }
    }
}

#[derive(Debug, Clone)]
enum PeekStatus {
    HasLookedAhead(Option<Result<RVToken, LexError>>),
    HasNotLookedAhead,
}

impl PeekStatus {
    fn take(&mut self) -> Self {
        std::mem::replace(self, PeekStatus::HasNotLookedAhead)
    }
}

/// Lexer for RISC-V assembly
///
/// The lexer implements the Iterator trait, so it can be used in a for loop for
/// getting the next token.
pub struct RVLexer {
    pub source_id: Uuid,
    /// Raw source, don't read from this directly
    source: Vec<char>,
    /// The position that will be read next
    pos: usize,
    /// The row that will be read next
    row: usize,
    /// The column that will be read next
    col: usize,
    /// Upcoming item
    peek: PeekStatus,
}

impl RVLexer {
    /// Create a new lexer from a string.
    pub fn new<S: Into<String>>(source: S, id: Uuid) -> RVLexer {
        RVLexer {
            source: source.into().chars().collect(),
            source_id: id,
            pos: 0,
            row: 0,
            col: 0,
            peek: PeekStatus::HasNotLookedAhead,
        }
    }

    /// Get the N'th next character, without updating the current character.
    fn peek_char(&self, n: usize) -> Option<char> {
        self.source.get(self.pos + n).copied()
    }

    pub fn peek(&mut self) -> Option<Result<RVToken, LexError>> {
        if let PeekStatus::HasLookedAhead(next) = self.peek.clone() {
            next.clone()
        } else {
            let next = self.next();
            self.peek = HasLookedAhead(next.clone());
            next
        }
    }

    /// Get the string between the two indices
    fn get_between(&self, start: usize, end: usize) -> Option<String> {
        self.source.get(start..end).map(|s| s.iter().collect())
    }

    /// Extend the raw token to include all text between the new token.
    ///
    /// Our tokens can only be one line long, so this function asserts that
    /// the two tokens are on the same line
    ///
    /// # Panics
    ///
    /// Panics if the second token is not on the same line or is not after this token.
    pub fn extend_raw_token(&self, start: &mut RawToken, end: &RawToken) {
        assert!(start.range().start().raw_index() < end.range().end().raw_index());
        assert_eq!(
            start.range().start().zero_idx_line(),
            end.range().end().zero_idx_line()
        );
        assert_eq!(start.file(), end.file());
        let new_token = RawToken::new(
            self.get_between(
                start.range().start().raw_index(),
                end.range().end().raw_index(),
            )
            .unwrap(),
            Range::new(*start.range().start(), *end.range().end()),
            start.file(),
        );
        *start = new_token;
    }

    /// Get the current next character.
    fn current(&self) -> Option<char> {
        self.peek_char(0)
    }

    /// Get the next character in the source.
    ///
    /// This function will update the current character and the position
    /// of the Lexer struct.
    fn consume_char(&mut self) {
        if let Some(ch) = self.current() {
            if ch == '\n' {
                self.row += 1;
                self.col = 0;
            } else {
                self.col += 1;
            }
            self.pos += 1;
        }
    }

    /// Skip ahead N characters in the source.
    ///
    /// This function will update the current character and the position of the
    /// lexer.
    fn skip_char(&mut self, n: usize) {
        for _ in 0..n {
            self.consume_char();
        }
    }

    /// Check if the given character is whitespace, excluding newlines.
    ///
    /// This function will return true if the current character is a space,
    /// tab, comma, or carriage return. A carriage return is accepted so that
    /// files with CRLF line endings lex the same as files with LF line
    /// endings. Newlines are not considered whitespace as they are tokens in
    /// the lexer.
    fn is_ws(ch: char) -> bool {
        ch == ' ' || ch == '\t' || ch == ',' || ch == '\r'
    }

    /// Check if the given character is a character usable in a symbol.
    ///
    /// This function will return true if the current character is a lowercase
    /// or uppercase letter, an underscore, or a dash.
    fn is_symbol_char(ch: char) -> bool {
        ch.is_ascii_lowercase()
            || ch.is_ascii_uppercase()
            || ch == '_'
            || ch == '-'
            || ch == '.'
            || ch == '@'
    }

    /// Check if the given character is a character usable in a symbol
    /// or a digit.
    fn is_symbol_item(ch: char) -> bool {
        Self::is_symbol_char(ch) || ch.is_ascii_digit()
    }

    /// Skip whitespace.
    ///
    /// This function will skip all whitespace characters, excluding newlines.
    fn skip_ws(&mut self) {
        while let Some(current) = self.current() {
            if !Self::is_ws(current) {
                break;
            }
            self.consume_char();
        }
    }

    /// Get a range from the current character.
    ///
    /// This function will return a range with the start and end position
    /// being the current position of the lexer.
    fn get_range(&self) -> Range {
        let mut end = self.get_pos();
        end.increment_column();
        Range::new(self.get_pos(), end)
    }

    /// Get the current position of the lexer.
    ///
    /// This function will return the current position of the lexer.
    fn get_pos(&self) -> Position {
        Position::new(self.row, self.col, self.pos)
    }

    /// Lex a unicode escape code.
    ///
    /// Returns None if the code doesn't define a valid unicode character. The
    /// escape code is lexed into a single unicode character.
    fn unicode_code(&mut self) -> Option<char> {
        let chars = [
            self.peek_char(2)?,
            self.peek_char(3)?,
            self.peek_char(4)?,
            self.peek_char(5)?,
        ];

        let code_point = chars
            .iter()
            .try_fold(0, |acc, c| Some(acc * 16 + c.to_digit(16)?))?;

        let c = char::from_u32(code_point)?;
        self.skip_char(4);
        Some(c)
    }

    /// Lex an escape code.
    ///
    /// All escape codes present in RARS are supported. This function will
    /// consume all needed characters for the escape code.
    fn escape_code(&mut self) -> Option<char> {
        if let Some(c) = self.peek_char(1) {
            let real = match c {
                '\\' => '\\',
                '\'' => '\'',
                '"' => '"',
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\x08', // Backspace
                'f' => '\x0c', // Form feed
                '0' => '\0',
                'u' => self.unicode_code()?,
                _ => return None,
            };

            self.consume_char();
            return Some(real);
        }

        None
    }

    /// Accumulate a string.
    ///
    /// This function handles the string escape codes available in RARS. Due to
    /// escape codes, the number of characters in the string may be less than
    /// the source range.
    fn acc_string(&mut self) -> Result<String, StringLexError> {
        let mut acc: String = String::new();

        while let Some(current) = self.current() {
            if current == '"' {
                return Ok(acc);
            }

            if current == '\n' {
                return Err(StringLexError::new(
                    self.get_pos(),
                    StringLexErrorType::ContainsNewline,
                ));
            }

            if current == '\\' {
                match self.escape_code() {
                    Some(ec) => acc.push(ec),
                    None => {
                        return Err(StringLexError::new(
                            self.get_pos(),
                            StringLexErrorType::InvalidEscapeSequence,
                        ))
                    }
                }
            } else {
                acc.push(current);
            }
            self.consume_char();
        }

        Err(StringLexError::new(
            self.get_pos(),
            StringLexErrorType::Unclosed,
        ))
    }

    /// Create the error for an invalid string.
    fn invalid_string(
        &self,
        partial: String,
        kind: StringLexErrorType,
        start: Position,
        end: Position,
    ) -> Result<RVToken, LexError> {
        Err(LexError::InvalidString(
            Box::new(RVToken::new(
                TokenType::String(partial.clone()),
                partial,
                Range::new(start, end),
                self.source_id,
            )),
            Box::new(StringLexError::new(end, kind)),
        ))
    }
}

impl RVLexer {
    fn lex_single_char(&mut self, token_type: TokenType) -> RVToken {
        let range = self.get_range();
        let text = self.current().map_or_else(String::new, String::from);
        self.consume_char();
        RVToken::new(token_type, text, range, self.source_id)
    }

    fn lex_comment(&mut self) -> RVToken {
        let start = self.get_pos();
        let mut comment_str: String = String::new();

        while let Some(current) = self.current() {
            if current == '\n' {
                break;
            }
            comment_str.push(current);
            self.consume_char();
        }

        let end = self.get_pos();

        // Empty comment strings are allowed, in the case of a
        // comment with a new line. We don't strip any whitespace
        // for comments here.
        RVToken::new(
            TokenType::Comment(comment_str.split_at(1).1.to_string()),
            comment_str.clone(),
            Range::new(start, end),
            self.source_id,
        )
    }

    fn lex_string(&mut self) -> Option<Result<RVToken, LexError>> {
        let start = self.get_pos();
        self.consume_char();

        let string_str = match self.acc_string() {
            Ok(s) => s,
            Err(e) => {
                if let Some(error) = self.recover_from_invalid_escape(start, '"') {
                    return Some(error);
                }
                let actual_string = self.get_between(start.raw_index(), e.pos.raw_index())?;
                return Some(Err(LexError::InvalidString(
                    Box::new(RVToken::new(
                        TokenType::String(String::new()),
                        actual_string.clone(),
                        Range::new(start, e.pos),
                        self.source_id,
                    )),
                    Box::new(e),
                )));
            }
        };

        self.consume_char();
        let end = self.get_pos();

        let actual_string = self.get_between(start.raw_index(), end.raw_index())?;

        Some(Ok(RVToken::new(
            TokenType::String(string_str.clone()),
            actual_string,
            Range::new(start, end),
            self.source_id,
        )))
    }

    fn lex_char(&mut self) -> Option<Result<RVToken, LexError>> {
        let start = self.get_pos();
        self.consume_char();

        let quoted_char = match self.current() {
            None => return self.unclosed_literal(start),
            Some('\\') => match self.escape_code() {
                Some(escaped) => escaped,
                None => {
                    return self
                        .recover_from_invalid_escape(start, '\'')
                        .or_else(|| self.unclosed_literal(start))
                }
            },
            Some('\n') => return Some(self.newline_in_literal()),
            Some(c) => c,
        };

        self.consume_char();
        if self.current() != Some('\'') {
            return self.unclosed_literal(start);
        }

        self.consume_char();
        let end = self.get_pos();
        let actual_string = self.get_between(start.raw_index(), end.raw_index())?;

        Some(Ok(RVToken::new(
            TokenType::Char(quoted_char),
            actual_string,
            Range::new(start, end),
            self.source_id,
        )))
    }

    /// After an invalid escape sequence, find the closing `quote` on the rest
    /// of the line and report the whole literal. Returns `None` if the input
    /// ends first.
    fn recover_from_invalid_escape(
        &mut self,
        start: Position,
        quote: char,
    ) -> Option<Result<RVToken, LexError>> {
        while let Some(current) = self.current() {
            if current == '\n' {
                return Some(self.newline_in_literal());
            }
            self.consume_char();
            if current == quote {
                let end = self.get_pos();
                let actual_string = self.get_between(start.raw_index(), end.raw_index())?;
                return Some(self.invalid_string(
                    actual_string,
                    StringLexErrorType::InvalidEscapeSequence,
                    start,
                    end,
                ));
            }
        }
        None
    }

    fn newline_in_literal(&self) -> Result<RVToken, LexError> {
        let pos = self.get_range();
        self.invalid_string(
            "\n".to_string(),
            StringLexErrorType::ContainsNewline,
            *pos.start(),
            *pos.end(),
        )
    }

    fn unclosed_literal(&self, start: Position) -> Option<Result<RVToken, LexError>> {
        let end = self.get_pos();
        let actual_string = self.get_between(start.raw_index(), end.raw_index())?;
        Some(self.invalid_string(actual_string, StringLexErrorType::Unclosed, start, end))
    }

    /// Lex `%hi` or `%lo`.
    fn lex_relocation_operator(&mut self) -> Result<RVToken, LexError> {
        let start = self.get_pos();
        self.consume_char();
        let (token_type, text) = match (self.peek_char(0), self.peek_char(1)) {
            (Some('h'), Some('i')) => (TokenType::PercentHigh, "%hi"),
            (Some('l'), Some('o')) => (TokenType::PercentLow, "%lo"),
            _ => {
                return Err(LexError::UnexpectedToken(Box::new(RVToken::new(
                    TokenType::Symbol("%".to_string()),
                    "%".to_string(),
                    Range::new(start, self.get_pos()),
                    self.source_id,
                ))))
            }
        };
        self.consume_char();
        self.consume_char();
        Ok(RVToken::new(
            token_type,
            text.to_string(),
            Range::new(start, self.get_pos()),
            self.source_id,
        ))
    }

    /// Lex the offset in an expression like `%hi(label+43)`.
    fn lex_label_offset(&mut self) -> Option<RVToken> {
        let start = self.get_pos();
        self.consume_char();
        let mut number_str = String::new();
        self.skip_ws();

        while let Some(current) = self.current() {
            if !current.is_ascii_digit() {
                break;
            }
            number_str.push(current);
            self.consume_char();
        }

        assert_ne!(number_str, "");

        let number = u32::from_str(number_str.as_str()).unwrap();
        let end = self.get_pos();
        Some(RVToken::new(
            TokenType::Plus(number),
            self.get_between(start.raw_index(), end.raw_index())?,
            Range::new(start, end),
            self.source_id,
        ))
    }

    fn lex_symbol_or_label(&mut self) -> Option<Result<RVToken, LexError>> {
        let start = self.get_pos();
        let mut symbol_str: String = String::new();

        while let Some(current) = self.current() {
            if !Self::is_symbol_item(current) {
                break;
            }
            symbol_str.push(current);
            self.consume_char();
        }

        // A character that cannot start any token (for example `?`, `*`
        // or a non-ASCII letter): report it and move past it.
        if symbol_str.is_empty() {
            let current = self.current()?;
            self.consume_char();
            let end = self.get_pos();
            return Some(Err(LexError::UnexpectedToken(Box::new(RVToken::new(
                TokenType::Symbol(current.to_string()),
                current.to_string(),
                Range::new(start, end),
                self.source_id,
            )))));
        }

        if self.current() == Some(':') {
            self.consume_char();
            let end = self.get_pos();

            return Some(Ok(RVToken::new(
                TokenType::Label(symbol_str.clone()),
                symbol_str.clone() + ":",
                Range::new(start, end),
                self.source_id,
            )));
        }

        let end = self.get_pos();

        if symbol_str == "." {
            return self.next();
        }
        Some(Ok(RVToken::new(
            TokenType::Symbol(symbol_str.clone()),
            symbol_str,
            Range::new(start, end),
            self.source_id,
        )))
    }
}

impl Iterator for RVLexer {
    type Item = Result<RVToken, LexError>;

    fn next(&mut self) -> Option<Self::Item> {
        if let PeekStatus::HasLookedAhead(peek) = self.peek.take() {
            return peek;
        }
        self.skip_ws();

        let token = match self.current()? {
            '\n' => Ok(self.lex_single_char(TokenType::Newline)),
            '(' => Ok(self.lex_single_char(TokenType::LParen)),
            ')' => Ok(self.lex_single_char(TokenType::RParen)),
            '#' => Ok(self.lex_comment()),
            '"' => self.lex_string()?,
            '\'' => self.lex_char()?,
            '%' => self.lex_relocation_operator(),
            '+' => Ok(self.lex_label_offset()?),
            _ => self.lex_symbol_or_label()?,
        };

        if let Ok(t) = &token {
            debug_assert_eq!(
                t.range().start().zero_idx_line(),
                t.range().end().zero_idx_line()
            );
            debug_assert!(t.range().start().zero_idx_column() <= t.range().end().zero_idx_column());
        }
        Some(token)
    }
}

#[cfg(test)]
mod tests {

    use crate::parser::{LexError, RVLexer, RVToken, StringLexErrorType, TokenType};
    use crate::passes::DiagnosticLocation;

    fn tokenize<S: Into<String>>(input: S) -> Vec<TokenType> {
        RVLexer::new(input, uuid::Uuid::nil())
            .map(|x| x.expect("all tokens should be valid").token_type().clone())
            .collect()
    }

    fn tokenize_err<S: Into<String>>(input: S) -> Vec<Result<RVToken, LexError>> {
        RVLexer::new(input, uuid::Uuid::nil()).collect()
    }

    #[test]
    fn lex_label() {
        let tokens = tokenize("My_Label:");
        assert_eq!(tokens, vec![TokenType::Label("My_Label".to_owned())]);
    }

    #[test]
    fn lex_comment() {
        let tokens = tokenize("# comments are needed");
        assert_eq!(
            tokens,
            vec![TokenType::Comment(" comments are needed".to_owned())]
        );
    }

    #[test]
    fn lex_comments_with_differing_whitespaces() {
        let tokens =
            tokenize("#\n#\n# new line comments  with lots of \t whitespace and other special .text characters is allowed  jal ra, x0   \n\n  #.text\n#li a0, 0");
        assert_eq!(
            tokens,
            vec![
                TokenType::Comment(String::new()),
                TokenType::Newline,
                TokenType::Comment(String::new()),
                TokenType::Newline,
                TokenType::Comment(" new line comments  with lots of \t whitespace and other special .text characters is allowed  jal ra, x0   ".to_owned()),
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Comment(".text".to_owned()),
                TokenType::Newline,
                TokenType::Comment("li a0, 0".to_owned()),
            ]
        );
    }

    #[test]
    fn lex_empty_comment_as_final_character() {
        let tokens = tokenize("#this is a comment\n#");
        assert_eq!(
            tokens,
            vec![
                TokenType::Comment("this is a comment".to_owned()),
                TokenType::Newline,
                TokenType::Comment(String::new()),
            ]
        );
    }

    #[test]
    fn lex_directive() {
        let tokens = tokenize(".text");
        assert_eq!(tokens, vec![TokenType::Symbol(".text".to_owned())]);
    }

    #[test]
    fn lex_instruction() {
        let tokens = tokenize("add s0, s0, s2");
        assert_eq!(
            tokens,
            vec![
                TokenType::Symbol("add".to_owned()),
                TokenType::Symbol("s0".to_owned()),
                TokenType::Symbol("s0".to_owned()),
                TokenType::Symbol("s2".to_owned()),
            ]
        );
    }

    #[test]
    fn lex_ints() {
        let tokens = tokenize("0x1234,    0b1010, 1234  -222");
        assert_eq!(
            tokens,
            vec![
                TokenType::Symbol("0x1234".to_owned()),
                TokenType::Symbol("0b1010".to_owned()),
                TokenType::Symbol("1234".to_owned()),
                TokenType::Symbol("-222".to_owned()),
            ]
        );
    }

    #[test]
    fn lex_long() {
        let tokens = tokenize(
            "add x2,x2,x3 \nBLCOK:\n\n\nsub a0 a0 a1\nmy_block: add s0, s0, s2\nadd s0, s0, s2",
        );
        assert_eq!(
            tokens,
            vec![
                TokenType::Symbol("add".into()),
                TokenType::Symbol("x2".into()),
                TokenType::Symbol("x2".into()),
                TokenType::Symbol("x3".into()),
                TokenType::Newline,
                TokenType::Label("BLCOK".to_owned()),
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Symbol("sub".into()),
                TokenType::Symbol("a0".into()),
                TokenType::Symbol("a0".into()),
                TokenType::Symbol("a1".into()),
                TokenType::Newline,
                TokenType::Label("my_block".to_owned()),
                TokenType::Symbol("add".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s2".into()),
                TokenType::Newline,
                TokenType::Symbol("add".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s2".into()),
            ]
        );
    }

    #[test]
    fn lex_all_tokens() {
        let lexer = tokenize(
            ".text add x2,x2,x3 # hello, world!@#DKSAOKLJu3iou12o\nBLCOK:\n\n\nsub a0 a0 a1\nmy_block: add s0, s0, s2\nadd s0, s0, s2",
        );

        assert_eq!(
            lexer,
            vec![
                TokenType::Symbol(".text".to_string()),
                TokenType::Symbol("add".into()),
                TokenType::Symbol("x2".into()),
                TokenType::Symbol("x2".into()),
                TokenType::Symbol("x3".into()),
                TokenType::Comment(" hello, world!@#DKSAOKLJu3iou12o".to_string()),
                TokenType::Newline,
                TokenType::Label("BLCOK".to_string()),
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Symbol("sub".into()),
                TokenType::Symbol("a0".into()),
                TokenType::Symbol("a0".into()),
                TokenType::Symbol("a1".into()),
                TokenType::Newline,
                TokenType::Label("my_block".to_string()),
                TokenType::Symbol("add".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s2".into()),
                TokenType::Newline, // ERROR HERE
                TokenType::Symbol("add".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s2".into()),
            ]
        );
    }

    #[test]
    fn lex_all_tokens_with_newlines() {
        let lexer = tokenize(
            ".text\nadd x2,x2,x3 \n# hello, world!@#DKSAOKLJu3iou12o\nBLCOK:\n\n\nsub a0 a0 a1\nmy_block:\nadd s0, s0, s2\nadd s0, s0, s2\nlabel_abc: \n",
        );

        assert_eq!(
            lexer,
            vec![
                TokenType::Symbol(".text".to_string()),
                TokenType::Newline,
                TokenType::Symbol("add".into()),
                TokenType::Symbol("x2".into()),
                TokenType::Symbol("x2".into()),
                TokenType::Symbol("x3".into()),
                TokenType::Newline,
                TokenType::Comment(" hello, world!@#DKSAOKLJu3iou12o".to_string()),
                TokenType::Newline,
                TokenType::Label("BLCOK".to_string()),
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Symbol("sub".into()),
                TokenType::Symbol("a0".into()),
                TokenType::Symbol("a0".into()),
                TokenType::Symbol("a1".into()),
                TokenType::Newline,
                TokenType::Label("my_block".to_string()),
                TokenType::Newline,
                TokenType::Symbol("add".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s2".into()),
                TokenType::Newline, // ERROR HERE
                TokenType::Symbol("add".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s0".into()),
                TokenType::Symbol("s2".into()),
                TokenType::Newline,
                TokenType::Label("label_abc".to_string()),
                TokenType::Newline,
            ]
        );
    }

    #[test]
    fn lex_crlf_line_endings() {
        let lf = ".text\nmain:\n    li a7, 10\n    ecall\n";
        let crlf = lf.replace('\n', "\r\n");

        let lf_tokens: Vec<_> = RVLexer::new(lf, uuid::Uuid::nil())
            .map(|t| t.expect("LF tokens should be valid"))
            .collect();
        let crlf_tokens: Vec<_> = RVLexer::new(crlf, uuid::Uuid::nil())
            .map(|t| t.expect("CRLF tokens should be valid"))
            .collect();

        assert_eq!(crlf_tokens.len(), lf_tokens.len());
        for (lf_token, crlf_token) in lf_tokens.iter().zip(&crlf_tokens) {
            assert_eq!(crlf_token.token_type(), lf_token.token_type());
            assert_eq!(
                crlf_token.range().start().zero_idx_line(),
                lf_token.range().start().zero_idx_line()
            );
            if lf_token.token_type() != &TokenType::Newline {
                assert_eq!(
                    crlf_token.range().start().zero_idx_column(),
                    lf_token.range().start().zero_idx_column()
                );
            }
        }
    }

    #[test]
    fn strings() {
        let input = r#""" "abcde" "\\\'\"\n\t\r\b\f\0\u03bb" "#;
        let tokens = tokenize(input);

        assert_eq!(
            tokens,
            vec![
                TokenType::String(String::new()),
                TokenType::String("abcde".into()),
                TokenType::String("\\'\"\n\t\r\u{8}\u{c}\0\u{03bb}".into()),
            ]
        );
    }

    #[test]
    fn unbounded_string() {
        let input = "\"Good string\" \"Bad string";
        let tokens = tokenize_err(input);

        assert_eq!(tokens.len(), 2);

        assert!(matches!(
            &tokens[0],
            Ok(info) if matches!(
                info.token_type(),
                TokenType::String(s) if s == "Good string"
            )
        ));

        assert!(matches!(
            &tokens[1],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::Unclosed
            )
        ));
    }

    #[test]
    fn newline_in_string() {
        let input = "\"Before \n\"";
        let tokens = tokenize_err(input);

        // After the newline, the lexer will attempt to lex the rest of the
        // input. Thus we should see the following tokens:
        // - An error for the partial string before the newline.
        // - A newline token.
        // - A unclosed string, since the input at this point is a double quote.
        assert_eq!(tokens.len(), 3);

        assert!(matches!(
            &tokens[0],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::ContainsNewline
            )
        ));

        assert!(matches!(
            &tokens[1],
            Ok(info) if matches!(info.token_type(), TokenType::Newline)
        ));

        assert!(matches!(
            &tokens[2],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::Unclosed
            )
        ));
    }

    #[test]
    fn invalid_escape_code() {
        let input = "\"\\a\"";
        let tokens = tokenize_err(input);

        assert_eq!(tokens.len(), 1, "{tokens:?}");

        assert!(matches!(
            &tokens[0],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::InvalidEscapeSequence
            )
        ));
    }

    #[test]
    fn chars() {
        let input = "'a' 'b' '\\'' '\\u03bb'";
        let tokens = tokenize(input);

        assert_eq!(
            tokens,
            vec![
                TokenType::Char('a'),
                TokenType::Char('b'),
                TokenType::Char('\''),
                TokenType::Char('\u{03bb}'),
            ]
        );
    }

    #[test]
    fn unclosed_char() {
        let input = "'a \n 'b";
        let tokens = tokenize_err(input);
        assert_eq!(tokens.len(), 3);

        assert!(matches!(
            &tokens[0],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::Unclosed
            )
        ));

        assert!(matches!(
            &tokens[1],
            Ok(info) if matches!(info.token_type(), TokenType::Newline)
        ));

        assert!(matches!(
            &tokens[2],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::Unclosed
            )
        ));
    }

    #[test]
    fn newline_in_char() {
        let input = "'\n'";
        let tokens = tokenize_err(input);
        assert_eq!(tokens.len(), 3);

        assert!(matches!(
            &tokens[0],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::ContainsNewline
            )
        ));

        assert!(matches!(
            &tokens[1],
            Ok(info) if matches!(info.token_type(), TokenType::Newline)
        ));

        assert!(matches!(
            &tokens[2],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::Unclosed
            )
        ));
    }

    #[test]
    fn invalid_escape_code_char() {
        let input = "'\\a'";
        let tokens = tokenize_err(input);

        assert_eq!(tokens.len(), 1);

        assert!(matches!(
            &tokens[0],
            Err(err) if matches!(
                err,
                LexError::InvalidString(_info, sub)
                    if sub.kind == StringLexErrorType::InvalidEscapeSequence
            )
        ));
    }

    #[test]
    fn unknown_percent_operator_keeps_its_text() {
        let tokens = tokenize_err("%xy");

        assert!(matches!(
            &tokens[0],
            Err(LexError::UnexpectedToken(token)) if token.raw_token().raw_text() == "%"
        ));
    }

    #[test]
    fn invalid_escape_code_char_at_end_of_file_is_unclosed() {
        let tokens = tokenize_err("'\\a");

        assert_eq!(tokens.len(), 1);
        assert!(matches!(
            &tokens[0],
            Err(LexError::InvalidString(_, sub)) if sub.kind == StringLexErrorType::Unclosed
        ));
    }

    #[test]
    fn invalid_escape_code_char_keeps_the_next_token() {
        let tokens = tokenize_err("'\\a'\nadd");

        assert_eq!(tokens.len(), 3, "{tokens:?}");
        assert!(matches!(&tokens[1], Ok(t) if *t.token_type() == TokenType::Newline));
    }

    #[test]
    fn newline_chars() {
        let input = "'\\n' 'n' \n ";
        let tokens = tokenize(input);

        assert_eq!(
            tokens,
            vec![
                TokenType::Char('\n'),
                TokenType::Char('n'),
                TokenType::Newline
            ]
        );
    }

    fn tokens<S: Into<String>>(input: S) -> Vec<RVToken> {
        RVLexer::new(input, uuid::Uuid::nil())
            .map(|x| x.unwrap())
            .collect()
    }
    #[test]
    fn first_line_as_newline_increments_index() {
        let input = "\n\n\n     a0  a1";
        let tokens = tokens(input);
        assert_eq!(
            tokens,
            vec![
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Newline,
                TokenType::Symbol("a0".into()),
                TokenType::Symbol("a1".into()),
            ]
        );
        assert_eq!(tokens[0].range().start().zero_idx_line(), 0);
        assert_eq!(tokens[0].range().start().zero_idx_column(), 0);
        assert_eq!(tokens[0].range().start().raw_index(), 0);
        assert_eq!(tokens[0].range().end().zero_idx_line(), 0);
        assert_eq!(tokens[0].range().end().zero_idx_column(), 1);
        assert_eq!(tokens[0].range().end().raw_index(), 1);

        assert_eq!(tokens[1].range().start().zero_idx_line(), 1);
        assert_eq!(tokens[1].range().start().zero_idx_column(), 0);
        assert_eq!(tokens[1].range().start().raw_index(), 1);
        assert_eq!(tokens[1].range().end().zero_idx_line(), 1);
        assert_eq!(tokens[1].range().end().zero_idx_column(), 1);
        assert_eq!(tokens[1].range().end().raw_index(), 2);

        assert_eq!(tokens[2].range().start().zero_idx_line(), 2);
        assert_eq!(tokens[2].range().start().zero_idx_column(), 0);
        assert_eq!(tokens[2].range().start().raw_index(), 2);
        assert_eq!(tokens[2].range().end().zero_idx_line(), 2);
        assert_eq!(tokens[2].range().end().zero_idx_column(), 1);
        assert_eq!(tokens[2].range().end().raw_index(), 3);

        assert_eq!(tokens[3].range().start().zero_idx_line(), 3);
        assert_eq!(tokens[3].range().start().zero_idx_column(), 5);
        assert_eq!(tokens[3].range().start().raw_index(), 8);
        assert_eq!(tokens[3].range().end().zero_idx_line(), 3);
        assert_eq!(tokens[3].range().end().zero_idx_column(), 7);
        assert_eq!(tokens[3].range().end().raw_index(), 10);

        assert_eq!(tokens[4].range().start().zero_idx_line(), 3);
        assert_eq!(tokens[4].range().start().zero_idx_column(), 9);
        assert_eq!(tokens[4].range().start().raw_index(), 12);
        assert_eq!(tokens[4].range().end().zero_idx_line(), 3);
        assert_eq!(tokens[4].range().end().zero_idx_column(), 11);
        assert_eq!(tokens[4].range().end().raw_index(), 14);
    }

    #[test]
    fn label_targets_are_symbols() {
        let input = ".L1: .L1 .text j .L1";
        let tokens = tokens(input);
        assert_eq!(
            tokens,
            vec![
                TokenType::Label(".L1".into()),
                TokenType::Symbol(".L1".into()),
                TokenType::Symbol(".text".into()),
                TokenType::Symbol("j".into()),
                TokenType::Symbol(".L1".into()),
            ]
        );
    }
}
