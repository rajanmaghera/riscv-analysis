use std::collections::HashSet;

use super::{FloatKind, RVInst, RVInstructionNode, RVStringParser, With};
use crate::passes::DiagnosticLocation;

const ARITH: [&str; 25] = [
    "add", "addw", "and", "or", "sll", "sllw", "slt", "sltu", "sra", "sraw", "srl", "srlw", "sub",
    "xor", "mul", "mulh", "mulhsu", "mulhu", "div", "divu", "divw", "rem", "remu", "remw", "remuw",
];
const IARITH: [&str; 13] = [
    "addi", "addiw", "andi", "ori", "slli", "slliw", "slti", "sltiu", "srai", "sraiw", "srli",
    "srliw", "xori",
];
const BRANCH: [&str; 6] = ["beq", "bge", "bgeu", "blt", "bltu", "bne"];
const LOAD: [&str; 6] = ["lb", "lbu", "lh", "lhu", "lw", "lwu"];
const STORE: [&str; 3] = ["sb", "sh", "sw"];
const CSR: [&str; 3] = ["csrrw", "csrrs", "csrrc"];
const CSRI: [&str; 3] = ["csrrwi", "csrrsi", "csrrci"];
const BASIC: [&str; 3] = ["ebreak", "ecall", "uret"];

const IMMEDIATES: [(&str, &str); 10] = [
    ("0", "0"),
    ("12", "12"),
    ("-12", "-12"),
    ("0x1F", "31"),
    ("-0x10", "-16"),
    ("0b101", "5"),
    ("0xFFFFFFFF", "-1"),
    ("'a'", "97"),
    ("%lo(sym)", "unknown"),
    ("%lo(sym+4)", "unknown"),
];

const FLOAT_LOAD: [(&str, i32); 2] = [("flw", 4), ("fld", 8)];
const FLOAT_STORE: [(&str, i32); 2] = [("fsw", 4), ("fsd", 8)];
const FLOAT_TO_INT: [&str; 8] = [
    "fcvt.w.s",
    "fcvt.w.d",
    "fcvt.wu.s",
    "fcvt.wu.d",
    "fmv.x.w",
    "fmv.x.s",
    "fclass.s",
    "fclass.d",
];
const FLOAT_COMPARE: [&str; 6] = ["feq.s", "feq.d", "flt.s", "flt.d", "fle.s", "fle.d"];
const FLOAT_FROM_INT: [&str; 6] = [
    "fcvt.s.w",
    "fcvt.s.wu",
    "fcvt.d.w",
    "fcvt.d.wu",
    "fmv.w.x",
    "fmv.s.x",
];
const FLOAT_ONE_SOURCE: [&str; 10] = [
    "fcvt.s.d", "fcvt.d.s", "fsqrt.s", "fsqrt.d", "fmv.s", "fmv.d", "fneg.s", "fneg.d", "fabs.s",
    "fabs.d",
];
const FLOAT_TWO_SOURCES: [&str; 18] = [
    "fadd.s", "fadd.d", "fsub.s", "fsub.d", "fmul.s", "fmul.d", "fdiv.s", "fdiv.d", "fmin.s",
    "fmin.d", "fmax.s", "fmax.d", "fsgnj.s", "fsgnj.d", "fsgnjn.s", "fsgnjn.d", "fsgnjx.s",
    "fsgnjx.d",
];
const FLOAT_THREE_SOURCES: [&str; 8] = [
    "fmadd.s", "fmadd.d", "fmsub.s", "fmsub.d", "fnmadd.s", "fnmadd.d", "fnmsub.s", "fnmsub.d",
];

