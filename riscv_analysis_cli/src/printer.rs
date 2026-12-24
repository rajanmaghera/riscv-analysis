use std::collections::HashMap;
use std::fs;
use std::io::Write;

use colored::Colorize;

use riscv_analysis::parser::{RVFileParser, Range};
use riscv_analysis::passes::{DiagnosticItem, SeverityLevel};
use riscv_analysis::reader::FileReader;
use uuid::Uuid;

use riscv_analysis_cli::wrapper::{DiagnosticTestCase, RelatedTestCase, TestCase};

use crate::pretty_print_options::PrettyPrintOptions;

fn severity_label(level: &SeverityLevel) -> &'static str {
    match level {
        SeverityLevel::Error => "Error",
        SeverityLevel::Warning => "Warning",
        SeverityLevel::Information => "Info",
        SeverityLevel::Hint => "Hint",
    }
}

pub trait ErrorDisplay {
    /// Write the diagnostics to stdout.
    ///
    /// # Errors
    ///
    /// Returns the error if the diagnostics cannot be written.
    fn display_errors<T: FileReader>(&mut self, parser: &RVFileParser<T>) -> std::io::Result<()>;
}

/// Pretty printer for errors.
pub struct PrettyPrint {
    diagnostics: Vec<DiagnosticItem>,
    file_lines_cache: HashMap<Uuid, Vec<String>>,
    options: PrettyPrintOptions,
}

impl PrettyPrint {
    pub fn new(errors: Vec<DiagnosticItem>, options: PrettyPrintOptions) -> Self {
        Self {
            diagnostics: errors,
            file_lines_cache: HashMap::new(),
            options,
        }
    }

    /// Return the contents of a file, caching the results.
    fn get_file<T: FileReader>(
        &mut self,
        parser: &RVFileParser<T>,
        file: &Uuid,
    ) -> Option<&Vec<String>> {
        if !self.file_lines_cache.contains_key(file) {
            let path = parser.reader.get_filename(*file)?;
            let contents = fs::read_to_string(path).ok()?;
            let lines: Vec<String> = contents
                .split('\n')
                .map(std::string::ToString::to_string)
                .collect();
            self.file_lines_cache.insert(*file, lines);
        }

        self.file_lines_cache.get(file)
    }

    /// Get the region associated with LINE.
    fn get_line(contents: &[String], line: usize) -> Option<&String> {
        contents.get(line)
    }
    /// Return the name of a severity level
    fn level_string(&self, level: &SeverityLevel) -> String {
        if self.options.color {
            match level {
                SeverityLevel::Error => "Error".red(),
                SeverityLevel::Warning => "Warning".yellow(),
                SeverityLevel::Information => "Info".blue(),
                SeverityLevel::Hint => "Hint".green(),
            }
            .bold()
            .to_string()
        } else {
            severity_label(level).to_string()
        }
    }

    /// Format the source region portion of the message.
    fn format_region(text: &str, line: usize, start: usize, end: usize) -> String {
        let line_number = line + 1;
        let gutter = " ".repeat(line_number.to_string().len() + 1);
        let indent = text.chars().position(|c| !c.is_whitespace()).unwrap_or(0);

        // HACK: Use the text line so we have the same tab spacing
        let mut caret_line: String = text
            .get(indent..)
            .unwrap_or_default()
            .chars()
            .map(|c| if c.is_whitespace() { c } else { ' ' })
            .collect();
        let carets = "^".repeat(end.saturating_sub(start));
        caret_line.replace_range(start.saturating_sub(indent).., &carets);

        let aligned = text.trim();
        format!("{gutter} |\n {line_number} | {aligned}\n{gutter} | {caret_line}\n")
    }

    /// Format the source line `range` starts on, with carets under `range`.
    fn format_source<T: FileReader>(
        &mut self,
        parser: &RVFileParser<T>,
        file: Uuid,
        range: &Range,
    ) -> Option<String> {
        let text = self.get_file(parser, &file)?;
        let line = range.start().zero_idx_line();
        let region = Self::get_line(text, line)?;
        Some(Self::format_region(
            region,
            line,
            range.start().zero_idx_column(),
            range.end().zero_idx_column(),
        ))
    }

