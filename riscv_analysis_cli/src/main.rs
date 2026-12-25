mod printer;
use pretty_print_options::PrettyPrintOptions;
use printer::{ErrorDisplay, JSONPrint, PrettyPrint};
mod pretty_print_options;

use riscv_analysis::fix::{apply_manipulations, fix_stack};
use riscv_analysis::passes::{DiagnosticCertainty, DiagnosticItem};
use riscv_analysis::{parser::RVFileParser, passes::DiagnosticManager};
use std::collections::HashSet;
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;
use std::{collections::HashMap, str::FromStr};
use uuid::Uuid;

use riscv_analysis::analysis::assumptions::{Assumption, Assumptions};
use riscv_analysis::lints::StackPass;
use riscv_analysis::passes::DiagnosticLocation;
use riscv_analysis::passes::LintPass;
use riscv_analysis::passes::{Manager, PhaseTimings};

use clap::{Args, Parser, Subcommand};
use riscv_analysis::cfg::RegisterSet;
use riscv_analysis::parser::{
    HasRegisterSets, InstructionProperties, LabelString, Position, ProgramEntryType,
    RVParserOutput, RVRegister, RVToken, Range, TokenType, With,
};
use riscv_analysis::reader::{FileReader, FileReaderError};

#[derive(Parser)]
#[command(author, version, about)]
struct Cli {
    #[clap(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Lint a file
    #[clap(name = "lint")]
    Lint(Lint),
    /// Save and restore the callee-saved registers each function writes
    ///
    /// Inserts a prologue that saves the registers at the function entry and
    /// an epilogue that restores them before each return. Existing code is
    /// not removed.
    #[clap(name = "fix")]
    Fix(Fix),
    /// Print only the parse errors of a file
    #[cfg(feature = "analysis_debugger")]
    #[clap(name = "debug_parse")]
    DebugParse(DebugParse),
}

#[derive(Clone, Debug, PartialEq)]
struct FunctionDef {
    name: String,
    arg_registers: HashSet<RVRegister>,
    ret_registers: HashSet<RVRegister>,
}

impl FromStr for FunctionDef {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error_msg = "function name not in format \"func_name:a0,a1:a0\"";
        let (name, args_rets) = s.split_once(':').ok_or(error_msg)?;
        let (args, rets) = args_rets.split_once(':').ok_or(error_msg)?;

        Ok(Self {
            name: name.to_string(),
            arg_registers: args
                .split(',')
                .filter_map(|x| {
                    if x.is_empty() {
                        None
                    } else {
                        Some(RVRegister::from_str(x).map_err(|()| error_msg))
                    }
                })
                .collect::<Result<HashSet<_>, _>>()?,
            ret_registers: rets
                .split(',')
                .filter_map(|x| {
                    if x.is_empty() {
                        None
                    } else {
                        Some(RVRegister::from_str(x).map_err(|()| error_msg))
                    }
                })
                .collect::<Result<HashSet<_>, _>>()?,
        })
    }
}

#[derive(Args)]
#[expect(clippy::struct_excessive_bools)]
struct Lint {
    /// Input file
    path: PathBuf,
    /// Debug mode
    #[clap(short, long)]
    debug: bool,
    /// Output debug as yaml
    #[clap(long)]
    yaml: bool,
    /// Output lints as JSON
    #[clap(long)]
    json: bool,
    /// Remove output
    #[clap(long)]
    no_output: bool,
    /// No color output
    #[clap(long)]
    no_color: bool,
    /// Compact output
    #[clap(long)]
    compact: bool,
    /// Display errors from all files
    #[clap(long)]
    all_files: bool,
    #[command(flatten)]
    analysis: AnalysisArgs,
    /// Print the wall time of each phase (parse, cfg, functions, values, liveness, lints,
    /// total) in microseconds, as one JSON object on standard error.
    #[clap(long)]
    timings: bool,
    /// Write the function(s) each instruction belongs to, as JSON lines
    /// ({"file", "line", "functions"}, 1-based lines), to this file.
    #[clap(long, value_name = "PATH")]
    functions_out: Option<PathBuf>,
}

