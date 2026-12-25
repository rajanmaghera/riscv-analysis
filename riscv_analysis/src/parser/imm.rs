use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::str::FromStr;

use crate::parser::token::RVToken;

use super::TokenType;

/// Descriptor of immediate types
///
/// In some cases, the immediate is a reference
/// to a label. In that case, the immediate is
/// not known and is treated as an "any" value
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
enum ImmType {
    Unknown,
    Constant(i32),
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Imm(ImmType);

impl Imm {
    #[must_use]
    pub fn new(value: i32) -> Self {
        Imm(ImmType::Constant(value))
    }

    #[must_use]
    pub fn new_unknown() -> Self {
        Imm(ImmType::Unknown)
    }

    #[must_use]
    pub fn value(&self) -> Option<i32> {
        match self.0 {
            ImmType::Constant(c) => Some(c),
            ImmType::Unknown => None,
        }
    }
}

impl TryFrom<RVToken> for Imm {
    type Error = ();

    fn try_from(value: RVToken) -> Result<Self, Self::Error> {
        match value.token_type() {
            TokenType::PercentHigh | TokenType::PercentLow => Ok(Imm::new_unknown()),
            TokenType::Symbol(s) => Imm::from_str(s),
            TokenType::Char(c) => Ok(Imm(ImmType::Constant(*c as i32))),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Copy, PartialEq, Eq, Hash, Ord, PartialOrd, Clone, Deserialize, Serialize)]
pub struct CsrImm(u32);

impl CsrImm {
    #[must_use]
    pub fn new(value: u32) -> Self {
        CsrImm(value)
    }

    #[must_use]
    pub fn value(&self) -> u32 {
        self.0
    }
}

impl TryFrom<RVToken> for CsrImm {
    type Error = ();