    /// Format a diagnostic item in a compact (one-line) form.
    fn format_item_compact<T: FileReader>(
        &mut self,
        parser: &RVFileParser<T>,
        item: &DiagnosticItem,
    ) -> String {
        let level = self.level_string(&item.level);
        let title = &item.title;
        let path = parser
            .reader
            .get_filename(item.file)
            .unwrap_or("<unknown file>".to_string());
        let start = item.range.start().one_idx_line();
        let start_col = item.range.start().one_idx_column();
        let end_col = item.range.end().one_idx_column();

        format!("{level}: {title} in {path} at {start} {start_col}:{end_col}\n")
    }

    /// Format a diagnostic item.
    fn format_item<T: FileReader>(
        &mut self,
        parser: &RVFileParser<T>,
        item: &DiagnosticItem,
    ) -> String {
        let level = self.level_string(&item.level);
        let title = &item.title;
        let path = parser
            .reader
            .get_filename(item.file)
            .unwrap_or("<unknown file>".to_string());

        let mut acc = format!("{level}: {title}\n in file: {path}\n");

        if let Some(source) = self.format_source(parser, item.file, &item.range) {
            acc.push_str(&source);
        }

        if !item.description.is_empty() {
            acc.push_str(format!(" {}\n", item.description).as_str());
        }

        for related in item.related.iter().flatten() {
            acc.push_str(format!(" note: {}\n", related.description).as_str());
            if let Some(source) = self.format_source(parser, related.file, &related.range) {
                acc.push_str(&source);
            }
        }

        acc.push('\n');
        acc
    }
}

impl ErrorDisplay for PrettyPrint {
    fn display_errors<T: FileReader>(&mut self, parser: &RVFileParser<T>) -> std::io::Result<()> {
        let mut stdout = std::io::stdout().lock();
        let mut errors_in_other_files = 0;
        for err in &self.diagnostics.clone() {
            if let Some(base_file) = parser.reader.get_base_file() {
                if err.file != base_file && !self.options.all_files {
                    errors_in_other_files += 1;
                    continue;
                }
            }
            let out = if self.options.compact {
                self.format_item_compact(parser, err)
            } else {
                self.format_item(parser, err)
            };
            write!(stdout, "{out}")?;
        }
        if errors_in_other_files > 0 {
            let end_str = if errors_in_other_files > 1 { "s" } else { "" };
            writeln!(stdout, "{errors_in_other_files} diagnostic{end_str} found in other files. To see all errors, run with the `--all-files` option.")?;
        }
        Ok(())
    }
}

/// Print lints as JSON
pub struct JSONPrint {
    diagnostics: Vec<DiagnosticItem>,
}

impl JSONPrint {
    /// Create a new JSON printer.
    pub fn new(errors: Vec<DiagnosticItem>) -> Self {
        Self {
            diagnostics: errors,
        }
    }

    /// The canonical path of a file, if it is known.
    fn path_of<T: FileReader>(parser: &RVFileParser<T>, file: Uuid) -> Option<String> {
        parser
            .reader
            .get_filename(file)
            .map(|f| fs::canonicalize(f).unwrap_or_default())
            .map(|p| p.to_str().unwrap_or_default().to_string())
    }

    /// Convert a single diagnostic item to JSON
    fn wrap_item<T: FileReader>(
        parser: &RVFileParser<T>,
        item: &DiagnosticItem,
    ) -> DiagnosticTestCase {
        let path = Self::path_of(parser, item.file);
        let level = severity_label(&item.level);

        let related = item
            .related
            .iter()
            .flatten()
            .map(|r| RelatedTestCase {
                file: Self::path_of(parser, r.file),
                description: r.description.clone(),
                range: r.range.clone().into(),
            })
            .collect();

        DiagnosticTestCase {
            file: path,
            title: item.title.clone(),
            description: item.description.clone(),
            level: level.to_string(),
            range: item.range.clone().into(),
            related,
        }
    }
}

impl ErrorDisplay for JSONPrint {
    fn display_errors<T: FileReader>(&mut self, parser: &RVFileParser<T>) -> std::io::Result<()> {
        let diagnostics: Vec<_> = self
            .diagnostics
            .iter()
            .map(|d| Self::wrap_item(parser, d))
            .collect();

        let out = TestCase { diagnostics };
        let mut stdout = std::io::stdout().lock();
        serde_json::to_writer_pretty(&mut stdout, &out)?;
        writeln!(stdout)
    }
}
