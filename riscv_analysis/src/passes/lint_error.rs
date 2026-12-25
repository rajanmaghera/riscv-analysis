use std::rc::Rc;

use uuid::Uuid;

use crate::cfg::Function;

use crate::parser::LabelStringToken;
use crate::parser::RVInstructionNode;
use crate::parser::Range;
use crate::parser::RegisterToken;

use itertools::Itertools;

use super::DiagnosticLocation;
use super::DiagnosticMessage;

/// Use this trait to add extra information to a diagnostic.
pub trait IsRelatedDiagnosticInformation: DiagnosticLocation {
    fn get_description(&self) -> String;
}

pub trait IsSomeDisplayableDiagnostic: DiagnosticLocation {
    fn get_title(&self) -> &'static str;

    /// Get the severity level of this error.
    fn get_severity(&self) -> SeverityLevel;

    /// Get a longer, more verbose explanation.
    ///
    /// If no implementation is provided, then no message is displayed. The string from
    /// `std::fmt::Display` will always be used as the main title string.
    fn get_long_description(&self) -> String {
        String::new()
    }

    /// Get related information to this error.
    fn get_related_information<'a>(
        &'a self,
    ) -> Option<Box<dyn Iterator<Item = &'a dyn IsRelatedDiagnosticInformation> + 'a>> {
        None
    }

    fn get_error_code(&self) -> &'static str;

    /// How sure the analysis is that this diagnostic is a real problem.
    fn get_certainty(&self) -> super::DiagnosticCertainty {
        super::DiagnosticCertainty::Unknown
    }

    /// Related information to this error, as owned items.
    fn related_items(&self) -> Vec<super::RelatedDiagnosticItem> {
        self.get_related_information().map_or_default(|items| {
            items
                .map(|item| super::RelatedDiagnosticItem {
                    file: item.file(),
                    range: item.range(),
                    description: item.get_description(),
                })
                .collect()
        })
    }
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum LintError {
    /// A register 0 is used after a call to function 1 at call site 2
    InvalidUseAfterCall(RegisterToken, Rc<Function>, LabelStringToken),
    InvalidUseBeforeAssignment(RegisterToken),
    OverwriteCalleeSavedRegister(RegisterToken),
    /// The program's first instruction is in a function that the program
    /// also calls, so execution falls into it without a call.
    FirstInstructionIsFunction(RVInstructionNode, Rc<Function>),
    /// A function is entered through a non-conventional way
    ///
    /// If a function has any previous items, it is entered either through the
    /// instruction right before or a (un)conditional jump that is not a function
    /// call.
    ///
    /// (First line in function, line where function is entered through, function)
    InvalidJumpToFunction(RVInstructionNode, RVInstructionNode, Rc<Function>),
    /// Execution can continue past the last instruction of the code.
    FallOffEnd(RVInstructionNode),
    DeadAssignment(RegisterToken),
    SaveToZero(RegisterToken),
    InvalidSegment(RVInstructionNode),
    UnknownEcall(RVInstructionNode),
    /// An instruction is a member of more than one function.
    NodeInManyFunctions(RVInstructionNode, Vec<Rc<Function>>),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SeverityLevel {
    Error,
    Warning,
    Information,
    Hint,
}

impl From<&LintError> for SeverityLevel {
    fn from(val: &LintError) -> Self {
        match val {
            LintError::DeadAssignment(_)
            | LintError::SaveToZero(_)
            | LintError::InvalidSegment(_)
            | LintError::InvalidJumpToFunction(..)
            | LintError::FallOffEnd(_)
            | LintError::FirstInstructionIsFunction(..)
            | LintError::NodeInManyFunctions(..) => SeverityLevel::Warning,
            LintError::UnknownEcall(_)
            | LintError::InvalidUseAfterCall(..)
            | LintError::InvalidUseBeforeAssignment(_)
            | LintError::OverwriteCalleeSavedRegister(_) => SeverityLevel::Error,
        }
    }
}

impl std::fmt::Display for LintError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            LintError::DeadAssignment(_) => write!(f, "Unused value"),
            LintError::SaveToZero(_) => write!(f, "Saving to zero register"),
            LintError::InvalidUseAfterCall(_, func, _) => {
                write!(f, "Invalid use after call to function {}", func.name())
            }
            LintError::InvalidSegment(_) => write!(f, "Node is in the incorrect segment"),
            LintError::InvalidJumpToFunction(..) => write!(f, "Invalid jump to function"),
            LintError::FallOffEnd(_) => write!(f, "Execution can run past the end of the code"),
            LintError::FirstInstructionIsFunction(_, func) => {
                write!(f, "First instruction is in function {}", func.name())
            }
            LintError::UnknownEcall(_) => write!(f, "Unknown ecall"),
            LintError::InvalidUseBeforeAssignment(_) => write!(f, "Invalid use before assignment"),
            LintError::OverwriteCalleeSavedRegister(_) => {
                write!(f, "Overwriting callee-saved register")
            }
            LintError::NodeInManyFunctions(_node, funcs) => {
                write!(
                    f,
                    "Part of multiple functions: {}",
                    funcs.iter().map(|fun| fun.name().to_string()).join(" | ")
                )
            }
        }
    }
}

impl IsSomeDisplayableDiagnostic for LintError {
    fn get_severity(&self) -> SeverityLevel {
        self.into()
    }

    fn related_items(&self) -> Vec<super::RelatedDiagnosticItem> {
        DiagnosticMessage::related(self).unwrap_or_default()
    }

