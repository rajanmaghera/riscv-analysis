use crate::cfg::{Cfg, Segment};
use crate::parser::InstructionProperties;
use crate::passes::{
    DiagnosticBuilder, DiagnosticCertainty, DiagnosticLocation, DiagnosticManager, LintPass,
};

/// Check for jumps, branches and calls to a label in the data segment.
///
/// The bytes at such a label are data, not instructions.
#[non_exhaustive]
pub struct JumpToDataPass;
impl JumpToDataPass {
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for JumpToDataPass {
    fn default() -> Self {
        Self::new()
    }
}

impl LintPass for JumpToDataPass {
    fn get_pass_name(&self) -> &'static str {
        "jump-to-data"
    }
    fn run(&self, cfg: &Cfg, errors: &mut DiagnosticManager) {
        for node in cfg.iter_source() {
            if node.segment() != Segment::Text {
                continue;
            }
            let Some(target) = node.jumps_to().or(node.calls_to()) else {
                continue;
            };
            let Some(definition) = cfg.get_data_label(&target) else {
                continue;
            };
            errors.push(
                DiagnosticBuilder::new("jump-to-data", "Jump to a label in the data segment")
                    .description(format!(
                        "The label {target} is in the data segment, so this would run data as \
                         if it were instructions. Jump to a label in the text segment instead."
                    ))
                    .with_certainty(DiagnosticCertainty::IsTrueIfAssumptionsAreMet)
                    .related("The label is defined here", definition.as_raw_token())
                    .is_warning_on(node.as_ref()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::Manager;

    fn reported_text(input: &str) -> Vec<String> {
        let parser_output = RVStringParser::parse_from_text(input);
        assert!(
            parser_output.errors.is_empty(),
            "{:?}",
            parser_output.errors
        );
        let cfg = Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction)
            .unwrap();
        JumpToDataPass::new()
            .run_single_pass_along_cfg(&cfg)
            .iter()
            .map(DiagnosticLocation::raw_text)
            .collect()
    }

    #[test]
    fn reports_jumps_branches_and_calls_to_data() {
        let text = reported_text("main:\nbeqz a0, x\njal x\nj x\n.data\nx:\n.word 1\n");
        assert_eq!(text, vec!["beqz a0, x", "jal x", "j x"]);
    }

    #[test]
    fn reports_a_data_label_that_comes_before_the_code() {
        let text = reported_text(".data\nx:\n.word 1\n.text\nmain:\nj x\n");
        assert_eq!(text, vec!["j x"]);
    }

    #[test]
    fn allows_text_labels_and_loading_a_data_address() {
        let text = reported_text(
            ".data\nx:\n.word 1\n.text\nmain:\nla t0, x\nlw t0, 0(t0)\nbeqz t0, end\nj main\nend:\nli a7, 10\necall\n",
        );
        assert!(text.is_empty(), "{text:?}");
    }

    #[test]
    fn allows_labels_after_returning_to_the_text_segment() {
        for (enter, leave) in [
            (".section .rodata", ".previous"),
            (".pushsection .rodata", ".popsection"),
            (".data", ".ktext"),
        ] {
            let text = reported_text(&format!(
                "main:\njal f\nli a7, 10\necall\n{enter}\nmsg: .string \"hi\"\n{leave}\nf:\nli a0, 1\nbeqz a0, l\nli a0, 2\nl:\nret\n"
            ));
            assert!(text.is_empty(), "{leave}: {text:?}");
        }
    }

    #[test]
    fn allows_labels_in_other_text_sections() {
        let text = reported_text(
            ".section .text.start\nmain:\nj end\n.data\n.word 1\n.section .text.end\nend:\nli a7, 10\necall\n",
        );
        assert!(text.is_empty(), "{text:?}");
    }
}