    fn try_from(value: RVToken) -> Result<Self, Self::Error> {
        match value.token_type() {
            TokenType::Symbol(s) => CsrImm::from_str(s),
            _ => Err(()),
        }
    }
}

/// The CSRs that the RISC-V privileged and debug specs name, with their numbers.
const CSR_NUMBERS: &[(&str, u32)] = &[
    ("ustatus", 0x000),
    ("fflags", 0x001),
    ("frm", 0x002),
    ("fcsr", 0x003),
    ("uie", 0x004),
    ("utvec", 0x005),
    ("uscratch", 0x040),
    ("uepc", 0x041),
    ("ucause", 0x042),
    ("utval", 0x043),
    ("uip", 0x044),
    ("cycle", 0xC00),
    ("time", 0xC01),
    ("instret", 0xC02),
    ("cycleh", 0xC80),
    ("timeh", 0xC81),
    ("instreth", 0xC82),
    ("sstatus", 0x100),
    ("sedeleg", 0x102),
    ("sideleg", 0x103),
    ("sie", 0x104),
    ("stvec", 0x105),
    ("scounteren", 0x106),
    ("senvcfg", 0x10A),
    ("sscratch", 0x140),
    ("sepc", 0x141),
    ("scause", 0x142),
    ("stval", 0x143),
    ("sip", 0x144),
    ("stimecmp", 0x14D),
    ("stimecmph", 0x15D),
    ("satp", 0x180),
    ("scontext", 0x5A8),
    ("hstatus", 0x600),
    ("hedeleg", 0x602),
    ("hideleg", 0x603),
    ("hie", 0x604),
    ("htimedelta", 0x605),
    ("hcounteren", 0x606),
    ("hgeie", 0x607),
    ("henvcfg", 0x60A),
    ("hedelegh", 0x612),
    ("htimedeltah", 0x615),
    ("henvcfgh", 0x61A),
    ("htval", 0x643),
    ("hip", 0x644),
    ("hvip", 0x645),
    ("htinst", 0x64A),
    ("hgatp", 0x680),
    ("hcontext", 0x6A8),
    ("hgeip", 0xE12),
    ("vsstatus", 0x200),
    ("vsie", 0x204),
    ("vstvec", 0x205),
    ("vsscratch", 0x240),
    ("vsepc", 0x241),
    ("vscause", 0x242),
    ("vstval", 0x243),
    ("vsip", 0x244),
    ("vsatp", 0x280),
    ("mvendorid", 0xF11),
    ("marchid", 0xF12),
    ("mimpid", 0xF13),
    ("mhartid", 0xF14),
    ("mconfigptr", 0xF15),
    ("mstatus", 0x300),
    ("misa", 0x301),
    ("medeleg", 0x302),
    ("mideleg", 0x303),
    ("mie", 0x304),
    ("mtvec", 0x305),
    ("mcounteren", 0x306),
    ("menvcfg", 0x30A),
    ("mstatush", 0x310),
    ("medelegh", 0x312),
    ("menvcfgh", 0x31A),
    ("mcountinhibit", 0x320),
    ("mscratch", 0x340),
    ("mepc", 0x341),
    ("mcause", 0x342),
    ("mtval", 0x343),
    ("mip", 0x344),
    ("mtinst", 0x34A),
    ("mtval2", 0x34B),
    ("mseccfg", 0x747),
    ("mseccfgh", 0x757),
    ("mcycle", 0xB00),
    ("minstret", 0xB02),
    ("mcycleh", 0xB80),
    ("minstreth", 0xB82),
    ("tselect", 0x7A0),
    ("tdata1", 0x7A1),
    ("tdata2", 0x7A2),
    ("tdata3", 0x7A3),
    ("mcontext", 0x7A8),
    ("dcsr", 0x7B0),
    ("dpc", 0x7B1),
    ("dscratch0", 0x7B2),
    ("dscratch1", 0x7B3),
];

/// The numbered CSRs: the name before the index, the number at index 0, and the valid indices.
const INDEXED_CSRS: &[(&str, u32, RangeInclusive<u32>)] = &[
    ("pmpcfg", 0x3A0, 0..=15),
    ("pmpaddr", 0x3B0, 0..=63),
    ("mhpmevent", 0x320, 3..=31),
    ("mhpmcounter", 0xB00, 3..=31),
    ("hpmcounter", 0xC00, 3..=31),
];

/// Every `h` register holds the upper half of the counter this far below it.
const COUNTER_UPPER_HALF: u32 = 0x80;

/// The number of the CSR called `name`, in lowercase.
fn csr_number(name: &str) -> Option<u32> {
    CSR_NUMBERS
        .iter()
        .find_map(|(known, number)| (*known == name).then_some(*number))
        .or_else(|| {
            INDEXED_CSRS.iter().find_map(|(prefix, base, indices)| {
                let suffix = name.strip_prefix(prefix)?;
                let (index, offset) = match suffix.strip_suffix('h') {
                    Some(index) if prefix.ends_with("counter") => (index, COUNTER_UPPER_HALF),
                    _ => (suffix, 0),
                };
                let number: u32 = index.parse().ok()?;
                (indices.contains(&number) && number.to_string() == index)
                    .then_some(base + offset + number)
            })
        })
}

impl FromStr for CsrImm {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let string = s.to_lowercase();
        if let Some(number) = csr_number(&string) {
            return Ok(CsrImm(number));
        }
        #[allow(clippy::cast_sign_loss)]
        let number = Imm::from_str(s)?.value().ok_or(())? as u32;
        Ok(CsrImm(number))
    }
}

impl FromStr for Imm {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.starts_with('%') {
            return Ok(Imm::new_unknown());
        }
        let s = s.to_lowercase();
        let s = s.as_str();
        let s = s.trim();
        let (s, mul) = if let Some(stripped) = s.strip_prefix('-') {
            (stripped, -1)
        } else {
            (s, 1)
        };