/// Options that change what the analysis reports, shared by `lint` and `fix`.
#[derive(Args, Clone)]
struct AnalysisArgs {
    /// Inject functions and their argument and return registers
    #[clap(long, value_delimiter = ';', num_args = 1.., value_name = "FUNCTION_DEF")]
    function_names: Option<Vec<FunctionDef>>,
    /// Do not use the first instruction as the program entry
    #[clap(long)]
    no_program_entry_at_start: bool,
    /// Use a specific label as the program entry
    #[clap(long)]
    program_entry_label: Option<String>,
    /// Treat calls to labels that are not defined as calls to external
    /// functions that follow the standard calling convention (arguments in
    /// a0-a7, return values in a0-a1). Use --function-names to give an
    /// external function a more precise signature.
    #[clap(long)]
    undefined_calls_are_external: bool,
    /// The alignment, in bytes, that sp must have at every call. The
    /// RISC-V psABI requires 16.
    #[clap(long, default_value_t = StackPass::DEFAULT_ALIGNMENT, value_parser = clap::value_parser!(i32).range(1..))]
    stack_alignment: i32,
    /// Turn off an assumption the analysis makes about code it cannot see, to measure
    /// what it contributes. Repeat it, or separate names with commas. One of:
    /// call-clobbers-below-sp, unknown-store-clobbers-stack, indirect-call-is-call,
    /// indirect-jump-reads-arguments.
    #[clap(long, value_delimiter = ',', value_name = "ASSUMPTION", value_parser = parse_assumption)]
    ablate: Vec<Assumption>,
    /// Which registers hold function results: a0-a7 (the default)
    /// or a0-a1 (the RISC-V psABI).
    #[clap(long, value_name = "SET", default_value = "a0-a7", value_parser = ["a0-a7", "a0-a1"])]
    result_registers: String,
}

fn parse_assumption(name: &str) -> Result<Assumption, String> {
    Assumption::from_name(name).ok_or_else(|| {
        let names: Vec<_> = Assumption::ALL.iter().map(|a| a.name()).collect();
        format!(
            "unknown assumption {name:?}; expected one of: {}",
            names.join(", ")
        )
    })
}

#[derive(Args)]
struct Fix {
    /// Input file
    path: PathBuf,
    /// Only fix these functions (by label). Repeat to fix several. By
    /// default every function is fixed.
    #[clap(long = "function", value_name = "NAME")]
    functions: Vec<String>,
    /// Write the fixed file here instead of to standard output
    #[clap(short, long, conflicts_with = "in_place")]
    output: Option<PathBuf>,
    /// Overwrite the input file with the fixed version
    #[clap(long)]
    in_place: bool,
    /// Lint the fixed file too, and print how each diagnostic changed, as JSON: one entry per
    /// (check, function, register), with its certainty before and after (definite, maybe or
    /// none). The fixed file is then written only with -o or --in-place.
    #[clap(long)]
    verify: bool,
    /// Only fix functions with a "callee saved register is not restored" diagnostic (any
    /// certainty). Without it, every function that writes a callee-saved register is fixed,
    /// even one that already saves and restores it.
    #[clap(long)]
    only_flagged: bool,
    #[command(flatten)]
    analysis: AnalysisArgs,
}

#[cfg(feature = "analysis_debugger")]
#[derive(Args)]
struct DebugParse {
    /// Input file
    input: PathBuf,
}

#[derive(Clone)]
struct LoadedFile {
    path: String,
    text: String,
}

#[derive(Clone)]
struct IOFileReader {
    files: HashMap<uuid::Uuid, LoadedFile>,
    base_file: Option<uuid::Uuid>,
}

