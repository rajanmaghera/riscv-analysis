mod printer;
use pretty_print_options::PrettyPrintOptions;
use printer::*;
mod pretty_print_options;

use riscv_analysis::fix::{apply_manipulations, fix_stack};
use riscv_analysis::passes::DiagnosticItem;
use riscv_analysis::{parser::RVFileParser, passes::DiagnosticManager};
use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::{collections::HashMap, str::FromStr};
use uuid::Uuid;

use riscv_analysis::analysis::assumptions::{Assumption, Assumptions};
use riscv_analysis::lints::StackPass;
use riscv_analysis::passes::DiagnosticLocation;
use riscv_analysis::passes::LintPass;
use riscv_analysis::passes::{Manager, PhaseTimings};

use clap::{Args, Parser, Subcommand};
use riscv_analysis::parser::{
    HasRegisterSets, InstructionProperties, LabelString, Position, ProgramEntryType, RVRegister,
    RVToken, Range, TokenType, With,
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
    /// Debug options for testing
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
        // Example strings; _main:a0,a1:a0;
        let (name, args_rets) = s.split_once(":").ok_or(error_msg)?;
        let (args, rets) = args_rets.split_once(":").ok_or(error_msg)?;

        Ok(Self {
            name: name.to_string(),
            arg_registers: args
                .split(",")
                .filter_map(|x| {
                    if x.is_empty() {
                        None
                    } else {
                        Some(RVRegister::from_str(x).map_err(|_| error_msg))
                    }
                })
                .collect::<Result<HashSet<_>, _>>()?,
            ret_registers: rets
                .split(",")
                .filter_map(|x| {
                    if x.is_empty() {
                        None
                    } else {
                        Some(RVRegister::from_str(x).map_err(|_| error_msg))
                    }
                })
                .collect::<Result<HashSet<_>, _>>()?,
        })
    }
}

#[derive(Args)]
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
    /// Print the wall time of each phase (parse, cfg, functions, values, liveness, lints,
    /// total) in microseconds, as one JSON object on standard error.
    #[clap(long)]
    timings: bool,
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
}

#[cfg(feature = "analysis_debugger")]
#[derive(Args)]
struct DebugParse {
    /// Input file
    input: PathBuf,
}

#[derive(Clone)]
struct IOFileReader {
    // path, uuid
    files: HashMap<uuid::Uuid, (String, String)>,
    base_file: Option<uuid::Uuid>,
}

impl IOFileReader {
    fn new() -> Self {
        IOFileReader {
            files: HashMap::new(),
            base_file: None,
        }
    }
}

impl FileReader for IOFileReader {
    fn get_text(&self, uuid: uuid::Uuid) -> Option<String> {
        self.files.get(&uuid).map(|(_, text)| text.clone())
    }
    fn get_filename(&self, uuid: uuid::Uuid) -> Option<String> {
        self.files.get(&uuid).map(|(path, _)| path.clone())
    }

    fn import_file(
        &mut self,
        path: &str,
        parent_file: Option<uuid::Uuid>,
    ) -> Result<(Uuid, String), FileReaderError> {
        let path = if let Some(id) = parent_file {
            // get parent from uuid
            let parent = self.files.get(&id).map(|(path, _)| path);
            if let Some(parent) = parent {
                // join parent path to path
                let parent = PathBuf::from_str(parent)
                    .ok()
                    .ok_or(FileReaderError::InvalidPath)?;
                let parent = parent.parent().ok_or(FileReaderError::InvalidPath)?;
                parent
                    .join(path)
                    .to_str()
                    .ok_or(FileReaderError::InvalidPath)?
                    .to_owned()
            } else {
                return Err(FileReaderError::InternalFileNotFound);
            }
        } else {
            let full_path = PathBuf::from_str(path).map_err(|_| FileReaderError::InvalidPath)?;
            full_path
                .canonicalize()
                .map_err(|_| FileReaderError::Unexpected)?
                .to_str()
                .ok_or(FileReaderError::Unexpected)?
                .to_owned()
        };

        // open file and read it
        let file = match std::fs::read_to_string(path.clone()) {
            Ok(file) => file,
            Err(err) => return Err(FileReaderError::IOErr(err.to_string())),
        };

        // store full path to file
        let uuid = uuid::Uuid::new_v4();
        self.base_file.get_or_insert(uuid);
        if self
            .files
            .insert(uuid, (path.clone(), file.clone()))
            .is_some()
        {
            return Err(FileReaderError::FileAlreadyRead(path));
        }

        Ok((uuid, file))
    }

