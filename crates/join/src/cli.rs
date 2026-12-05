use clap::{ArgAction, CommandFactory, FromArgMatches, Parser};
use std::ffi::OsString;
use std::path::PathBuf;

/// Join lines of two files on a common field — a Windows port of the Linux join command.
///
/// Both files must be sorted on the join field. `-a N` / `-v N` print the
/// unpaired lines of file N (`-v` suppresses the joined lines); each may be
/// given for both files.
#[derive(Parser, Debug)]
#[command(name = "join", version, about, disable_version_flag = true)]
pub struct Args {
    /// Print version information
    #[arg(long = "version", action = ArgAction::Version)]
    pub version: (),

    /// Join on the FIELDth column of file1
    #[arg(short = '1', long, value_name = "FIELD")]
    pub field1: Vec<String>,

    /// Join on the FIELDth column of file2
    #[arg(short = '2', long, value_name = "FIELD")]
    pub field2: Vec<String>,

    /// Join on the FIELDth column of both files (-1 FIELD -2 FIELD)
    #[arg(short = 'j', value_name = "FIELD")]
    pub join_field: Option<String>,

    /// Use CHAR as input and output field separator
    #[arg(short = 't', long = "separator", value_name = "CHAR")]
    pub delimiter: Option<String>,

    /// Also output unpaired lines from FILENUM (1 or 2; may be repeated)
    #[arg(short = 'a', value_name = "FILENUM", allow_hyphen_values = true)]
    pub unpaired: Vec<String>,

    /// Output only unpaired lines from FILENUM (1 or 2; may be repeated)
    #[arg(short = 'v', value_name = "FILENUM", allow_hyphen_values = true)]
    pub only_unpaired: Vec<String>,

    /// Output only unpaired lines from FILENUM (alias for -v)
    #[arg(
        short = 'u',
        value_name = "FILENUM",
        allow_hyphen_values = true,
        hide = true
    )]
    pub only_unpaired_alias: Vec<String>,

    /// Output fields as FIELDS (comma separated F.N; 0 is the join key,
    /// `auto` = every field)
    #[arg(short = 'o', long = "output", value_name = "FIELDS")]
    pub output_format: Option<String>,

    /// Replace empty output fields with STRING
    #[arg(short = 'e', long = "empty", value_name = "STRING")]
    pub empty: Option<String>,

    /// Ignore differences in case when comparing keys
    #[arg(short = 'i', long = "ignore-case")]
    pub ignore_case: bool,

    /// Check that the input is correctly sorted, even if all lines are pairable
    #[arg(long = "check-order")]
    pub check_order: bool,

    /// Do not check that the input is sorted
    #[arg(long)]
    pub nocheck_order: bool,

    /// First file
    #[arg(value_name = "FILE1")]
    pub file1: Option<PathBuf>,

    /// Second file
    #[arg(value_name = "FILE2")]
    pub file2: Option<PathBuf>,

    /// Operands beyond the second file (reported like GNU's "extra operand")
    #[arg(value_name = "EXTRA", hide = true)]
    pub extra: Vec<OsString>,

    /// The value options in command-line order; GNU reports their errors in
    /// that order. Each entry is (argv index, option letter, value).
    #[arg(skip)]
    pub ordered: Vec<(usize, char, String)>,
}

/// The value options whose occurrences are recorded in `Args::ordered`.
const ORDERED_OPTIONS: [(&str, char); 8] = [
    ("unpaired", 'a'),
    ("only_unpaired", 'v'),
    ("only_unpaired_alias", 'u'),
    ("field1", '1'),
    ("field2", '2'),
    ("join_field", 'j'),
    ("delimiter", 't'),
    ("output_format", 'o'),
];

pub fn parse_args() -> Args {
    parse_from(std::env::args_os())
}

pub fn parse_from(argv: impl IntoIterator<Item = OsString>) -> Args {
    let argv: Vec<OsString> = argv.into_iter().collect();
    let mut command = Args::command();
    let matches = command
        .try_get_matches_from_mut(&argv)
        .unwrap_or_else(|error| error.exit());
    let mut args = Args::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let mut ordered = Vec::new();
    for (id, letter) in ORDERED_OPTIONS {
        let values: Vec<&str> = matches
            .get_many::<String>(id)
            .map(|values| values.map(String::as_str).collect())
            .unwrap_or_default();
        let indices: Vec<usize> = matches
            .indices_of(id)
            .map(|indices| indices.collect())
            .unwrap_or_default();
        for (index, value) in indices.into_iter().zip(values) {
            ordered.push((index, letter, value.to_string()));
        }
    }
    ordered.sort_by_key(|(index, _, _)| *index);
    args.ordered = ordered;
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        parse_from(args.iter().map(OsString::from))
    }

    #[test]
    fn unpaired_options_accumulate_in_both_forms() {
        let args = parse(&["join", "-a", "1", "-a2", "f1", "f2"]);
        assert_eq!(args.unpaired, vec!["1", "2"]);
        let args = parse(&["join", "-v1", "-v", "2", "f1", "f2"]);
        assert_eq!(args.only_unpaired, vec!["1", "2"]);
    }

    #[test]
    fn value_options_keep_command_line_order() {
        let args = parse(&["join", "-t", ",", "-a1", "-o", "0", "-v", "2", "f1", "f2"]);
        // clap numbers the value of `-a1` after the option itself; the
        // relative order is what the GNU-style validation relies on.
        let order: Vec<(char, &str)> = args
            .ordered
            .iter()
            .map(|(_, letter, value)| (*letter, value.as_str()))
            .collect();
        assert_eq!(order, [('t', ","), ('a', "1"), ('o', "0"), ('v', "2")]);
    }

    #[test]
    fn a_bare_v_takes_the_next_argument_like_gnu() {
        let args = parse(&["join", "-v", "f1", "f2"]);
        assert_eq!(args.only_unpaired, vec!["f1"]);
        assert_eq!(args.file1, Some(PathBuf::from("f2")));
        assert_eq!(args.file2, None);
    }

    #[test]
    fn extra_operands_are_collected() {
        let args = parse(&["join", "f1", "f2", "f3"]);
        assert_eq!(args.extra.len(), 1);
        assert_eq!(args.extra[0], OsString::from("f3"));
    }
}