impl IOFileReader {
    fn new() -> Self {
        IOFileReader {
            files: HashMap::new(),
            base_file: None,
        }
    }

    /// The full path of `path`: relative to the file that imports it, or to
    /// the working directory for the base file.
    fn resolve_import_path(
        &self,
        path: &str,
        parent_file: Option<uuid::Uuid>,
    ) -> Result<String, FileReaderError> {
        if let Some(id) = parent_file {
            let parent = &self
                .files
                .get(&id)
                .ok_or(FileReaderError::InternalFileNotFound)?
                .path;
            let parent = PathBuf::from_str(parent)
                .ok()
                .ok_or(FileReaderError::InvalidPath)?;
            let parent = parent.parent().ok_or(FileReaderError::InvalidPath)?;
            Ok(parent
                .join(path)
                .to_str()
                .ok_or(FileReaderError::InvalidPath)?
                .to_owned())
        } else {
            let full_path = PathBuf::from_str(path).map_err(|_| FileReaderError::InvalidPath)?;
            Ok(full_path
                .canonicalize()
                .map_err(|err| FileReaderError::IOErr(err.to_string()))?
                .to_str()
                .ok_or(FileReaderError::InvalidPath)?
                .to_owned())
        }
    }
}

impl FileReader for IOFileReader {
    fn get_text(&self, uuid: uuid::Uuid) -> Option<String> {
        self.files.get(&uuid).map(|file| file.text.clone())
    }
    fn get_filename(&self, uuid: uuid::Uuid) -> Option<String> {
        self.files.get(&uuid).map(|file| file.path.clone())
    }

    fn import_file(
        &mut self,
        path: &str,
        parent_file: Option<uuid::Uuid>,
    ) -> Result<(Uuid, String), FileReaderError> {
        let path = self.resolve_import_path(path, parent_file)?;
        let text = std::fs::read_to_string(&path)
            .map_err(|err| FileReaderError::IOErr(err.to_string()))?;

        let uuid = uuid::Uuid::new_v4();
        self.base_file.get_or_insert(uuid);
        if self
            .files
            .insert(
                uuid,
                LoadedFile {
                    path: path.clone(),
                    text: text.clone(),
                },
            )
            .is_some()
        {
            return Err(FileReaderError::FileAlreadyRead(path));
        }

        Ok((uuid, text))
    }

    fn get_base_file(&self) -> Option<uuid::Uuid> {
        self.base_file
    }
}

/// A lint diagnostic, with what `fix --verify` needs to match it across versions.
struct Finding {
    code: &'static str,
    definite: bool,
    file: Uuid,
    line: usize,
    /// The diagnostic's text, e.g. the register it is about.
    text: String,
    description: String,
}

/// The result of analysing one file.
struct Analysis {
    parser: RVFileParser<IOFileReader>,
    /// Every diagnostic: parse errors, a CFG error, or the lint diagnostics.
    diags: Vec<DiagnosticItem>,
    /// The lint diagnostics alone.
    findings: Vec<Finding>,
    /// Whether the file parsed without errors.
    parsed_cleanly: bool,
    cfg: Option<riscv_analysis::cfg::Cfg>,
}

