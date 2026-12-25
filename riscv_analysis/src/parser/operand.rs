use std::collections::BTreeSet;

use super::{
    is_float_register, CsrImm, ExpectedType, Imm, LabelString, LexError, RVRegister, RVToken,
    TokenType, With,
};

/// A value that the parser reads from a single token.
///
/// Each operand names the item that the user sees when a token cannot be
/// converted, so an error always describes what the parser tried to read.
pub trait Operand: TryFrom<RVToken> {
    const EXPECTED: ExpectedType;
}

impl Operand for RVRegister {
    const EXPECTED: ExpectedType = ExpectedType::Register;
}

impl Operand for Imm {
    const EXPECTED: ExpectedType = ExpectedType::Imm;
}

impl Operand for CsrImm {
    const EXPECTED: ExpectedType = ExpectedType::CsrImm;
}

impl Operand for LabelString {
    const EXPECTED: ExpectedType = ExpectedType::Label;
}

impl Operand for String {
    const EXPECTED: ExpectedType = ExpectedType::Symbol;
}

/// A left parenthesis.
pub struct LParen;

impl TryFrom<RVToken> for LParen {
    type Error = ();

    fn try_from(value: RVToken) -> Result<Self, Self::Error> {
        match value.token_type() {
            TokenType::LParen => Ok(LParen),
            _ => Err(()),
        }
    }
}

impl Operand for LParen {
    const EXPECTED: ExpectedType = ExpectedType::LParen;
}

/// A right parenthesis.
pub struct RParen;

impl TryFrom<RVToken> for RParen {
    type Error = ();

    fn try_from(value: RVToken) -> Result<Self, Self::Error> {
        match value.token_type() {
            TokenType::RParen => Ok(RParen),
            _ => Err(()),
        }
    }
}

impl Operand for RParen {
    const EXPECTED: ExpectedType = ExpectedType::RParen;
}

/// A floating-point register, of which only the presence is known.
pub struct FloatRegister;

impl TryFrom<RVToken> for FloatRegister {
    type Error = ();

    fn try_from(value: RVToken) -> Result<Self, Self::Error> {
        match value.token_type() {
            TokenType::Symbol(s) if is_float_register(s) => Ok(FloatRegister),
            _ => Err(()),
        }
    }
}

impl Operand for FloatRegister {
    const EXPECTED: ExpectedType = ExpectedType::Register;
}

/// Text that may be written with or without quotes.
#[derive(Clone)]
pub struct Text(pub String);

impl TryFrom<RVToken> for Text {
    type Error = ();

    fn try_from(value: RVToken) -> Result<Self, Self::Error> {
        match value.token_type() {
            TokenType::Symbol(s) | TokenType::String(s) => Ok(Text(s.clone())),
            _ => Err(()),
        }
    }
}

impl Operand for Text {
    const EXPECTED: ExpectedType = ExpectedType::String;
}

/// A token that can be one of several operands.
///
/// Every operand that is tried without success is remembered, so the error
/// lists the alternatives that the parser accepts at this position.
pub struct OperandChoice {
    token: RVToken,
    tried: BTreeSet<ExpectedType>,
}

impl OperandChoice {
    pub fn new(token: RVToken) -> Self {
        OperandChoice {
            token,
            tried: BTreeSet::new(),
        }
    }

    pub fn try_as<T: Operand>(&mut self) -> Option<With<T>> {
        let operand = T::try_from(self.token.clone()).ok();
        if operand.is_none() {
            self.tried.insert(T::EXPECTED);
        }
        operand.map(|x| With::new(x, self.token.clone()))
    }

    pub fn into_error(self) -> LexError {
        LexError::Expected(self.tried.into_iter().collect(), Box::new(self.token))
    }
}

#[cfg(test)]
mod tests {
    use crate::parser::RVStringParser;

    fn expected(source: &str) -> String {
        let message = RVStringParser::parse_from_text(source).errors[0].to_string();
        message.split(", found").next().unwrap().to_string()
    }

    #[test]
    fn single_operands_name_what_was_expected() {
        assert_eq!(expected("add a0, 5, a1\n"), "Expected REGISTER");
        assert_eq!(expected("addi a0, a1, a2\n"), "Expected IMMEDIATE");
        assert_eq!(expected("beq a0, a1, a2\n"), "Expected LABEL");
        assert_eq!(expected("csrrw a0, a1, a2\n"), "Expected CSR-IMMEDIATE");
        assert_eq!(expected("lw a0, 4(a1 a2\n"), "Expected RPAREN");
        assert_eq!(expected("flw a0, 0(sp)\n"), "Expected REGISTER");
        assert_eq!(expected(".include (\n"), "Expected STRING");
        assert_eq!(expected(".type main, (\n"), "Expected SYMBOL");
    }

    #[test]
    fn alternatives_name_every_operand_that_was_tried() {
        assert_eq!(expected("jal )\n"), "Expected REGISTER or LABEL");
        assert_eq!(
            expected("lw a0, a1\n"),
            "Expected LABEL or IMMEDIATE or LPAREN"
        );
        assert_eq!(
            expected("sw a0, a1\n"),
            "Expected LABEL or IMMEDIATE or LPAREN"
        );
    }

    #[test]
    fn unknown_statements_expect_an_instruction_or_directive() {
        assert_eq!(expected("foo a0\n"), "Expected INSTRUCTION or DIRECTIVE");
    }
}