const FIXED: [(&str, &[&str]); 46] = [
    ("nop", &["IArith addi rd=zero rs1=zero imm=0"]),
    ("ret", &["JumpLinkR jalr rd=zero rs1=ra imm=0"]),
    ("mv a0, a1", &["Arith add rd=a0 rs1=a1 rs2=zero"]),
    ("neg a0, a1", &["Arith sub rd=a0 rs1=zero rs2=a1"]),
    ("not a0, a1", &["IArith xori rd=a0 rs1=a1 imm=-1"]),
    ("seqz a0, a1", &["IArith sltiu rd=a0 rs1=a1 imm=1"]),
    ("snez a0, a1", &["Arith sltu rd=a0 rs1=zero rs2=a1"]),
    ("sltz a0, a1", &["Arith slt rd=a0 rs1=a1 rs2=zero"]),
    ("sgtz a0, a1", &["Arith slt rd=a0 rs1=zero rs2=a1"]),
    ("sgt a0, a1, a2", &["Arith slt rd=a0 rs1=a2 rs2=a1"]),
    ("sgtu a0, a1, a2", &["Arith sltu rd=a0 rs1=a2 rs2=a1"]),
    ("lui a0, 1", &["IArith lui rd=a0 rs1=zero imm=4096"]),
    (
        "lui a0, 0x12345",
        &["IArith lui rd=a0 rs1=zero imm=305418240"],
    ),
    ("lui a0, 0xFFFFF", &["IArith lui rd=a0 rs1=zero imm=-4096"]),
    (
        "lui a0, %hi(sym)",
        &["IArith lui rd=a0 rs1=zero imm=unknown"],
    ),
    ("la a0, sym", &["LoadAddr la rd=a0 name=sym"]),
    ("jal sym", &["JumpLink jal rd=ra name=sym"]),
    ("jal a0, sym", &["JumpLink jal rd=a0 name=sym"]),
    ("jal zero, sym", &["JumpLink jal rd=zero name=sym"]),
    ("tail sym", &["JumpLink tail rd=zero name=sym"]),
    ("call sym", &["JumpLink jal rd=ra name=sym"]),
    ("j sym", &["JumpLink jal rd=zero name=sym"]),
    ("b sym", &["JumpLink jal rd=zero name=sym"]),
    ("jr a0", &["JumpLinkR jalr rd=zero rs1=a0 imm=0"]),
    ("jalr a0, 4(a1)", &["JumpLinkR jalr rd=a0 rs1=a1 imm=4"]),
    ("jalr a0, (a1)", &["JumpLinkR jalr rd=a0 rs1=a1 imm=0"]),
    (
        "jalr a0, %lo(sym)(a1)",
        &["JumpLinkR jalr rd=a0 rs1=a1 imm=unknown"],
    ),
    ("beqz a0, sym", &["Branch beq rs1=a0 rs2=zero name=sym"]),
    ("bnez a0, sym", &["Branch bne rs1=a0 rs2=zero name=sym"]),
    ("bltz a0, sym", &["Branch blt rs1=a0 rs2=zero name=sym"]),
    ("bgez a0, sym", &["Branch bge rs1=a0 rs2=zero name=sym"]),
    ("bgtz a0, sym", &["Branch blt rs1=zero rs2=a0 name=sym"]),
    ("blez a0, sym", &["Branch bge rs1=zero rs2=a0 name=sym"]),
    ("bgt a0, a1, sym", &["Branch blt rs1=a1 rs2=a0 name=sym"]),
    ("ble a0, a1, sym", &["Branch bge rs1=a1 rs2=a0 name=sym"]),
    ("bgtu a0, a1, sym", &["Branch bltu rs1=a1 rs2=a0 name=sym"]),
    ("bleu a0, a1, sym", &["Branch bgeu rs1=a1 rs2=a0 name=sym"]),
    ("csrr a0, 0x003", &["Csr csrrs rd=a0 csr=3 rs1=zero"]),
    ("csrc a0, 0x003", &["Csr csrrc rd=zero csr=3 rs1=a0"]),
    ("csrs a0, 0x003", &["Csr csrrs rd=zero csr=3 rs1=a0"]),
    ("csrw a0, 0x003", &["Csr csrrw rd=zero csr=3 rs1=a0"]),
    ("csrci 0x003, 5", &["CsrI csrrci rd=zero csr=3 imm=5"]),
    ("csrsi 0x003, 5", &["CsrI csrrsi rd=zero csr=3 imm=5"]),
    ("csrwi 0x003, 5", &["CsrI csrrwi rd=zero csr=3 imm=5"]),
    ("fence", &["error: Unsupported operation"]),
    ("fencei", &["error: Unsupported operation"]),
];

const WRONG_NODE: [(&str, &[&str]); 2] = [
    (
        "csrw 0x003, a0",
        &["error: Expected REGISTER, found SYMBOL(0x003)"],
    ),
    (
        "fence.i",
        &["error: Expected INSTRUCTION or DIRECTIVE, found SYMBOL(fence.i)"],
    ),
];

struct Case {
    text: String,
    expected: Vec<String>,
}

impl Case {
    fn new(text: String, expected: &[String]) -> Self {
        Case {
            text,
            expected: expected.to_vec(),
        }
    }