        if s == "zero" {
            Ok(Imm::new(0))
        } else if let Some(stripped) = s.strip_prefix("0x") {
            if stripped.starts_with('-') {
                return Err(());
            }
            match u32::from_str_radix(stripped, 16) {
                #[allow(clippy::cast_possible_wrap)]
                Ok(i) => Ok(Imm::new(mul * i as i32)),
                Err(_) => Err(()),
            }
        } else if let Some(stripped) = s.strip_prefix("0b") {
            if stripped.starts_with('-') {
                return Err(());
            }
            match u32::from_str_radix(stripped, 2) {
                #[allow(clippy::cast_possible_wrap)]
                Ok(i) => Ok(Imm::new(mul * i as i32)),
                Err(_) => Err(()),
            }
        } else {
            if s.starts_with('-') {
                return Err(());
            }
            let mut st = String::new();
            if mul == -1 {
                st.push('-');
            }
            st.push_str(s);
            match st.parse::<i32>() {
                Ok(i) => Ok(Imm::new(i)),
                Err(_) => Err(()),
            }
        }
    }
}

impl From<Imm> for CsrImm {
    fn from(value: Imm) -> Self {
        match value.0 {
            ImmType::Unknown => panic!(),
            #[allow(clippy::cast_sign_loss)]
            ImmType::Constant(x) => CsrImm(x as u32),
        }
    }
}

impl From<CsrImm> for Imm {
    fn from(value: CsrImm) -> Self {
        #[allow(clippy::cast_possible_wrap)]
        Imm::new(value.0 as i32)
    }
}

impl std::fmt::Display for Imm {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.0 {
            ImmType::Constant(c) => write!(f, "{c}"),
            ImmType::Unknown => write!(f, "unknown"),
        }
    }
}

#[cfg(test)]
mod test {
    use crate::parser::imm::{CsrImm, Imm};
    use crate::parser::RVStringParser;
    use std::str::FromStr;

    #[test]
    fn csrs_by_name() {
        for (name, number) in [
            ("ustatus", 0x000),
            ("mstatus", 0x300),
            ("MTVEC", 0x305),
            ("satp", 0x180),
            ("pmpcfg0", 0x3A0),
            ("pmpaddr63", 0x3EF),
            ("mhpmevent3", 0x323),
            ("mhpmcounter31", 0xB1F),
            ("mhpmcounter3h", 0xB83),
            ("hpmcounter31h", 0xC9F),
            ("0x300", 0x300),
        ] {
            assert_eq!(CsrImm::from_str(name), Ok(CsrImm::new(number)), "{name}");
        }
    }

    #[test]
    fn unknown_csr_names_are_rejected() {
        for name in [
            "nope",
            "pmpcfg",
            "pmpcfg16",
            "pmpcfg0h",
            "pmpaddr01",
            "pmpaddr+1",
            "mhpmcounter2",
            "mhpmcounter32",
        ] {
            assert_eq!(CsrImm::from_str(name), Err(()), "{name}");
        }
    }

    #[test]
    fn csr_instructions_accept_names() {
        let output = RVStringParser::parse_from_text(
            "csrrw t0, mstatus, t1\ncsrr t0, mepc\ncsrw t0, mtvec\ncsrwi mie, 0\n",
        );
        assert!(output.errors.is_empty());
        assert_eq!(output.nodes.len(), 4);
    }

    #[test]
    fn zero() {
        assert_eq!(Imm::from_str("zero"), Ok(Imm::new(0)));
        assert_eq!(Imm::from_str("ZERO"), Ok(Imm::new(0)));
    }

    #[test]
    fn basic_imm() {
        assert_eq!(Imm::from_str("0"), Ok(Imm::new(0)));
        assert_eq!(Imm::from_str("1"), Ok(Imm::new(1)));
        assert_eq!(Imm::from_str("-1"), Ok(Imm::new(-1)));
        assert_eq!(Imm::from_str("-16"), Ok(Imm::new(-16)));
    }

    #[test]
    fn neg_hex() {
        assert_eq!(Imm::from_str("0xFFFFFFFF"), Ok(Imm::new(-1)));
    }

