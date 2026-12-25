use std::fmt::Display;

use uuid::Uuid;

use crate::{
    passes::{DiagnosticLocation, DiagnosticMessage, SeverityLevel},
    reader::FileReaderError,
};

use super::{
    Annotation, LabelString, LabelStringToken, RVToken, StringLexError, StringLexErrorType, With,
};

#[derive(Debug, Clone)]
/// Lexer error
///
/// These are errors that tell the parser to deal with separately. This do not
/// inherently mean that the code is wrong, but rather that the parser must go
/// down an alternate path to parse the code.
pub enum LexError {
    Expected(Vec<ExpectedType>, Box<RVToken>),
    IsNewline(Box<RVToken>),
    IgnoredWithWarning(Box<RVToken>),
    IgnoredWithoutWarning,
    /// Ignore the rest of the current line without a warning.
    IgnoredLineWithoutWarning,
    UnexpectedToken(Box<RVToken>),
    UnexpectedEOF,
    UnexpectedError(Box<RVToken>),
    UnknownDirective(Box<RVToken>),
    UnsupportedDirective(Box<RVToken>),
    /// A comment that says something about the next label.
    Annotation(Box<With<Annotation>>),
    InvalidString(Box<RVToken>, Box<StringLexError>),
    IncludeFile(Box<With<String>>),
    GlobalDef(Box<With<LabelString>>),
}

#[derive(Debug, Clone)]
/// Parser error
///
/// These are errors that tell the user their code is wrong. These are errors
/// that the parser recovers from by skipping the line, and continuing to parse
/// the rest of the file. The user should see these errors within their editor
pub enum ParseError {
    Expected(Vec<ExpectedType>, Box<RVToken>),
    Unsupported(Box<RVToken>),
    UnexpectedToken(Box<RVToken>),
    UnexpectedError(Box<RVToken>),
    UnknownDirective(Box<RVToken>),
    CyclicDependency(Box<RVToken>),
    /// An entry point annotation that is not followed by a label.
    EntryPointWithoutLabel(Box<RVToken>),
    /// An entry point annotation after another one, which marked this label.
    MultipleEntryPoints(Box<RVToken>, LabelStringToken),
    /// A signature annotation whose registers cannot be read.
    MalformedSignature(Box<RVToken>),
    /// A signature annotation that is not followed by a label.
    SignatureWithoutLabel(Box<RVToken>),
    /// A signature annotation after another one for the same label.
    MultipleSignatures(Box<RVToken>, LabelStringToken),
    FileNotFound(With<String>),
    IOError(With<String>, String),
    InvalidString(Box<RVToken>, Box<StringLexError>),
}

impl FileReaderError {
    #[must_use]
    pub fn to_parse_error(&self, path: With<String>) -> ParseError {
        match self {
            FileReaderError::InternalFileNotFound | FileReaderError::Unexpected => {
                ParseError::UnexpectedError(Box::new(path.token().clone()))
            }
            FileReaderError::FileAlreadyRead(_) => {
                ParseError::CyclicDependency(Box::new(path.token().clone()))
            }
            FileReaderError::InvalidPath => ParseError::FileNotFound(path),
            FileReaderError::IOErr(e) => ParseError::IOError(path, e.clone()),
        }
    }
}

impl Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ParseError::Expected(expected, found) => {
                write!(
                    f,
                    "Expected {}, found {}",
                    expected
                        .iter()
                        .map(std::string::ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(" or "),
                    found.token_type()
                )
            }
            ParseError::Unsupported(_) => write!(f, "Unsupported operation"),
            ParseError::UnexpectedToken(_) => write!(f, "Unexpected token"),
            ParseError::UnexpectedError(_) => write!(f, "Unexpected error"),
            ParseError::UnknownDirective(_) => write!(f, "Unknown directive"),
            ParseError::CyclicDependency(_) => write!(f, "Cyclic dependency"),
            ParseError::EntryPointWithoutLabel(_) => {
                write!(f, "Entry point annotation without a label")
            }
            ParseError::MultipleEntryPoints(..) => write!(f, "Multiple entry point annotations"),
            ParseError::MalformedSignature(_) => write!(f, "Malformed signature annotation"),
            ParseError::SignatureWithoutLabel(_) => {
                write!(f, "Signature annotation without a label")
            }
            ParseError::MultipleSignatures(..) => write!(f, "Multiple signature annotations"),
            ParseError::FileNotFound(file) => write!(f, "File not found: {file}"),
            ParseError::IOError(file, err) => write!(f, "IO Error: {file} ({err})"),
            ParseError::InvalidString(_info, _kind) => {
                write!(f, "Invalid string")
            }
        }
    }
}

