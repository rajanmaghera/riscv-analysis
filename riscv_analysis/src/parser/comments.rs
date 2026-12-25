use std::collections::HashMap;

use super::{FunctionRegisters, LabelStringToken, ParseError, With};

const ENTRY_POINT_ANNOTATION: &str = "@entry";
const SIGNATURE_ANNOTATION: &str = "@signature";

/// A comment that says something about the label after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Annotation {
    /// `# @entry`: the program starts at the label.
    EntryPoint,
    /// `# @signature a0,a1:a0`: the label is a function with these argument
    /// and return registers, or `None` if they are malformed.
    Signature(Option<FunctionRegisters>),
}

impl Annotation {
    /// Read the text of a comment, without the `#`. Returns `None` for an
    /// ordinary comment.
    #[must_use]
    pub fn from_comment(comment: &str) -> Option<Self> {
        let comment = comment.trim();
        if comment == ENTRY_POINT_ANNOTATION {
            return Some(Self::EntryPoint);
        }
        let (name, registers) = comment
            .split_once(char::is_whitespace)
            .unwrap_or((comment, ""));
        (name == SIGNATURE_ANNOTATION).then(|| Self::Signature(registers.trim().parse().ok()))
    }
}

/// What the annotations of a program say about its labels.
#[derive(Default)]
pub(super) struct LabelAnnotations {
    pub entry_label: Option<LabelStringToken>,
    pub function_signatures: HashMap<LabelStringToken, FunctionRegisters>,
}

impl LabelAnnotations {
    /// Record an annotation and the label after it. Returns the error to
    /// report if the annotation cannot be used.
    pub fn record(
        &mut self,
        annotation: &With<Annotation>,
        label: Option<&LabelStringToken>,
    ) -> Option<ParseError> {
        let token = Box::new(annotation.token().clone());
        match (annotation.get(), label) {
            (Annotation::EntryPoint, None) => Some(ParseError::EntryPointWithoutLabel(token)),
            (Annotation::EntryPoint, Some(label)) => {
                if let Some(marked) = &self.entry_label {
                    return Some(ParseError::MultipleEntryPoints(token, marked.clone()));
                }
                self.entry_label = Some(label.clone());
                None
            }
            (Annotation::Signature(None), _) => Some(ParseError::MalformedSignature(token)),
            (Annotation::Signature(Some(_)), None) => {
                Some(ParseError::SignatureWithoutLabel(token))
            }
            (Annotation::Signature(Some(registers)), Some(label)) => {
                if self.function_signatures.contains_key(label) {
                    return Some(ParseError::MultipleSignatures(token, label.clone()));
                }
                self.function_signatures.insert(label.clone(), *registers);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::cfg::RegisterSet;
    use crate::parser::{
        FunctionRegisters, ParseError, ProgramEntryType, RVInstructionNode, RVParserOutput,
        RVStringParser,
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

    fn signatures(parsed: &RVParserOutput) -> Vec<(&str, FunctionRegisters)> {
        let mut signatures: Vec<_> = parsed
            .function_signatures
            .iter()
            .map(|(label, registers)| (label.get().as_str(), *registers))
            .collect();
        signatures.sort_by_key(|(name, _)| *name);
        signatures
    }

    #[test]
    fn signature_annotation_applies_to_next_label() {
        let parsed = RVStringParser::parse_from_text(
            "# @signature a0,a1:a0\n\n# Adds\nf:\n ret\n#@signature :\ng: ret\n",
        );
        assert!(parsed.errors.is_empty());
        assert_eq!(
            signatures(&parsed),
            [
                ("f", "a0,a1:a0".parse().unwrap()),
                ("g", ":".parse().unwrap())
            ]
        );
    }

    #[test]
    fn entry_and_signature_annotations_can_share_a_label() {
        for input in [
            "# @entry\n# @signature a0:a0\nmain:\n ret\n",
            "# @signature a0:a0\n# @entry\nmain:\n ret\n",
        ] {
            let parsed = RVStringParser::parse_from_text(input);
            assert!(parsed.errors.is_empty());
            assert_eq!(entry_label(&parsed), Some("main"));
            assert_eq!(signatures(&parsed), [("main", "a0:a0".parse().unwrap())]);
        }
    }

    #[test]
    fn requested_signature_replaces_annotation() {
        let parsed = RVStringParser::parse_from_text(
            "# @signature a0:a0\nf:\n ret\n# @signature a1:a1\ng:\n ret\n",
        );
        let f = parsed
            .all_defined_labels
            .iter()
            .find(|label| *label.get() == "f")
            .unwrap();
        let none = RegisterSet::new();
        let resolved = parsed
            .resolve_function_signatures(Some([(f.clone(), none, none)].into()))
            .unwrap();
        assert_eq!(resolved.len(), 2);
        assert!(resolved.contains(&(f.clone(), none, none)));
    }

    #[test]
    fn unusable_signature_annotations_are_reported() {
        let errors = |input| RVStringParser::parse_from_text(input).errors;
        for input in ["# @signature\nf: ret\n", "# @signature a0:b0\nf: ret\n"] {
            assert!(matches!(
                errors(input).as_slice(),
                [ParseError::MalformedSignature(_)]
            ));
        }
        assert!(matches!(
            errors("# @signature a0:a0\nret\n").as_slice(),
            [ParseError::SignatureWithoutLabel(_)]
        ));
        assert!(matches!(
            errors("# @signature a0:a0\n# @signature a1:a0\nf: ret\n").as_slice(),
            [ParseError::MultipleSignatures(..)]
        ));
    }
}
