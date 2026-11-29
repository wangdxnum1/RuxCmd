use clap::Parser;

#[derive(Parser, Debug)]
#[command(
    name = "uniq",
    about = "Report or omit repeated lines",
    version = "0.1.0",
    disable_version_flag = true
)]
pub struct Cli {
    /// Use NUL instead of newline as the record delimiter
    #[arg(short = 'z', long = "zero-terminated")]
    pub zero_terminated: bool,
    #[arg(
        short = 'c',
        long = "count",
        help = "Prefix lines by the number of occurrences"
    )]
    pub count: bool,

    #[arg(short = 'd', long = "repeated", help = "Only print duplicate lines")]
    pub duplicate_only: bool,

    #[arg(short = 'u', long = "unique", help = "Only print unique lines")]
    pub unique_only: bool,

    #[arg(short = 'i', long = "ignore-case", help = "Ignore case when comparing")]
    pub ignore_case: bool,

    #[arg(
        short = 'f',
        long = "skip-fields",
        help = "Avoid comparing the first N fields"
    )]
    pub skip_fields: Option<usize>,

    #[arg(
        short = 's',
        long = "skip-chars",
        help = "Avoid comparing the first N characters"
    )]
    pub skip_chars: Option<usize>,

    #[arg(
        short = 'w',
        long = "check-chars",
        value_name = "N",
        help = "Check only the first N characters for equality"
    )]
    pub check_chars: Option<usize>,

    /// Print all duplicate lines without group delimiters. GNU getopt keeps
    /// `-D` valueless, so the methods are long-form only. Count tolerates
    /// repeated flags the way getopt re-sets them.
    #[arg(
        short = 'D',
        action = clap::ArgAction::Count,
        default_value_t = 0,
        help = "Print all duplicate lines"
    )]
    pub all_repeated_flag: u8,

    /// Delimit the duplicate groups; GNU accepts none/prepend/separate and
    /// only with `=`. When both -D and this appear, the last one wins.
    #[arg(
        long = "all-repeated",
        num_args(0..=1),
        require_equals(true),
        default_missing_value = "none",
        help = "Print all duplicate lines; delimit groups with none, prepend or separate"
    )]
    pub all_repeated: Option<String>,

    /// Show all lines, separating groups. GNU accepts
    /// prepend/append/separate/both and only with `=`; bare means separate.
    #[arg(
        long = "group",
        num_args(0..=1),
        require_equals(true),
        default_missing_value = "separate",
        help = "Show all items, separating groups with prepend, append, separate or both"
    )]
    pub group: Option<String>,

    #[arg(short = 'v', long = "version", help = "Print version information")]
    pub version: bool,

    #[arg(value_name = "INPUT", help = "Input file (default: stdin)")]
    pub input: Option<String>,

    /// Write the filtered output to this file instead of standard output
    #[arg(value_name = "OUTPUT", help = "Output file (default: stdout)")]
    pub output: Option<String>,
}

/// Where `-D/--all-repeated` puts its group delimiters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelimitGroups {
    /// `-D` bare: no delimiters.
    None,
    /// `--all-repeated=prepend`: delimiter before every duplicate group.
    Prepend,
    /// `--all-repeated=separate`: delimiter between duplicate groups.
    Separate,
}

/// How `--group` separates groups of equal lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grouping {
    Prepend,
    Append,
    Separate,
    Both,
}

/// Validation and resolution in GNU's order: --group exclusivity first, then
/// the -D/-c conflict. Invalid method arguments exit 1 with GNU's wording.
pub struct Resolved {
    pub all_repeated: bool,
    pub delimit_groups: DelimitGroups,
    pub grouping: Option<Grouping>,
}

pub fn resolve(args: &Cli) -> Resolved {
    // Every --all-repeated value is validated like GNU getopt would at parse
    // time, even when -D ends up winning the last-occurrence contest.
    if let Some(method) = &args.all_repeated {
        match method.as_str() {
            "none" | "prepend" | "separate" => {}
            other => invalid_method(other, "--all-repeated", &["none", "prepend", "separate"]),
        }
    }
    let (all_repeated, method) = if args.all_repeated_flag > 0 && args.all_repeated.is_some() {
        // GNU getopt: when both -D and --all-repeated appear, the last one
        // on the command line wins.
        let argv: Vec<String> = std::env::args().collect();
        let short_last = argv.iter().rposition(|a| a == "-D");
        let long_last = argv
            .iter()
            .rposition(|a| a == "--all-repeated" || a.starts_with("--all-repeated="));
        if long_last > short_last {
            (true, args.all_repeated.as_deref())
        } else {
            (true, None)
        }
    } else if args.all_repeated_flag > 0 {
        (true, None)
    } else {
        (args.all_repeated.is_some(), args.all_repeated.as_deref())
    };
    let grouping = match &args.group {
        Some(method) => match method.as_str() {
            "prepend" => Some(Grouping::Prepend),
            "append" => Some(Grouping::Append),
            "separate" => Some(Grouping::Separate),
            "both" => Some(Grouping::Both),
            other => invalid_method(other, "--group", &["prepend", "append", "separate", "both"]),
        },
        None => None,
    };
    if grouping.is_some()
        && (args.count
            || args.duplicate_only
            || args.all_repeated_flag > 0
            || args.all_repeated.is_some()
            || args.unique_only)
    {
        eprintln!("uniq: --group is mutually exclusive with -c/-d/-D/-u");
        eprintln!("Try 'uniq --help' for more information.");
        std::process::exit(1);
    }
    if all_repeated && args.count {
        eprintln!("uniq: printing all duplicated lines and repeat counts is meaningless");
        eprintln!("Try 'uniq --help' for more information.");
        std::process::exit(1);
    }
    let delimit_groups = match method {
        None => DelimitGroups::None,
        Some("none") => DelimitGroups::None,
        Some("prepend") => DelimitGroups::Prepend,
        Some("separate") => DelimitGroups::Separate,
        Some(_) => unreachable!("validated above"),
    };
    Resolved {
        all_repeated,
        delimit_groups,
        grouping,
    }
}

fn invalid_method(value: &str, option: &str, valid: &[&str]) -> ! {
    eprintln!("uniq: invalid argument \u{2018}{value}\u{2019} for \u{2018}{option}\u{2019}");
    eprintln!("Valid arguments are:");
    for name in valid {
        eprintln!("  - \u{2018}{name}\u{2019}");
    }
    eprintln!("Try 'uniq --help' for more information.");
    std::process::exit(1);
}