    fn mnemonic(&self) -> &str {
        self.text.split(' ').next().expect("an instruction")
    }
}

fn describe(node: &RVInstructionNode) -> String {
    let inst = node.inst();
    match node {
        RVInstructionNode::Arith(x) => {
            format!("Arith {inst} rd={} rs1={} rs2={}", x.rd, x.rs1, x.rs2)
        }
        RVInstructionNode::IArith(x) => {
            format!("IArith {inst} rd={} rs1={} imm={}", x.rd, x.rs1, x.imm)
        }
        RVInstructionNode::JumpLink(x) => format!("JumpLink {inst} rd={} name={}", x.rd, x.name),
        RVInstructionNode::JumpLinkR(x) => {
            format!("JumpLinkR {inst} rd={} rs1={} imm={}", x.rd, x.rs1, x.imm)
        }
        RVInstructionNode::Basic(_) => format!("Basic {inst}"),
        RVInstructionNode::Branch(x) => {
            format!("Branch {inst} rs1={} rs2={} name={}", x.rs1, x.rs2, x.name)
        }
        RVInstructionNode::Store(x) => {
            format!("Store {inst} rs1={} rs2={} imm={}", x.rs1, x.rs2, x.imm)
        }
        RVInstructionNode::Load(x) => {
            format!("Load {inst} rd={} rs1={} imm={}", x.rd, x.rs1, x.imm)
        }
        RVInstructionNode::LoadAddr(x) => format!("LoadAddr {inst} rd={} name={}", x.rd, x.name),
        RVInstructionNode::Csr(x) => {
            let csr = x.csr.get().value();
            format!("Csr {inst} rd={} csr={csr} rs1={}", x.rd, x.rs1)
        }
        RVInstructionNode::CsrI(x) => {
            let csr = x.csr.get().value();
            format!("CsrI {inst} rd={} csr={csr} imm={}", x.rd, x.imm)
        }
        RVInstructionNode::Float(x) => {
            let kind = match x.kind {
                FloatKind::Load => "load",
                FloatKind::Store => "store",
                FloatKind::FromInt => "from-int",
                FloatKind::ToInt => "to-int",
                FloatKind::Compute => "compute",
            };
            format!(
                "Float {} {kind} rd={} rs1={} imm={} width={}",
                x.inst,
                or_none(x.rd.as_ref()),
                or_none(x.rs1.as_ref()),
                or_none(x.imm.as_ref()),
                x.width
            )
        }
    }
}

fn or_none<T: std::fmt::Display>(value: Option<&With<T>>) -> String {
    value.map_or_else(|| "none".to_string(), ToString::to_string)
}

fn parse(text: &str) -> Vec<String> {
    let output = RVStringParser::parse_from_text(text);
    let errors = output.errors.iter().map(|e| format!("error: {e}"));
    output.nodes.iter().map(describe).chain(errors).collect()
}

fn raw_texts(text: &str) -> Vec<String> {
    let output = RVStringParser::parse_from_text(text);
    output.nodes.iter().map(|n| n.token().raw_text()).collect()
}

fn labels(text: &str) -> Vec<Vec<String>> {
    let output = RVStringParser::parse_from_text(text);
    output
        .nodes
        .iter()
        .map(|n| n.label_names().map(ToString::to_string).collect())
        .collect()
}

fn plain_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for m in ARITH {
        cases.push(Case::new(
            format!("{m} a0, a1, a2"),
            &[format!("Arith {m} rd=a0 rs1=a1 rs2=a2")],
        ));
    }
    for m in IARITH {
        for (imm, value) in IMMEDIATES {
            cases.push(Case::new(
                format!("{m} a0, a1, {imm}"),
                &[format!("IArith {m} rd=a0 rs1=a1 imm={value}")],
            ));
        }
    }
    for (imm, value) in IMMEDIATES {
        cases.push(Case::new(
            format!("li a0, {imm}"),
            &[format!("IArith addi rd=a0 rs1=zero imm={value}")],
        ));
    }
    for m in BRANCH {
        cases.push(Case::new(
            format!("{m} a0, a1, sym"),
            &[format!("Branch {m} rs1=a0 rs2=a1 name=sym")],
        ));
    }
    for m in CSR {
        cases.push(Case::new(
            format!("{m} a0, 0x003, a1"),
            &[format!("Csr {m} rd=a0 csr=3 rs1=a1")],
        ));
    }
    for m in CSRI {
        cases.push(Case::new(
            format!("{m} a0, 0x003, 5"),
            &[format!("CsrI {m} rd=a0 csr=3 imm=5")],
        ));
    }
    for m in BASIC {
        cases.push(Case::new(m.to_string(), &[format!("Basic {m}")]));
    }
    cases
}