    fn get_base_file(&self) -> Option<uuid::Uuid> {
        self.base_file
    }
}

fn run_fix(fix: Fix) -> i32 {
    let mut parser = RVFileParser::new(IOFileReader::new());
    let parsed = match parser.parse_from_file(
        fix.path.to_str().expect("unable to convert path to string"),
        false,
    ) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("rva fix: unable to read {}: {err:?}", fix.path.display());
            return 2;
        }
    };
    if !parsed.errors.is_empty() {
        eprintln!(
            "rva fix: {} has parse errors; run `rva lint` first",
            fix.path.display()
        );
        return 2;
    }
    let cfg = match Manager::gen_full_cfg(&parsed, None, &ProgramEntryType::FirstInstruction) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("rva fix: {err}");
            return 2;
        }
    };
    let base = parser.reader.get_base_file().expect("base file was read");
    let source = parser.reader.get_text(base).expect("base file was read");

    let mut functions: Vec<_> = cfg.get_all_functions().collect();
    functions.sort_by_key(|func| func.entry().node().range().start().raw_index());
    let mut found = HashSet::new();
    let mut manipulations = Vec::new();
    let mut status = 0;
    for func in functions {
        let names: Vec<String> = func.labels().iter().map(|l| l.get().to_string()).collect();
        if !fix.functions.is_empty() && !names.iter().any(|n| fix.functions.contains(n)) {
            continue;
        }
        found.extend(names);
        let edits = match fix_stack(&cfg, func) {
            Ok(edits) => edits,
            Err(reason) => {
                eprintln!("rva fix: not fixing {}: {reason}", func.name());
                status = 1;
                continue;
            }
        };
        if edits.iter().any(|edit| edit.file() != base) {
            eprintln!(
                "rva fix: not fixing {}: it is not in {}",
                func.name(),
                fix.path.display()
            );
            continue;
        }
        manipulations.extend(edits);
    }
    for name in &fix.functions {
        if !found.contains(name) {
            eprintln!("rva fix: no function named {name}");
            status = 1;
        }
    }

    let fixed = apply_manipulations(&source, &manipulations);
    let written = match (fix.in_place, &fix.output) {
        (true, _) => std::fs::write(&fix.path, fixed),
        (false, Some(output)) => std::fs::write(output, fixed),
        (false, None) => std::io::stdout().write_all(fixed.as_bytes()),
    };
    if let Err(err) = written {
        eprintln!("rva fix: unable to write output: {err}");
        return 2;
    }
    status
}

