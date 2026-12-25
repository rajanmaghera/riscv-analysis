use std::str::FromStr;

use super::RVRegister;
use crate::cfg::RegisterSet;

/// The argument and return registers of a function, written `a0,a1:a0`.
/// Either side may be empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionRegisters {
    pub arguments: RegisterSet,
    pub returns: RegisterSet,
}

impl FromStr for FunctionRegisters {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error_msg = "function registers not in format \"a0,a1:a0\"";
        let (arguments, returns) = s.split_once(':').ok_or(error_msg)?;
        Ok(Self {
            arguments: parse_registers(arguments).ok_or(error_msg)?,
            returns: parse_registers(returns).ok_or(error_msg)?,
        })
    }
}

fn parse_registers(list: &str) -> Option<RegisterSet> {
    list.split(',')
        .filter(|name| !name.is_empty())
        .map(|name| RVRegister::from_str(name).ok())
        .collect()
}

/// A function's name and registers, written `func_name:a0,a1:a0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionDef {
    pub name: String,
    pub registers: FunctionRegisters,
}

impl FromStr for FunctionDef {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error_msg = "function name not in format \"func_name:a0,a1:a0\"";
        let (name, registers) = s.split_once(':').ok_or(error_msg)?;
        Ok(Self {
            name: name.to_string(),
            registers: registers.parse().map_err(|_| error_msg)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registers(arguments: &[RVRegister], returns: &[RVRegister]) -> FunctionRegisters {
        FunctionRegisters {
            arguments: arguments.iter().copied().collect(),
            returns: returns.iter().copied().collect(),
        }
    }

    #[test]
    fn parses_function_registers() {
        let expected = registers(&[RVRegister::X10, RVRegister::X11], &[RVRegister::X10]);
        assert_eq!("a0,a1:a0".parse(), Ok(expected));
        assert_eq!(":".parse(), Ok(registers(&[], &[])));
        assert_eq!(
            "f:a0,a1:a0".parse(),
            Ok(FunctionDef {
                name: "f".to_string(),
                registers: expected,
            })
        );
    }

    #[test]
    fn rejects_malformed_function_registers() {
        for input in ["", "a0", "a0:b0", "f:a0:a0", "a0 a1:a0"] {
            assert!(input.parse::<FunctionRegisters>().is_err(), "{input}");
        }
        assert_eq!(
            "f:a0".parse::<FunctionDef>(),
            Err("function name not in format \"func_name:a0,a1:a0\"")
        );
    }
}