fn memory_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for m in LOAD {
        for (imm, value) in IMMEDIATES {
            cases.push(Case::new(
                format!("{m} a0, {imm}(a1)"),
                &[format!("Load {m} rd=a0 rs1=a1 imm={value}")],
            ));
        }
        cases.push(Case::new(
            format!("{m} a0, (a1)"),
            &[format!("Load {m} rd=a0 rs1=a1 imm=0")],
        ));
        cases.push(Case::new(
            format!("{m} a0, sym"),
            &[
                "LoadAddr la rd=a0 name=sym".to_string(),
                format!("Load {m} rd=a0 rs1=a0 imm=0"),
            ],
        ));
    }
    for m in STORE {
        for (imm, value) in IMMEDIATES {
            cases.push(Case::new(
                format!("{m} a0, {imm}(a1)"),
                &[format!("Store {m} rs1=a1 rs2=a0 imm={value}")],
            ));
        }
        cases.push(Case::new(
            format!("{m} a0, (a1)"),
            &[format!("Store {m} rs1=a1 rs2=a0 imm=0")],
        ));
        cases.push(Case::new(
            format!("{m} a0, sym, t0"),
            &[
                "LoadAddr la rd=t0 name=sym".to_string(),
                format!("Store {m} rs1=t0 rs2=a0 imm=0"),
            ],
        ));
        cases.push(Case::new(
            format!("{m} a0, 12, t0"),
            &[
                "IArith addi rd=t0 rs1=zero imm=12".to_string(),
                format!("Store {m} rs1=t0 rs2=a0 imm=0"),
            ],
        ));
    }
    cases
}

fn float_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut add = |text: String, effect: &str| {
        let mnemonic = text.split(' ').next().expect("an instruction");
        let expected = format!("Float {mnemonic} {effect}");
        cases.push(Case::new(text, &[expected]));
    };
    for (m, width) in FLOAT_LOAD {
        let effect = format!("load rd=none rs1=a1 imm=4 width={width}");
        add(format!("{m} fa0, 4(a1)"), &effect);
    }
    for (m, width) in FLOAT_STORE {
        let effect = format!("store rd=none rs1=a1 imm=4 width={width}");
        add(format!("{m} fa0, 4(a1)"), &effect);
    }
    let to_int = "to-int rd=a0 rs1=none imm=none width=0";
    for m in FLOAT_TO_INT {
        add(format!("{m} a0, fa0"), to_int);
        add(format!("{m} a0, fa0, rtz"), to_int);
    }
    for m in FLOAT_COMPARE {
        add(format!("{m} a0, fa0, fa1"), to_int);
    }
    let from_int = "from-int rd=none rs1=a0 imm=none width=0";
    for m in FLOAT_FROM_INT {
        add(format!("{m} fa0, a0"), from_int);
        add(format!("{m} fa0, a0, rtz"), from_int);
    }
    let compute = "compute rd=none rs1=none imm=none width=0";
    for m in FLOAT_ONE_SOURCE {
        add(format!("{m} fa0, fa1"), compute);
        add(format!("{m} fa0, fa1, rtz"), compute);
    }
    for m in FLOAT_TWO_SOURCES {
        add(format!("{m} fa0, fa1, fa2"), compute);
        add(format!("{m} fa0, fa1, fa2, rtz"), compute);
    }
    for m in FLOAT_THREE_SOURCES {
        add(format!("{m} fa0, fa1, fa2, fa3"), compute);
        add(format!("{m} fa0, fa1, fa2, fa3, rtz"), compute);
    }
    cases
}

fn fixed_cases(table: &[(&str, &[&str])]) -> Vec<Case> {
    table
        .iter()
        .map(|(text, expected)| {
            let expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
            Case::new((*text).to_string(), &expected)
        })
        .collect()
}

fn cases() -> Vec<Case> {
    let mut cases = plain_cases();
    cases.extend(memory_cases());
    cases.extend(float_cases());
    cases.extend(fixed_cases(&FIXED));
    cases
}

#[test]
fn every_form_parses_to_its_nodes() {
    for case in cases() {
        let text = &case.text;
        assert_eq!(parse(&format!("{text}\n")), case.expected, "{text}");
        assert_eq!(parse(text), case.expected, "{text} at the end of the file");
    }
}

