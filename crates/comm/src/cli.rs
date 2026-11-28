use clap::Parser;

#[derive(Parser, Debug)]
#[command(
    name = "comm",
    about = "Compare two sorted files line by line",
    version = "0.1.0",
    disable_version_flag = true
)]
pub struct Cli {
    /// Use NUL instead of newline as the record delimiter
    #[arg(short = 'z', long = "zero-terminated")]
    pub zero_terminated: bool,
    #[arg(short = 'v', long = "version", help = "Show version")]
    pub version: bool,

    #[arg(short = '1', help = "Suppress lines unique to file 1")]
    pub hide_col1: bool,

    #[arg(short = '2', help = "Suppress lines unique to file 2")]
    pub hide_col2: bool,

    #[arg(short = '3', help = "Suppress lines that appear in both files")]
    pub hide_col3: bool,

    #[arg(long = "total", help = "Append a total line with unsuppressed counts")]
    pub total: bool,

    #[arg(
        long = "check-order",
        help = "Check that the input is correctly sorted, even if all input lines are pairable"
    )]
    pub check_order: bool,

    #[arg(
        long = "nocheck-order",
        help = "Do not check that the input is correctly sorted"
    )]
    pub nocheck_order: bool,

    #[arg(help = "First sorted file to compare")]
    pub file1: Option<String>,

    #[arg(help = "Second sorted file to compare")]
    pub file2: Option<String>,
}

/// How the sortedness check runs, mirroring GNU comm's three states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckOrderMode {
    /// Default: check only after an unpairable line has been seen; the
    /// diagnostic is a warning and the exit code is 1.
    Default,
    /// `--check-order`: always check; the first inversion exits immediately.
    Enabled,
    /// `--nocheck-order`: never check.
    Disabled,
}

/// GNU getopt lets both flags appear and the last one on the command line
/// wins; when only one is present it decides alone.
pub fn resolve_check_order(args: &Cli) -> CheckOrderMode {
    if args.check_order && args.nocheck_order {
        let argv: Vec<String> = std::env::args().collect();
        let check_last = argv.iter().rposition(|a| a == "--check-order");
        let nocheck_last = argv.iter().rposition(|a| a == "--nocheck-order");
        return match (check_last, nocheck_last) {
            (Some(check), Some(nocheck)) if check > nocheck => CheckOrderMode::Enabled,
            _ => CheckOrderMode::Disabled,
        };
    }
    if args.check_order {
        CheckOrderMode::Enabled
    } else if args.nocheck_order {
        CheckOrderMode::Disabled
    } else {
        CheckOrderMode::Default
    }
}