    fn get_error_code(&self) -> &'static str {
        match self {
            LintError::DeadAssignment(_) => "dead-assignment",
            LintError::SaveToZero(_) => "save-to-zero",
            LintError::InvalidUseAfterCall(_, _, _) => "invalid-use-after-call",
            LintError::InvalidUseBeforeAssignment(_) => "invalid-use-before-assignment",
            LintError::InvalidJumpToFunction(_, _, _) => "invalid-jump-to-function",
            LintError::FallOffEnd(_) => "fall-off-end",
            LintError::FirstInstructionIsFunction(_, _) => "first-instruction-is-function",
            LintError::UnknownEcall(_) => "unknown-ecall",
            LintError::InvalidSegment(_) => "invalid-segment",
            LintError::OverwriteCalleeSavedRegister(_) => "overwrite-callee-saved-register",
            LintError::NodeInManyFunctions(_, _) => "node-in-many-functions",
        }
    }

    fn get_title(&self) -> &'static str {
        match self {
            LintError::DeadAssignment(_) => "Unused value",
            LintError::SaveToZero(_) => "Saving to zero register",
            LintError::InvalidUseAfterCall(_, _, _) => "Invalid use after call",
            LintError::InvalidUseBeforeAssignment(_) => "Invalid use before assignment",
            LintError::InvalidJumpToFunction(_, _, _) => "Invalid jump to function",
            LintError::FallOffEnd(_) => "Execution can run past the end of the code",
            LintError::FirstInstructionIsFunction(_, _) => "First instruction is function",
            LintError::UnknownEcall(_) => "Unknown ecall",
            LintError::InvalidSegment(_) => "Invalid segment",
            LintError::OverwriteCalleeSavedRegister(_) => "Overwrite callee-saved register",
            LintError::NodeInManyFunctions(_, _) => "Node in many functions",
        }
    }
}

impl DiagnosticMessage for LintError {
    fn level(&self) -> SeverityLevel {
        self.into()
    }
    fn title(&self) -> String {
        self.to_string()
    }
    fn description(&self) -> String {
        self.to_string()
    }
    fn long_description(&self) -> String {
        match self {
            LintError::InvalidUseBeforeAssignment(_) => {
                "This register is being used before it is assigned to. \
                If you see this, check the following suggestions: \
                - Did you call this code as a function (jal ra <label>) rather than a jump (jal zero <label>)? \
                ".to_string()
            }
            LintError::FallOffEnd(_) => {
                "Nothing stops execution after this instruction, so whatever is in memory \
                after it runs next. End the code with a return, a jump or an exit ecall."
                    .to_string()
            }
            _ => self.description(),
            }
    }
    fn related(&self) -> Option<Vec<super::RelatedDiagnosticItem>> {
        match self {
            LintError::InvalidUseAfterCall(_, func, call_site) => {
                Some(vec![super::RelatedDiagnosticItem {
                    file: call_site.file(),
                    range: call_site.range(),
                    description: format!("Call to function {} occurs here", func.name()),
                }])
            }
            LintError::InvalidJumpToFunction(_, jumped_from, func) => {
                Some(vec![super::RelatedDiagnosticItem {
                    file: jumped_from.file(),
                    range: jumped_from.range(),
                    description: format!("Invalid jump to function {} occurs here", func.name()),
                }])
            }
            _ => None,
        }
    }
}

impl DiagnosticLocation for LintError {
    fn range(&self) -> Range {
        match self {
            LintError::InvalidUseAfterCall(r, _, _)
            | LintError::SaveToZero(r)
            | LintError::InvalidUseBeforeAssignment(r)
            | LintError::OverwriteCalleeSavedRegister(r)
            | LintError::DeadAssignment(r) => r.range(),
            LintError::InvalidJumpToFunction(r, _, _)
            | LintError::FallOffEnd(r)
            | LintError::FirstInstructionIsFunction(r, _)
            | LintError::UnknownEcall(r)
            | LintError::InvalidSegment(r)
            | LintError::NodeInManyFunctions(r, _) => r.range(),
        }
    }

    fn file(&self) -> Uuid {
        match self {
            LintError::InvalidUseAfterCall(r, _, _)
            | LintError::SaveToZero(r)
            | LintError::InvalidUseBeforeAssignment(r)
            | LintError::OverwriteCalleeSavedRegister(r)
            | LintError::DeadAssignment(r) => r.file(),
            LintError::FirstInstructionIsFunction(r, _)
            | LintError::InvalidJumpToFunction(r, _, _)
            | LintError::FallOffEnd(r)
            | LintError::UnknownEcall(r)
            | LintError::InvalidSegment(r)
            | LintError::NodeInManyFunctions(r, _) => r.file(),
        }
    }

    fn raw_text(&self) -> String {
        match self {
            LintError::InvalidUseAfterCall(r, _, _)
            | LintError::SaveToZero(r)
            | LintError::InvalidUseBeforeAssignment(r)
            | LintError::OverwriteCalleeSavedRegister(r)
            | LintError::DeadAssignment(r) => r.raw_text(),
            LintError::FirstInstructionIsFunction(r, _)
            | LintError::InvalidJumpToFunction(r, _, _)
            | LintError::FallOffEnd(r)
            | LintError::UnknownEcall(r)
            | LintError::InvalidSegment(r)
            | LintError::NodeInManyFunctions(r, _) => r.raw_text(),
        }
    }
}