/// Parse, analyse and lint `path` with `args`.
fn analyze(
    path: &std::path::Path,
    args: &AnalysisArgs,
    timings: &mut PhaseTimings,
) -> Result<Analysis, String> {
    Assumptions::without(args.ablate.iter().copied()).set_current();
    riscv_analysis::parser::set_psabi_results(args.result_registers == "a0-a1");
    let cli_args_filename = Uuid::new_v4();
    let program_entry_type = program_entry(args, cli_args_filename);
    let mut parser = RVFileParser::new(IOFileReader::new());

    let path_text = path
        .to_str()
        .ok_or_else(|| format!("{} is not a UTF-8 path", path.display()))?;
    let parsed = timings
        .time("parse", || parser.parse_from_file(path_text, false))
        .map_err(|err| format!("unable to read {}: {err}", path.display()))?;
    let mut diags: Vec<DiagnosticItem> = parsed
        .errors
        .iter()
        .cloned()
        .map(DiagnosticItem::from)
        .collect();

    let mut findings = Vec::new();
    let cfg = match Manager::gen_full_cfg_timed(
        &parsed,
        function_signatures(args, &parsed, cli_args_filename),
        &program_entry_type,
        timings,
    ) {
        Ok(full_cfg) => {
            let (lint_diags, lint_findings) = lint(&full_cfg, args, timings);
            diags.extend(lint_diags);
            findings = lint_findings;
            Some(full_cfg)
        }
        Err(err) => {
            diags.push(DiagnosticItem::from(*err));
            None
        }
    };
    Ok(Analysis {
        parser,
        diags,
        findings,
        parsed_cleanly: parsed.errors.is_empty(),
        cfg,
    })
}

fn program_entry(args: &AnalysisArgs, file: Uuid) -> ProgramEntryType {
    match (args.no_program_entry_at_start, &args.program_entry_label) {
        (_, Some(label)) => ProgramEntryType::LookForLabel(cli_label(label, file)),
        (false, None) => ProgramEntryType::FirstInstruction,
        (true, None) => ProgramEntryType::None,
    }
}

/// A label named on the command line, with a token that points at no real source.
fn cli_label(name: &str, file: Uuid) -> With<LabelString> {
    With::new(
        LabelString::new(name.to_string()),
        RVToken::new(
            TokenType::Label(name.to_string()),
            name,
            Range::new(
                Position::new(0, 0, 0),
                Position::new(0, name.len(), name.len()),
            ),
            file,
        ),
    )
}

type FunctionSignature = (With<LabelString>, RegisterSet, RegisterSet);

/// The functions given with `--function`, and, with `--undefined-calls-are-external`, the
/// targets of calls to labels the program doesn't define.
fn function_signatures(
    args: &AnalysisArgs,
    parsed: &RVParserOutput,
    file: Uuid,
) -> Option<HashSet<FunctionSignature>> {
    let undefined = undefined_call_targets(args, parsed);
    if args.function_names.is_none() && undefined.is_empty() {
        return None;
    }
    Some(
        args.function_names
            .iter()
            .flatten()
            .map(|item| {
                (
                    cli_label(&item.name, file),
                    item.arg_registers.iter().copied().collect(),
                    item.ret_registers.iter().copied().collect(),
                )
            })
            .chain(undefined)
            .collect(),
    )
}

fn undefined_call_targets(args: &AnalysisArgs, parsed: &RVParserOutput) -> Vec<FunctionSignature> {
    if !args.undefined_calls_are_external {
        return Vec::new();
    }
    let named_functions: HashSet<&str> = args
        .function_names
        .iter()
        .flatten()
        .map(|item| item.name.as_str())
        .collect();
    let mut seen_call_targets = HashSet::new();
    parsed
        .nodes
        .iter()
        .filter_map(InstructionProperties::calls_to)
        .filter(|label| {
            !parsed.all_defined_labels.contains(label)
                && !named_functions.contains(label.get().as_str())
        })
        .filter(|label| seen_call_targets.insert(label.get().as_str().to_string()))
        .map(|label| {
            (
                label,
                RVRegister::argument_set(),
                [RVRegister::X10, RVRegister::X11].into_iter().collect(),
            )
        })
        .collect()
}