impl DiagnosticMessage for ParseError {
    fn related(&self) -> Option<Vec<crate::passes::RelatedDiagnosticItem>> {
        None
    }
    fn level(&self) -> SeverityLevel {
        self.into()
    }
    fn title(&self) -> String {
        self.to_string()
    }
    fn description(&self) -> String {
        self.long_description()
    }
    fn long_description(&self) -> String {
        match self {
            ParseError::Expected(expected, found) => format!(
                "Expected {0}, found {1}.\n\n\
                The program found a {1} when it expected a {0}. This might be due to a typo or\
                the wrong or unsupported itembeing entered.",
                expected
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" or "),
                found.to_string()
            ),
            ParseError::Unsupported(_) => "Unsupported operation.\n\n\
                This token or directive is not supported by this program. Please file a bug report or ignore\
                this error.".to_string(),
            ParseError::UnexpectedToken(_) => "Unexpected token.\n\n\
            This token was not expected here. This is likely a typo or an unsupported item."
                .to_string(),
            ParseError::UnexpectedError(_) => {
                "Unexpected error. Please file a bug preport.".to_string()
            }
            ParseError::UnknownDirective(token) => format!("Unknown directive {0}\n\n\
                This directive is not recognized by the program. Please file a bug report or ignore this error.
            ", token.token_type()),
            ParseError::CyclicDependency(_) => "There is a cyclic dependency between files.\n\n\
                This is likely due to a file importing itself or a file importing a file that imports it.\
                Please remove the cyclic dependency to fix this error.
            ".to_string(),
            ParseError::EntryPointWithoutLabel(_) => "This annotation marks the next label as the \
                program entry point, but it is not followed by a label.\n\n\
                Only blank lines and other comments may be between the annotation and the label."
                .to_string(),
            ParseError::MultipleEntryPoints(_, label) => format!(
                "The label {label} is already marked as the program entry point.\n\n\
                A program can only have one entry point, so this annotation is ignored."
            ),
            ParseError::MalformedSignature(_) => "The registers of a signature annotation are \
                written as arguments, a colon, then return values, with commas and no spaces \
                between registers.\n\n\
                For example, \"# @signature a0,a1:a0\" is a function that takes a0 and a1 and \
                returns a0. Either side may be empty."
                .to_string(),
            ParseError::SignatureWithoutLabel(_) => "This annotation gives the signature of the \
                function at the next label, but it is not followed by a label.\n\n\
                Only blank lines and other comments may be between the annotation and the label."
                .to_string(),
            ParseError::MultipleSignatures(_, label) => format!(
                "The function {label} already has a signature.\n\n\
                A function can only have one signature, so this annotation is ignored."
            ),
            ParseError::FileNotFound(file) => format!("File not found: {file}"),
            ParseError::IOError(file, err) => format!("IO Error: {file} ({err})"),
            ParseError::InvalidString(_, e) => {
                match e.kind {
                    StringLexErrorType::InvalidEscapeSequence => {
                        "String contains an invalid escape sequence".to_string()
                    }
                    StringLexErrorType::Unclosed => {
                        "String is missing closing quote".to_string()
                    }
                    StringLexErrorType::ContainsNewline => {
                        "String spans multiple lines".to_string()
                    }
                }
            }
        }
    }
}

impl PartialEq for dyn DiagnosticLocation {
    fn eq(&self, other: &dyn DiagnosticLocation) -> bool {
        self.range() == other.range() && self.file() == other.file()
    }
}

impl PartialOrd for dyn DiagnosticLocation {
    fn partial_cmp(&self, other: &dyn DiagnosticLocation) -> Option<std::cmp::Ordering> {
        if self.file() == other.file() {
            self.range().partial_cmp(&other.range())
        } else {
            None
        }
    }
}

