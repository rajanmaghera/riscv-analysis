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
    use crate::cfg::Segment;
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

    fn segments(text: &str) -> Vec<Segment> {
        let parser_output = RVStringParser::parse_from_text(text);
        assert!(
            parser_output.errors.is_empty(),
            "{:?}",
            parser_output.errors
        );
        parser_output
            .nodes
            .iter()
            .map(RVInstructionNode::segment)
            .collect()
    }

    #[test]
    fn previous_returns_to_the_last_segment() {
        assert_eq!(
            segments("nop\n.section .rodata\nnop\n.previous\nnop\n.previous\nnop\n"),
            [Segment::Text, Segment::Data, Segment::Text, Segment::Data]
        );
    }

    #[test]
    fn popsection_returns_to_the_segment_before_pushsection() {
        assert_eq!(
            segments(
                ".pushsection .rodata, \"a\"\n.pushsection .text\nnop\n.data\n.popsection\nnop\n.popsection\nnop\n"
            ),
            [Segment::Text, Segment::Data, Segment::Text]
        );
    }

    #[test]
    fn popsection_restores_the_previous_segment() {
        assert_eq!(
            segments(".data\n.text\n.pushsection .text\n.popsection\n.previous\nnop\n"),
            [Segment::Data]
        );
    }

    #[test]
    fn kernel_directives_switch_segment() {
        assert_eq!(
            segments(".kdata\nnop\n.ktext 0x80000180\nnop\n.kdata 0x90000000\nnop\n.ktext\nnop\n"),
            [Segment::Data, Segment::Text, Segment::Data, Segment::Text]
        );
    }

    #[test]
    fn unmatched_section_returns_are_reported() {
        for text in [".previous\nnop\n", ".data\n.text\n.popsection\nnop\n"] {
            let parser_output = RVStringParser::parse_from_text(text);
            assert_eq!(parser_output.nodes.len(), 1);
            assert_eq!(parser_output.nodes[0].segment(), Segment::Text);
            assert!(
                matches!(parser_output.errors[..], [ParseError::Unsupported(_)]),
                "{text:?}"
            );
        }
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