fn lint(
    cfg: &riscv_analysis::cfg::Cfg,
    args: &AnalysisArgs,
    timings: &mut PhaseTimings,
) -> (Vec<DiagnosticItem>, Vec<Finding>) {
    let mut errs = DiagnosticManager::new();
    let mut manager = Manager::new();
    manager.register_and_enable_built_in_passes();
    manager.register_pass(Box::new(StackPass::with_alignment(args.stack_alignment)));
    manager.enable_pass(StackPass::new().get_pass_name());
    timings.time("lints", || manager.run_diagnostics(cfg, &mut errs));
    let diags = errs.iter().map(DiagnosticItem::from_displayable).collect();
    let findings = errs
        .iter()
        .map(|d| Finding {
            code: d.get_error_code(),
            definite: d.get_certainty() != DiagnosticCertainty::MightBeTrue,
            file: d.file(),
            line: d.range().start().zero_idx_line(),
            text: d.raw_text(),
            description: d.get_long_description(),
        })
        .collect();
    (diags, findings)
}

struct FixPlan {
    manipulations: Vec<riscv_analysis::fix::Manipulation>,
    fixed_functions: Vec<String>,
    refused: Vec<(String, String)>,
    status: i32,
}

/// The edits that fix each function `fix` selects, and the functions it can't fix.
fn plan_fixes(fix: &Fix, before: &Analysis, cfg: &riscv_analysis::cfg::Cfg, base: Uuid) -> FixPlan {
    let flagged: HashSet<String> = keyed_findings(before)
        .into_iter()
        .filter(|(key, _)| key.family == "callee-saved-register-not-restored")
        .flat_map(|(key, _)| {
            key.function
                .split(',')
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut functions: Vec<_> = cfg.get_all_functions().collect();
    functions.sort_by_key(|func| func.entry().node().range().start().raw_index());
    let mut found = HashSet::new();
    let mut plan = FixPlan {
        manipulations: Vec::new(),
        fixed_functions: Vec::new(),
        refused: Vec::new(),
        status: 0,
    };
    for func in functions {
        let names: Vec<String> = func.labels().iter().map(|l| l.get().to_string()).collect();
        if !fix.functions.is_empty() && !names.iter().any(|n| fix.functions.contains(n)) {
            continue;
        }
        found.extend(names);
        if fix.only_flagged && !flagged.contains(&function_name(func)) {
            continue;
        }
        let edits = match fix_stack(cfg, func) {
            Ok(edits) => edits,
            Err(reason) => {
                eprintln!("rva fix: not fixing {}: {reason}", func.name());
                plan.refused.push((function_name(func), reason.to_string()));
                plan.status = 1;
                continue;
            }
        };
        if edits.iter().any(|edit| edit.file() != base) {
            eprintln!(
                "rva fix: not fixing {}: it is not in {}",
                func.name(),
                fix.path.display()
            );
            plan.refused
                .push((function_name(func), "it is in an included file".to_string()));
            continue;
        }
        if !edits.is_empty() {
            plan.fixed_functions.push(function_name(func));
        }
        plan.manipulations.extend(edits);
    }
    for name in &fix.functions {
        if !found.contains(name) {
            eprintln!("rva fix: no function named {name}");
            plan.status = 1;
        }
    }
    plan
}

fn run_fix(fix: &Fix) -> i32 {
    let before = match analyze(&fix.path, &fix.analysis, &mut PhaseTimings::default()) {
        Ok(before) => before,
        Err(err) => {
            eprintln!("rva fix: {err}");
            return 2;
        }
    };
    if !before.parsed_cleanly {
        eprintln!(
            "rva fix: {} has parse errors; run `rva lint` first",
            fix.path.display()
        );
        return 2;
    }
    let Some(cfg) = &before.cfg else {
        eprintln!(
            "rva fix: {} could not be analysed; run `rva lint` first",
            fix.path.display()
        );
        return 2;
    };
    let reader = &before.parser.reader;
    let Some((base, source)) = reader
        .get_base_file()
        .and_then(|base| Some((base, reader.get_text(base)?)))
    else {
        eprintln!("rva fix: {} was not read", fix.path.display());
        return 2;
    };

    let FixPlan {
        manipulations,
        fixed_functions,
        refused,
        status,
    } = plan_fixes(fix, &before, cfg, base);

    let fixed = apply_manipulations(&source, &manipulations);
    let written = match (fix.in_place, &fix.output, fix.verify) {
        (true, _, _) => std::fs::write(&fix.path, &fixed),
        (false, Some(output), _) => std::fs::write(output, &fixed),
        (false, None, false) => std::io::stdout().write_all(fixed.as_bytes()),
        (false, None, true) => Ok(()),
    };
    if let Err(err) = written {
        eprintln!("rva fix: unable to write output: {err}");
        return 2;
    }

    if fix.verify {
        match verify(fix, &before, &fixed, &fixed_functions, &refused) {
            Ok(report) => println!("{}", serde_json::to_string_pretty(&report).unwrap()),
            Err(err) => {
                eprintln!("rva fix --verify: {err}");
                return 2;
            }
        }
    }
    status
}

/// What `fix --verify` compares: one register (or other subject) of one kind of diagnostic in
/// one function. Lines are left out, since the fix moves them.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct FindingKey {
    family: String,
    function: String,
    subject: String,
}

/// A function's labels, sorted, so the name is the same in every run.
fn function_name(func: &riscv_analysis::cfg::Function) -> String {
    let mut labels: Vec<String> = func.labels().iter().map(|l| l.get().to_string()).collect();
    labels.sort();
    labels.join("+")
}

/// The diagnostic code, with the certainty variants of one check folded together.
fn family(code: &str) -> String {
    if code.starts_with("callee-saved-register-") && code.contains("not-restored") {
        "callee-saved-register-not-restored".to_string()
    } else if code == "stack-pointer-maybe-invalid" {
        "stack-pointer-invalid".to_string()
    } else {
        code.to_string()
    }
}

/// Each finding of an analysis as (key, definite). A "not restored" diagnostic names several
/// registers in its description; it becomes one key per register.
fn keyed_findings(analysis: &Analysis) -> Vec<(FindingKey, bool)> {
    let mut functions_at: HashMap<(Uuid, usize), String> = HashMap::new();
    if let Some(cfg) = &analysis.cfg {
        for node in cfg.iter_source() {
            let mut names: Vec<String> =
                node.functions().iter().map(|f| function_name(f)).collect();
            names.sort();
            let rv = node.node();
            functions_at.insert(
                (rv.file(), rv.range().start().zero_idx_line()),
                names.join(","),
            );
        }
    }
    let mut out = Vec::new();
    for finding in &analysis.findings {
        let function = functions_at
            .get(&(finding.file, finding.line))
            .cloned()
            .unwrap_or_default();
        let family = family(finding.code);
        let subjects: Vec<String> = match finding
            .description
            .strip_prefix("Registers ")
            .and_then(|rest| rest.split_once(" is/are"))
        {
            Some((list, _)) if family == "callee-saved-register-not-restored" => {
                list.split(", ").map(str::to_string).collect()
            }
            _ => vec![finding.text.clone()],
        };
        for subject in subjects {
            out.push((
                FindingKey {
                    family: family.clone(),
                    function: function.clone(),
                    subject,
                },
                finding.definite,
            ));
        }
    }
    out
}

fn certainty_name(definite: Option<bool>) -> &'static str {
    match definite {
        Some(true) => "definite",
        Some(false) => "maybe",
        None => "none",
    }
}

