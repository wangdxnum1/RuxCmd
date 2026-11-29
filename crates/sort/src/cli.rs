use clap::Parser;
use std::path::PathBuf;

/// Sort lines of text — a Windows port of the Linux sort command.
#[derive(Parser, Debug)]
#[command(
    name = "sort",
    version,
    about,
    disable_version_flag = true,
    disable_help_flag = true
)]
pub struct Args {
    /// Use NUL instead of newline to separate input and output records
    #[arg(short = 'z', long = "zero-terminated")]
    pub zero_terminated: bool,
    /// Sort in reverse order
    #[arg(short = 'r', long = "reverse")]
    pub reverse: bool,

    /// Sort by numeric value
    #[arg(short = 'n', long = "numeric-sort")]
    pub numeric: bool,

    /// Ignore case distinctions
    #[arg(short = 'f', long = "ignore-case")]
    pub ignore_case: bool,

    /// Sort by human-readable numbers (e.g., 1K, 2M), 1024-based
    #[arg(short = 'h', long = "human-numeric-sort")]
    pub human_numeric: bool,

    /// Sort by general numeric value (full floating point, like GNU -g)
    #[arg(short = 'g', long = "general-numeric-sort")]
    pub general_numeric: bool,

    /// Sort by month name (Jan..Dec, case-insensitive; GNU -M)
    #[arg(short = 'M', long = "month-sort")]
    pub month_sort: bool,

    /// Remove lines whose sort keys compare equal (applied after sorting)
    #[arg(short = 'u', long = "unique")]
    pub unique: bool,

    /// Check that input is sorted (with -r: reverse-sorted)
    #[arg(short = 'c', long = "check")]
    pub check: bool,

    /// Check that input is sorted silently (no diagnostic, exit code only)
    #[arg(short = 'C', long = "check-silent")]
    pub check_silent: bool,

    /// Ignore leading blanks when comparing
    #[arg(short = 'b', long = "ignore-leading-blanks")]
    pub ignore_blanks: bool,

    /// Use a stable sort (Rust sort_by is always stable; accepted for GNU compatibility)
    #[arg(short = 's', long = "stable")]
    pub stable: bool,

    /// Sort using key fields F1 through F2 (1-indexed, inclusive); without
    /// `,F2` the key runs from field F1 to end of line. Field-character
    /// offsets (`-k2.3`, `-k2.2,2.4`) are supported.
    #[arg(short = 'k', long = "key", value_name = "F[.C][,F[.C]]")]
    pub key: Option<String>,

    /// Use SEP (a single character) as the field separator; without SEP,
    /// fields are split on runs of blanks
    #[arg(short = 't', long = "field-separator", value_name = "SEP")]
    pub delimiter: Option<String>,

    /// The file(s) to sort
    #[arg(value_name = "FILE")]
    pub files: Vec<PathBuf>,

    /// Show version information
    #[arg(short = 'v', long = "version", action = clap::ArgAction::Version)]
    pub version: (),

    /// Print help information
    #[arg(long = "help", action = clap::ArgAction::Help)]
    pub help: (),
}
