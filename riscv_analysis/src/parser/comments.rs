#[cfg(test)]
mod tests {
    use crate::parser::{
        ParseError, ProgramEntryType, RVInstructionNode, RVParserOutput, RVStringParser,
    };
    use crate::passes::{DiagnosticLocation, Manager};

    #[test]
    fn can_parse_comments_without_errors() {
        let parser_output =
            RVStringParser::parse_from_text("add x1, x10, x11 #this is my comment\n");
        assert_eq!(parser_output.nodes.len(), 1);
        assert_eq!(parser_output.errors.len(), 0);
        matches!(&parser_output.nodes[0], RVInstructionNode::Arith(_));
        assert_eq!(parser_output.nodes[0].to_string(), "add ra <- a0, a1");
    }

    fn entry_label(parsed: &RVParserOutput) -> Option<&str> {
        parsed
            .entry_label
            .as_ref()
            .map(|label| label.get().as_str())
    }

    fn program_entries(parsed: &RVParserOutput, entry: &ProgramEntryType) -> Vec<String> {
        Manager::gen_full_cfg(parsed, None, entry)
            .unwrap()
            .iter_source()
            .filter(|node| node.is_program_entry())
            .map(|node| node.raw_text())
            .collect()
    }

    const ENTRY_AFTER_FUNCTION: &str = "\
        f:\n ret\n\
        # @entry\n\n# The program starts here\n\
        main:\n jal f\n li a7, 10\n ecall\n";

    #[test]
    fn entry_annotation_marks_next_label() {
        let parsed = RVStringParser::parse_from_text(ENTRY_AFTER_FUNCTION);
        assert!(parsed.errors.is_empty());
        assert_eq!(entry_label(&parsed), Some("main"));
        assert_eq!(
            program_entries(&parsed, &ProgramEntryType::FirstInstruction),
            ["jal f"]
        );
    }

    #[test]
    fn entry_annotation_does_not_replace_requested_entry() {
        let parsed = RVStringParser::parse_from_text(ENTRY_AFTER_FUNCTION);
        assert_eq!(
            program_entries(&parsed, &ProgramEntryType::None),
            Vec::<String>::new()
        );
        let f = parsed
            .all_defined_labels
            .iter()
            .find(|label| *label.get() == "f")
            .unwrap();
        let requested = ProgramEntryType::LookForLabel(f.clone());
        assert_eq!(program_entries(&parsed, &requested), ["ret"]);
    }

    #[test]
    fn other_comments_do_not_mark_entry() {
        let parsed = RVStringParser::parse_from_text("# the @entry\n# @entry point\nmain:\n ret\n");
        assert!(parsed.errors.is_empty());
        assert_eq!(entry_label(&parsed), None);
    }

    #[test]
    fn entry_annotation_without_label_is_reported() {
        for input in [
            "# @entry\nli a0, 1\nmain:\n ret\n",
            "ret\n# @entry",
            "#@entry\n",
        ] {
            let parsed = RVStringParser::parse_from_text(input);
            assert_eq!(entry_label(&parsed), None);
            assert!(matches!(
                parsed.errors.as_slice(),
                [ParseError::EntryPointWithoutLabel(_)]
            ));
        }
    }

    #[test]
    fn second_entry_annotation_is_reported() {
        let parsed =
            RVStringParser::parse_from_text("# @entry\nmain:\n ret\n# @entry\nother:\n ret\n");
        assert_eq!(entry_label(&parsed), Some("main"));
        assert!(matches!(
            parsed.errors.as_slice(),
            [ParseError::MultipleEntryPoints(..)]
        ));
        assert_eq!(parsed.errors[0].range().start().zero_idx_line(), 3);
    }
}