/// Lint the fixed text, and compare its diagnostics with the original's.
fn verify(
    fix: &Fix,
    before: &Analysis,
    fixed: &str,
    fixed_functions: &[String],
    refused: &[(String, String)],
) -> Result<serde_json::Value, String> {
    // Write the fixed copy next to the original, so the files it includes are found.
    let name = fix
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("fix.s");
    let copy = fix
        .path
        .with_file_name(format!(".{name}.rva-fix-{}.s", std::process::id()));
    std::fs::write(&copy, fixed).map_err(|e| format!("unable to write {}: {e}", copy.display()))?;
    let after = analyze(&copy, &fix.analysis, &mut PhaseTimings::default());
    if let Err(err) = std::fs::remove_file(&copy) {
        eprintln!(
            "rva fix --verify: unable to remove {}: {err}",
            copy.display()
        );
    }
    let after = after?;

    let strongest_certainty_by_key = |items: Vec<(FindingKey, bool)>| {
        let mut map: HashMap<FindingKey, bool> = HashMap::new();
        for (key, definite) in items {
            let entry = map.entry(key).or_insert(definite);
            *entry |= definite;
        }
        map
    };
    let old = strongest_certainty_by_key(keyed_findings(before));
    let new = strongest_certainty_by_key(keyed_findings(&after));
    let mut keys: Vec<&FindingKey> = old.keys().chain(new.keys()).collect();
    keys.sort();
    keys.dedup();

    let mut totals: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut transitions = Vec::new();
    for key in keys {
        let (b, a) = (old.get(key).copied(), new.get(key).copied());
        let kind = match (b, a) {
            (None, Some(_)) => "new".to_string(),
            (b, a) if b == a => "unchanged".to_string(),
            (b, a) => format!("{}->{}", certainty_name(b), certainty_name(a)),
        };
        *totals.entry(kind.clone()).or_default() += 1;
        transitions.push(serde_json::json!({
            "family": key.family,
            "function": key.function,
            "subject": key.subject,
            "before": certainty_name(b),
            "after": certainty_name(a),
            "kind": kind,
        }));
    }
    Ok(serde_json::json!({
        "file": fix.path.display().to_string(),
        "fixed_functions": fixed_functions,
        "refused": refused
            .iter()
            .map(|(f, r)| serde_json::json!({"function": f, "reason": r}))
            .collect::<Vec<_>>(),
        "after_parsed_cleanly": after.parsed_cleanly,
        "totals": totals,
        "transitions": transitions,
    }))
}