impl DiagnosticLocation for ParseError {
    fn raw_text(&self) -> String {
        match self {
            ParseError::Expected(_, info)
            | ParseError::Unsupported(info)
            | ParseError::UnexpectedToken(info)
            | ParseError::UnexpectedError(info)
            | ParseError::UnknownDirective(info)
            | ParseError::InvalidString(info, _)
            | ParseError::EntryPointWithoutLabel(info)
            | ParseError::MultipleEntryPoints(info, _)
            | ParseError::MalformedSignature(info)
            | ParseError::SignatureWithoutLabel(info)
            | ParseError::MultipleSignatures(info, _)
            | ParseError::CyclicDependency(info) => info.raw_text(),
            ParseError::FileNotFound(file) | ParseError::IOError(file, _) => file.raw_text(),
        }
    }

    fn file(&self) -> Uuid {
        match self {
            ParseError::Expected(_, info)
            | ParseError::Unsupported(info)
            | ParseError::UnexpectedToken(info)
            | ParseError::UnexpectedError(info)
            | ParseError::UnknownDirective(info)
            | ParseError::InvalidString(info, _)
            | ParseError::EntryPointWithoutLabel(info)
            | ParseError::MultipleEntryPoints(info, _)
            | ParseError::MalformedSignature(info)
            | ParseError::SignatureWithoutLabel(info)
            | ParseError::MultipleSignatures(info, _)
            | ParseError::CyclicDependency(info) => info.file(),
            ParseError::FileNotFound(file) | ParseError::IOError(file, _) => file.file(),
        }
    }

    fn range(&self) -> super::Range {
        match self {
            ParseError::Expected(_, info)
            | ParseError::Unsupported(info)
            | ParseError::UnexpectedToken(info)
            | ParseError::UnexpectedError(info)
            | ParseError::UnknownDirective(info)
            | ParseError::InvalidString(info, _)
            | ParseError::EntryPointWithoutLabel(info)
            | ParseError::MultipleEntryPoints(info, _)
            | ParseError::MalformedSignature(info)
            | ParseError::SignatureWithoutLabel(info)
            | ParseError::MultipleSignatures(info, _)
            | ParseError::CyclicDependency(info) => info.range(),
            ParseError::FileNotFound(file) | ParseError::IOError(file, _) => file.range(),
        }
    }
}

impl From<&ParseError> for SeverityLevel {
    fn from(e: &ParseError) -> Self {
        match e {
            ParseError::Expected(_, _)
            | ParseError::Unsupported(_)
            | ParseError::UnexpectedToken(_)
            | ParseError::UnexpectedError(_)
            | ParseError::UnknownDirective(_)
            | ParseError::CyclicDependency(_)
            | ParseError::EntryPointWithoutLabel(_)
            | ParseError::MultipleEntryPoints(..)
            | ParseError::MalformedSignature(_)
            | ParseError::SignatureWithoutLabel(_)
            | ParseError::MultipleSignatures(..)
            | ParseError::FileNotFound(_)
            | ParseError::InvalidString(..)
            | ParseError::IOError(_, _) => SeverityLevel::Error,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ExpectedType {
    Register,
    Imm,
    Label,
    LParen,
    RParen,
    CsrImm,
    Inst,
    String,
    Directive,
    Symbol,
}

impl std::fmt::Display for ExpectedType {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ExpectedType::Register => write!(f, "REGISTER"),
            ExpectedType::Imm => write!(f, "IMMEDIATE"),
            ExpectedType::Label => write!(f, "LABEL"),
            ExpectedType::LParen => write!(f, "LPAREN"),
            ExpectedType::RParen => write!(f, "RPAREN"),
            ExpectedType::CsrImm => write!(f, "CSR-IMMEDIATE"),
            ExpectedType::Inst => write!(f, "INSTRUCTION"),
            ExpectedType::String => write!(f, "STRING"),
            ExpectedType::Directive => write!(f, "DIRECTIVE"),
            ExpectedType::Symbol => write!(f, "SYMBOL"),
        }
    }
}