#[test]
fn every_mnemonic_is_covered() {
    let covered: HashSet<String> = cases()
        .iter()
        .chain(&fixed_cases(&WRONG_NODE))
        .map(|case| case.mnemonic().to_string())
        .collect();
    for inst in RVInst::all().into_iter().chain([RVInst::Sgt, RVInst::Tail]) {
        if inst != RVInst::Auipc {
            assert!(covered.contains(&inst.to_string()), "{inst}");
        }
    }
}

#[test]
fn mnemonics_ignore_case() {
    for case in cases() {
        let mnemonic = case.mnemonic();
        let text = case.text.replacen(mnemonic, &mnemonic.to_uppercase(), 1);
        assert_eq!(parse(&format!("{text}\n")), case.expected, "{text}");
    }
}

#[test]
fn commas_are_optional() {
    for case in cases() {
        let text = case.text.replace(',', "");
        assert_eq!(parse(&format!("{text}\n")), case.expected, "{text}");
    }
}

#[test]
fn nodes_keep_the_text_of_the_whole_instruction() {
    for case in cases() {
        let text = &case.text;
        for raw_text in raw_texts(&format!("  {text} # comment\n")) {
            assert_eq!(&raw_text, text);
        }
    }
}

#[test]
fn next_line_is_parsed_after_every_form() {
    let next = "Arith add rd=t0 rs1=t1 rs2=t2".to_string();
    for case in cases() {
        let text = &case.text;
        let nodes = parse(&format!("{text}\nadd t0, t1, t2\n"));
        assert!(nodes.contains(&next), "{text}");
        assert_eq!(nodes.len(), case.expected.len() + 1, "{text}");
    }
}

#[test]
fn jalr_with_separate_operands() {
    for (text, expected) in [
        ("jalr a0\n", "JumpLinkR jalr rd=ra rs1=a0 imm=0"),
        ("jalr a0, 4\n", "JumpLinkR jalr rd=ra rs1=a0 imm=4"),
        ("jalr a0, a1, 4\n", "JumpLinkR jalr rd=a0 rs1=a1 imm=4"),
    ] {
        assert_eq!(parse(text), [expected], "{text}");
    }
}

#[test]
fn memory_access_at_an_absolute_address() {
    for m in LOAD {
        let expected = format!("Load {m} rd=a0 rs1=zero imm=12");
        assert_eq!(parse(&format!("{m} a0, 12\n")), [expected]);
    }
    for m in STORE {
        let expected = format!("Store {m} rs1=zero rs2=a0 imm=12");
        assert_eq!(parse(&format!("{m} a0, 12\n")), [expected]);
    }
}

#[test]
fn wrong_today_nodes() {
    for case in fixed_cases(&WRONG_NODE) {
        let text = &case.text;
        assert_eq!(parse(&format!("{text}\n")), case.expected, "{text}");
    }
}

#[test]
fn wrong_today_last_line_without_a_newline_is_dropped() {
    for text in ["jalr a0", "jalr a0, 4", "lw a0, 12", "sw a0, 12"] {
        assert_eq!(parse(text), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn wrong_today_jalr_text() {
    assert_eq!(raw_texts("jalr a0, a1, 4\n"), ["jalr a0, a1"]);
    assert_eq!(raw_texts("jalr a0\n"), ["jalr a0\n"]);
    assert_eq!(raw_texts("jalr a0 # comment\n"), ["jalr a0 # comment"]);
}

#[test]
fn wrong_today_jalr_ignores_an_invalid_operand() {
    let expected = ["JumpLinkR jalr rd=ra rs1=a0 imm=0"];
    assert_eq!(parse("jalr a0, sym\n"), expected);
}

#[test]
fn wrong_today_labels_go_to_the_last_node_of_an_expansion() {
    for text in ["lw a0, sym", "sw a0, sym, t0", "sw a0, 12, t0"] {
        let text = format!("start: {text}\n");
        assert_eq!(labels(&text), [vec![], vec!["start".to_string()]], "{text}");
    }
}

#[test]
fn wrong_today_missing_operand_skips_the_next_line() {
    let nodes = parse("add a0, a1\nadd t0, t1, t2\nnop\n");
    let expected = [
        "IArith addi rd=zero rs1=zero imm=0",
        "error: Expected REGISTER, found NEWLINE",
    ];
    assert_eq!(nodes, expected);
}