fn run_lint(lint: &Lint) -> io::Result<i32> {
    let start = std::time::Instant::now();
    let mut timings = if lint.timings {
        PhaseTimings::enabled()
    } else {
        PhaseTimings::default()
    };
    let Analysis {
        parser,
        mut diags,
        cfg,
        ..
    } = match analyze(&lint.path, &lint.analysis, &mut timings) {
        Ok(analysis) => analysis,
        Err(err) => {
            eprintln!("rva lint: {err}");
            return Ok(2);
        }
    };
    if let (Some(full_cfg), Some(out)) = (&cfg, &lint.functions_out) {
        write_functions(full_cfg, &parser, out);
    }
    if let Some(full_cfg) = &cfg {
        if lint.yaml {
            let wrapped = riscv_analysis::cfg::CfgWrapper::from(full_cfg);
            writeln!(io::stdout(), "{}", serde_yaml::to_string(&wrapped).unwrap())?;
        } else if lint.debug {
            writeln!(io::stdout(), "{full_cfg}")?;
        }
    }

    if lint.timings {
        let mut fields: Vec<String> = timings
            .phases
            .iter()
            .map(|(name, d)| format!("\"{name}\": {}", d.as_micros()))
            .collect();
        fields.push(format!("\"total\": {}", start.elapsed().as_micros()));
        eprintln!("{{\"timings_us\": {{{}}}}}", fields.join(", "));
    }

    if !lint.no_output {
        diags.sort();

        if lint.json {
            let mut printer = JSONPrint::new(diags);
            printer.display_errors(&parser)?;
        } else {
            let mut printer = PrettyPrint::new(
                diags,
                PrettyPrintOptions::new()
                    .color(!lint.no_color)
                    .compact(lint.compact)
                    .all_files(lint.all_files),
            );
            printer.display_errors(&parser)?;
            #[cfg(feature = "c229")]
            writeln!(io::stdout(), "You are using an alpha version of this software. Please report any bugs to the developers.")?;
        }
    }

    Ok(0)
}

