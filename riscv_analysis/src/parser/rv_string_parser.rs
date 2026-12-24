use uuid::Uuid;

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
    #[must_use]
    pub fn parse_from_text(text: &str) -> RVParserOutput {
        RVFileParser::new(EmptyFileReader::new(text)).parse_source(
            Uuid::new_v4(),
            text.to_string(),
            false,
        )
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::parser::{ParseError, RVInstructionNode};

    #[test]
    fn can_parse_from_text() {
        let parser_output = RVStringParser::parse_from_text("add x1, x10, x11\n");
        assert_eq!(parser_output.nodes.len(), 1);
        assert_eq!(parser_output.errors.len(), 0);
        matches!(&parser_output.nodes[0], RVInstructionNode::Arith(_));
        assert_eq!(parser_output.nodes[0].to_string(), "add ra <- a0, a1");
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
    fn can_parse_label_offset() {
        let parser_output = RVStringParser::parse_from_text("lui a0, %hi(x+4)\nx:\n");
        assert_eq!(parser_output.errors.len(), 0);
        assert_eq!(parser_output.nodes.len(), 1);
    }

    #[test]
    fn can_emit_error_on_label_offset_without_a_number() {
        let parser_output = RVStringParser::parse_from_text("lui a0, %hi(x+)\nx:\n");
        assert!(matches!(
            parser_output.errors.as_slice(),
            [ParseError::UnexpectedToken(_)]
        ));
    }

    #[test]
    fn can_emit_error_on_label_offset_too_large() {
        let parser_output = RVStringParser::parse_from_text("lui a0, %hi(x+99999999999)\nx:\n");
        assert!(matches!(
            parser_output.errors.as_slice(),
            [ParseError::UnexpectedToken(_)]
        ));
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
