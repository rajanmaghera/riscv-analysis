use super::{EmptyFileReader, RVFileParser, RVParserOutput};

/// A simplified parser to read a string into `ParserNodes`, for testing.
pub struct RVStringParser;

impl RVStringParser {
    /// Parse a string representation into a list of `ParserNodes` and `ParseErrors`,
    /// for test purposes.
    ///
    /// This is a top-level function that is used to parse RISC-V assmebly text
    /// into parser nodes. It is a wrapper for `RVParser` and should only be
    /// used for test purposes, as it does not handle file reading.
    ///
    /// ```
    /// use riscv_analysis::parser::{RVStringParser, RVInstructionNode};
    /// let parser_output = RVStringParser::parse_from_text("add x1, x10, x11\n");
    /// assert_eq!(parser_output.nodes.len(), 1);
    /// assert_eq!(parser_output.errors.len(), 0);
    /// matches!(&parser_output.nodes[0], RVInstructionNode::Arith(_));
    /// assert_eq!(parser_output.nodes[0].to_string(), "add ra <- a0, a1");
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if there is an internal error.
    #[must_use]
    pub fn parse_from_text(text: &str) -> RVParserOutput {
        let mut parser = RVFileParser::new(EmptyFileReader::new(text));
        parser
            .parse_from_file(EmptyFileReader::get_file_path(), false)
            .unwrap()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::parser::{ParseError, RVInstructionNode};
    use crate::passes::DiagnosticLocation;

    #[test]
    fn can_parse_from_text() {
        let parser_output = RVStringParser::parse_from_text("add x1, x10, x11\n");
        assert_eq!(parser_output.nodes.len(), 1);
        assert_eq!(parser_output.errors.len(), 0);
        matches!(&parser_output.nodes[0], RVInstructionNode::Arith(_));
        assert_eq!(parser_output.nodes[0].to_string(), "add ra <- a0, a1");
    }

    #[test]
    fn code_after_a_closed_macro_is_parsed() {
        for end in [".endm", ".endmacro", ".end_macro"] {
            for last in ["", "\n"] {
                let text =
                    format!(".macro set reg\nli \\reg, 1\nli a1, 2\n{end}\nadd x1, x10, x11{last}");
                let output = RVStringParser::parse_from_text(&text);
                assert_eq!(output.nodes.len(), 1, "{text}");
                assert_eq!(output.nodes[0].to_string(), "add ra <- a0, a1");
                assert_eq!(output.errors.len(), 1, "{text}");
                assert!(matches!(&output.errors[0], ParseError::Unsupported(_)));
            }
        }
    }

    #[test]
    fn unclosed_macro_is_reported_on_its_first_line() {
        for last in ["", "\n"] {
            let text = format!("add x1, x10, x11\n.macro panic\nmov x0, #0{last}");
            let output = RVStringParser::parse_from_text(&text);
            assert_eq!(output.nodes.len(), 1, "{text}");
            assert_eq!(output.errors.len(), 1, "{text}");
            assert!(matches!(&output.errors[0], ParseError::UnclosedMacro(_)));
            assert_eq!(output.errors[0].raw_text(), ".macro");
            assert_eq!(output.errors[0].range().start().zero_idx_line(), 1);
        }
    }

    #[test]
    fn can_emit_parse_errors() {
        let parser_output =
            RVStringParser::parse_from_text("add x1, x10, x11\nadd x1, x10, x11\njall");
        assert_eq!(parser_output.nodes.len(), 2);
        assert_eq!(parser_output.errors.len(), 1);
        matches!(&parser_output.nodes[0], RVInstructionNode::Arith(_));
        matches!(&parser_output.nodes[1], RVInstructionNode::Arith(_));
        matches!(&parser_output.errors[0], ParseError::UnexpectedToken(_));
    }

    #[test]
    fn can_emit_error_on_include_directive() {
        let parser_output = RVStringParser::parse_from_text(".include \"file.s\"");
        assert_eq!(parser_output.nodes.len(), 0);
        assert_eq!(parser_output.errors.len(), 1);
        matches!(&parser_output.errors[0], ParseError::FileNotFound(_));
    }

    #[test]
    fn can_emit_error_on_self_reference() {
        let text = format!(".include \"{}\"\n", EmptyFileReader::get_file_path());
        let parser_output = RVStringParser::parse_from_text(&text);
        assert_eq!(parser_output.nodes.len(), 0);
        assert_eq!(parser_output.errors.len(), 1);
        matches!(&parser_output.errors[0], ParseError::FileNotFound(_));
    }

    #[test]
    fn can_parse_data_values_before_a_blank_line() {
        let parser_output = RVStringParser::parse_from_text(
            ".data\nx:\n.word 0\n\n.byte 1, 2\n\n.text\nadd x1, x10, x11\n",
        );
        assert_eq!(parser_output.errors.len(), 0);
        assert_eq!(parser_output.nodes.len(), 1);
    }

    #[test]
    fn can_parse_data_values_on_continuation_lines() {
        let parser_output =
            RVStringParser::parse_from_text(".data\n.word 1, 2\n3, 4\n.text\nadd x1, x10, x11\n");
        assert_eq!(parser_output.errors.len(), 0);
        assert_eq!(parser_output.nodes.len(), 1);
    }

    #[test]
    fn can_emit_error_on_unexpected_character() {
        for text in [
            "add x1, x10, x11 ?\nadd x1, x10, x11\n",
            "/* c */\nadd x1, x10, x11\n",
            "add x1, x10, x11 \u{e9}\n",
        ] {
            let parser_output = RVStringParser::parse_from_text(text);
            assert!(!parser_output.errors.is_empty(), "{text:?}");
        }
    }
}