/// The exit status for `rva lint`, given whether its output could be written. The reader closing
/// the pipe early, as `head` does, is not an error.
fn lint_exit_status(result: io::Result<i32>) -> i32 {
    match result {
        Ok(status) => status,
        Err(err) if err.kind() == ErrorKind::BrokenPipe => 0,
        Err(err) => {
            eprintln!("rva lint: unable to write output: {err}");
            2
        }
    }
}

/// Write the function(s) each instruction belongs to, as JSON lines, to `out`.
fn write_functions(
    cfg: &riscv_analysis::cfg::Cfg,
    parser: &RVFileParser<IOFileReader>,
    out: &std::path::Path,
) {
    let mut text = String::new();
    for node in cfg.iter_source() {
        let rv = node.node();
        let mut names: Vec<String> = node.functions().iter().map(|f| function_name(f)).collect();
        names.sort();
        let file = parser.reader.get_filename(rv.file()).unwrap_or_default();
        text.push_str(
            &serde_json::json!({
                "file": file,
                "line": rv.range().start().zero_idx_line() + 1,
                "functions": names,
            })
            .to_string(),
        );
        text.push('\n');
    }
    if let Err(err) = std::fs::write(out, text) {
        eprintln!("rva lint: unable to write {}: {err}", out.display());
    }
}

fn main() {
    let args = Cli::parse();
    match args.command {
        Commands::Fix(fix) => std::process::exit(run_fix(&fix)),
        Commands::Lint(lint) => std::process::exit(lint_exit_status(run_lint(&lint))),
        #[cfg(feature = "analysis_debugger")]
        Commands::DebugParse(debu) => {
            let reader = IOFileReader::new();
            let mut parser = RVFileParser::new(reader);
            let parsed = parser.parse_from_file(
                debu.input
                    .to_str()
                    .expect("unable to convert path to string"),
                true,
            );
            for err in parsed.1 {
                println!(
                    "({}, {}): {}",
                    parser
                        .reader
                        .get_filename(err.file())
                        .unwrap_or("unknown".to_owned()),
                    err.range(),
                    err
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {

    use crate::IOFileReader;
    use riscv_analysis::cfg::Cfg;
    use riscv_analysis::cfg::CfgWrapper;
    use riscv_analysis::parser::{ProgramEntryType, RVFileParser};
    use riscv_analysis::passes::Manager;

    fn yaml_round_trip(cfg: &CfgWrapper) -> CfgWrapper {
        serde_yaml::from_str(&serde_yaml::to_string(cfg).unwrap()).unwrap()
    }

    macro_rules! file_name {
        ( $ fname: expr) => {
            concat!(env!("CARGO_MANIFEST_DIR"), "/resources/test/", $fname) // assumes Linux ('/')!
        };
    }

    macro_rules! file_test_case {
        ( $ fname: ident) => {
            #[test]
            fn $fname() {
                let filename = concat!(file_name!(stringify!($fname)), "/code.s");
                let compare = concat!(file_name!(stringify!($fname)), "/raw.yaml");
                let reader = IOFileReader::new();
                let mut parser = RVFileParser::new(reader);

                let parsed = parser.parse_from_file(filename, false).unwrap();

                let res: Cfg =
                    Manager::gen_full_cfg(&parsed, None, &ProgramEntryType::FirstInstruction)
                        .unwrap();
                let res = CfgWrapper::from(&res);

                let compare = std::fs::read_to_string(compare).unwrap();
                let compare: CfgWrapper = serde_yaml::from_str(&compare).unwrap();

                let res = yaml_round_trip(&res);

                assert!(res == compare, "file {} does not match expected output, this happens when internal node information behaviour is updated, use \"./generate-full-test-cases.sh\" to update test case outputs to match", filename);
            }
        };
    }
    file_test_case!(loop_check);
    file_test_case!(treg);
}