    #[test]
    fn almost_neg_hex() {
        assert_eq!(Imm::from_str("0xFFFFFFFE"), Ok(Imm::new(-2)));
    }

    #[test]
    fn safe_hex() {
        assert_eq!(Imm::from_str("0x7FFFFFFF"), Ok(Imm::new(0x7FFF_FFFF)));
        assert_eq!(Imm::from_str("0x80000000"), Ok(Imm::new(-0x8000_0000)));
    }

    #[test]
    fn trim_allowed() {
        assert_eq!(Imm::from_str(" 120"), Ok(Imm::new(120)));
        assert_eq!(Imm::from_str("203 "), Ok(Imm::new(203)));
        assert_eq!(Imm::from_str(" 140 "), Ok(Imm::new(140)));
    }

    #[test]
    fn no_spaces_between() {
        assert_eq!(Imm::from_str("1 2"), Err(()));
        assert_eq!(Imm::from_str("1 2 3"), Err(()));
        assert_eq!(Imm::from_str("1 2 3 4"), Err(()));
    }

    #[test]
    fn hex_imm() {
        assert_eq!(Imm::from_str("0x0"), Ok(Imm::new(0)));
        assert_eq!(Imm::from_str("0x1"), Ok(Imm::new(1)));
        assert_eq!(Imm::from_str("0x10"), Ok(Imm::new(16)));
        assert_eq!(Imm::from_str("0x00000100"), Ok(Imm::new(256)));
        assert_eq!(Imm::from_str("0x0000000A"), Ok(Imm::new(10)));
        assert_eq!(Imm::from_str("-0x0000000A"), Ok(Imm::new(-10)));
    }

    #[test]
    fn binary_imm() {
        assert_eq!(Imm::from_str("0b0"), Ok(Imm::new(0)));
        assert_eq!(Imm::from_str("0b1"), Ok(Imm::new(1)));
        assert_eq!(Imm::from_str("0b10"), Ok(Imm::new(2)));
        assert_eq!(Imm::from_str("0b00000010"), Ok(Imm::new(2)));
        assert_eq!(Imm::from_str("0b00000001"), Ok(Imm::new(1)));
        assert_eq!(Imm::from_str("0b00000000"), Ok(Imm::new(0)));
        assert_eq!(Imm::from_str("-0b00000000"), Ok(Imm::new(0)));
        assert_eq!(Imm::from_str("-0b00000001"), Ok(Imm::new(-1)));
        assert_eq!(Imm::from_str("-0b00000010"), Ok(Imm::new(-2)));
    }

    #[test]
    fn incorrect_pairings() {
        assert_eq!(Imm::from_str("0x"), Err(()));
        assert_eq!(Imm::from_str("0b"), Err(()));
        assert_eq!(Imm::from_str("0x-"), Err(()));
        assert_eq!(Imm::from_str("0b-"), Err(()));
        assert_eq!(Imm::from_str("0x-0"), Err(()));
        assert_eq!(Imm::from_str("0b-0"), Err(()));
        assert_eq!(Imm::from_str("0x-1"), Err(()));
        assert_eq!(Imm::from_str("0b-1"), Err(()));
        assert_eq!(Imm::from_str("0x-10"), Err(()));
        assert_eq!(Imm::from_str("0b-10"), Err(()));
        assert_eq!(Imm::from_str("0x-00000010"), Err(()));
        assert_eq!(Imm::from_str("0b-00000010"), Err(()));
        assert_eq!(Imm::from_str("0x-00000001"), Err(()));
        assert_eq!(Imm::from_str("0b-00000001"), Err(()));
        assert_eq!(Imm::from_str("0x-00000000"), Err(()));
        assert_eq!(Imm::from_str("0b-00000000"), Err(()));
    }

    #[test]
    fn i32_min() {
        assert_eq!(Imm::from_str("-2147483648"), Ok(Imm::new(i32::MIN)));
        assert_eq!(Imm::from_str("0x80000000"), Ok(Imm::new(i32::MIN)));
    }
}