fn main() {
    let args = Cli::parse();
    match args.command {
        Commands::Fix(fix) => std::process::exit(run_fix(fix)),
        Commands::Lint(lint) => {
            Assumptions::without(lint.ablate.iter().copied()).set_current();
            let start = std::time::Instant::now();
            let mut timings = if lint.timings {
                PhaseTimings::enabled()
            } else {
                PhaseTimings::default()
            };
            let reader = IOFileReader::new();
            let cli_args_filename = Uuid::new_v4();
            let program_entry_type =
                match (lint.no_program_entry_at_start, lint.program_entry_label) {
                    (_, Some(label)) => ProgramEntryType::LookForLabel(With::new(
                        LabelString::new(label.clone()),
                        RVToken::new(
                            TokenType::Label(label.clone()),
                            label.clone(),
                            Range::new(
                                Position::new(0, 0, 0),
                                Position::new(0, label.len(), label.len()),
                            ),
                            cli_args_filename,
                        ),
                    )),
                    (false, None) => ProgramEntryType::FirstInstruction,
                    (true, None) => ProgramEntryType::None,
                };
            let mut parser = RVFileParser::new(reader);

            let mut diags = Vec::new();
            let parsed = timings
                .time("parse", || {
                    parser.parse_from_file(
                        lint.path
                            .to_str()
                            .expect("unable to convert path to string"),
                        false,
                    )
                })
                .expect("unable to read file");
            diags.extend(parsed.errors.iter().cloned().map(DiagnosticItem::from));

            let named_functions: HashSet<String> = lint
                .function_names
                .iter()
                .flatten()
                .map(|item| item.name.clone())
                .collect();
            let mut seen_call_targets = HashSet::new();
            let undefined_call_targets: Vec<_> = if lint.undefined_calls_are_external {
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
            } else {
                Vec::new()
            };
            let function_names = match (lint.function_names, undefined_call_targets.is_empty()) {
                (None, true) => None,
                (names, _) => Some(names.unwrap_or_default()),
            };

            match Manager::gen_full_cfg_timed(
                &parsed,
                function_names.map(|x| {
                    x.into_iter()
                        .map(|item| {
                            (
                                With::new(
                                    LabelString::new(item.name.clone()),
                                    RVToken::new(
                                        TokenType::Label(item.name.clone()),
                                        item.name.clone(),
                                        Range::new(
                                            Position::new(0, 0, 0),
                                            Position::new(0, item.name.len(), item.name.len()),
                                        ),
                                        cli_args_filename,
                                    ),
                                ),
                                item.arg_registers.into_iter().collect(),
                                item.ret_registers.into_iter().collect(),
                            )
                        })
                        .chain(undefined_call_targets)
                        .collect()
                }),
                &program_entry_type,
                &mut timings,
            ) {
                Ok(full_cfg) => {
                    // if debug, print out the cfg
                    if lint.yaml {
                        let wrapped = riscv_analysis::cfg::CfgWrapper::from(&full_cfg);
                        println!("{}", serde_yaml::to_string(&wrapped).unwrap());
                    } else if lint.debug {
                        println!("{}", full_cfg);
                    }
                    let mut errs = DiagnosticManager::new();
                    let mut manager = Manager::new();
                    manager.register_and_enable_built_in_passes();
                    manager
                        .register_pass(Box::new(StackPass::with_alignment(lint.stack_alignment)));
                    manager.enable_pass(StackPass::new().get_pass_name());
                    timings.time("lints", || manager.run_diagnostics(&full_cfg, &mut errs));
                    diags.extend(errs.iter().map(DiagnosticItem::from_displayable))
                }
                Err(err) => {
                    diags.push(DiagnosticItem::from(*err));
                }
            };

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

                // Output as JSON
                if lint.json {
                    let mut printer = JSONPrint::new(diags);
                    printer.display_errors(&parser);
                }
                // Pretty print output
                else {
                    let mut printer = PrettyPrint::new(
                        diags,
                        PrettyPrintOptions::new()
                            .color(!lint.no_color)
                            .compact(lint.compact)
                            .all_files(lint.all_files),
                    );
                    printer.display_errors(&parser);
                    #[cfg(feature = "c229")]
                    println ! ("You are using an alpha version of this software. Please report any bugs to the developers.");
                }
            }
        }
        #[cfg(feature = "analysis_debugger")]
        Commands::DebugParse(debu) => {
            // Debug mode that prints out parsing errors only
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

                // deserialize the yaml file
                let compare = std::fs::read_to_string(compare).unwrap();
                let compare: CfgWrapper = serde_yaml::from_str(&compare).unwrap();

                // read the res into yaml format to match
                let res = serde_yaml::to_string(&res).unwrap();
                let res: CfgWrapper = serde_yaml::from_str(&res).unwrap();

                assert!(res == compare, "file {} does not match expected output, this happens when internal node information behaviour is updated, use \"./generate-full-test-cases.sh\" to update test case outputs to match", filename);
            }
        };
    }
    file_test_case!(loop_check);
    file_test_case!(treg);
}
