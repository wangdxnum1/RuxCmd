use clap::{CommandFactory, FromArgMatches, Parser};
use std::ffi::{OsStr, OsString};

/// Stream editor for filtering and transforming text — a Windows port of the Linux sed command.
///
/// Supported subset: `s/pat/rep/[g][N][p][i]`, `y`, `p`, `d`, `q`, `z`,
/// `a`, `i`, `c` commands with optional addresses (line number, `$`,
/// `/regex/`, `N~M`, `addr,addr` ranges) and `#` comments; scripts may be
/// given with `-e`, `-f` or as the first operand.
/// Matching uses POSIX BRE by default, or ERE with -E.
#[derive(Parser, Debug)]
#[command(name = "sed", version, about, disable_version_flag = true)]
pub struct Args {
    /// Add the script to the commands to be executed
    #[arg(short = 'e', long = "expression", value_name = "SCRIPT")]
    pub expressions: Vec<String>,

    /// Read the script from FILE
    #[arg(short = 'f', long = "file", value_name = "SCRIPT_FILE")]
    pub script_files: Vec<String>,

    /// Suppress automatic printing of pattern space
    #[arg(short = 'n', long = "quiet", visible_alias = "silent")]
    pub quiet: bool,

    /// Edit files in place, rewriting through a temp file + rename;
    /// an attached SUFFIX (-i.bak / --in-place=.bak) keeps a backup copy
    #[arg(
        short = 'i',
        long = "in-place",
        value_name = "SUFFIX",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = ""
    )]
    pub in_place: Option<String>,

    /// Consider files as separate rather than as a single continuous stream
    #[arg(short = 's', long = "separate")]
    pub separate: bool,

    /// Use extended regular expressions (ERE) in scripts
    #[arg(short = 'E', short_alias = 'r', long = "regexp-extended")]
    pub extended: bool,

    /// The script (when no -e is given) followed by the file(s) to edit
    #[arg(value_name = "SCRIPT FILE...")]
    pub operands: Vec<String>,

    /// Show version information
    #[arg(short = 'V', long = "version", action = clap::ArgAction::Version)]
    pub version: (),

    /// The `-e`/`-f` scripts in command-line order. clap keeps each option
    /// separately; GNU compiles the scripts in the order they were given.
    #[arg(skip)]
    pub scripts: Vec<ScriptArg>,
}

/// One `-e` or `-f` option of the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptArg {
    Expression(String),
    File(String),
}

/// Parse the process arguments with GNU `sed -i[SUFFIX]` semantics: the
/// optional SUFFIX is only taken from an attached form (`-i.bak`), never
/// from the following argv element, so `sed -i 's/a/b/' file` keeps both
/// operands positional. clap's `require_equals` covers `-i`, `-i=.bak` and
/// `--in-place[=.bak]`; the attached short form is rewritten here first.
pub fn parse_args() -> Args {
    parse_from(std::env::args_os())
}

pub fn parse_from(argv: impl IntoIterator<Item = OsString>) -> Args {
    let argv: Vec<OsString> = rewrite_attached_in_place(argv);
    let mut command = Args::command();
    let matches = command
        .try_get_matches_from_mut(&argv)
        .unwrap_or_else(|error| error.exit());
    let mut args = Args::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    // clap reports the argv index of every value, so sorting by it restores
    // the order the options were given in.
    let mut positioned = scripts_of(&matches, "expressions", ScriptArg::Expression);
    positioned.extend(scripts_of(&matches, "script_files", ScriptArg::File));
    positioned.sort_by_key(|(index, _)| *index);
    args.scripts = positioned.into_iter().map(|(_, script)| script).collect();
    args
}

/// The values of one repeated option with their argv index.
fn scripts_of(
    matches: &clap::ArgMatches,
    id: &str,
    make: fn(String) -> ScriptArg,
) -> Vec<(usize, ScriptArg)> {
    let values: Vec<&str> = matches
        .get_many::<String>(id)
        .map(|values| values.map(String::as_str).collect())
        .unwrap_or_default();
    let indices: Vec<usize> = matches
        .indices_of(id)
        .map(|indices| indices.collect())
        .unwrap_or_default();
    indices
        .into_iter()
        .zip(values)
        .map(|(index, value)| (index, make(value.to_string())))
        .collect()
}

fn rewrite_attached_in_place(argv: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut operands_only = false;
    for arg in argv {
        if operands_only {
            out.push(arg);
            continue;
        }
        if arg.as_encoded_bytes() == b"--" {
            operands_only = true;
            out.push(arg);
            continue;
        }
        let lossy = arg.to_string_lossy();
        if lossy.starts_with("--") {
            out.push(arg);
            continue;
        }
        if let Some(rest) = lossy.strip_prefix("-i") {
            if rest.is_empty() || rest.starts_with('=') {
                out.push(arg);
            } else {
                let mut rewritten = OsString::from("--in-place=");
                rewritten.push(OsStr::new(rest));
                out.push(rewritten);
            }
        } else {
            out.push(arg);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        parse_from(args.iter().map(OsString::from))
    }

    #[test]
    fn bare_in_place_has_empty_suffix() {
        let args = parse(&["sed", "-i", "s/a/b/", "f.txt"]);
        assert_eq!(args.in_place.as_deref(), Some(""));
        assert_eq!(args.operands, vec!["s/a/b/", "f.txt"]);
    }

    #[test]
    fn attached_short_in_place_suffix() {
        let args = parse(&["sed", "-i.bak", "s/a/b/", "f.txt"]);
        assert_eq!(args.in_place.as_deref(), Some(".bak"));
        assert_eq!(args.operands, vec!["s/a/b/", "f.txt"]);
    }

    #[test]
    fn long_in_place_with_equals_suffix() {
        let args = parse(&["sed", "--in-place=.orig", "s/a/b/", "f.txt"]);
        assert_eq!(args.in_place.as_deref(), Some(".orig"));
        assert_eq!(args.operands, vec!["s/a/b/", "f.txt"]);
    }

    #[test]
    fn rewrite_converts_attached_short_form() {
        let argv: Vec<OsString> = ["sed", "-i.bak", "x"].iter().map(OsString::from).collect();
        let rewritten = rewrite_attached_in_place(argv);
        assert_eq!(
            rewritten,
            vec![
                OsString::from("sed"),
                OsString::from("--in-place=.bak"),
                OsString::from("x")
            ]
        );
    }

    #[test]
    fn rewrite_keeps_bare_and_equals_forms() {
        let argv: Vec<OsString> = ["sed", "-i", "-i=.b", "--", "-i.bak"]
            .iter()
            .map(OsString::from)
            .collect();
        let rewritten = rewrite_attached_in_place(argv);
        assert_eq!(
            rewritten,
            vec![
                OsString::from("sed"),
                OsString::from("-i"),
                OsString::from("-i=.b"),
                OsString::from("--"),
                OsString::from("-i.bak")
            ]
        );
    }

    #[test]
    fn quiet_flag_and_alias_parse() {
        let args = parse(&["sed", "-n", "2p"]);
        assert!(args.quiet);
        let args = parse(&["sed", "--silent", "2p"]);
        assert!(args.quiet);
    }

    #[test]
    fn scripts_keep_command_line_order() {
        let args = parse(&[
            "sed",
            "-e",
            "s/a/x/",
            "--file=one.sed",
            "-f",
            "two.sed",
            "--expression=s/b/y/",
        ]);
        assert_eq!(
            args.scripts,
            vec![
                ScriptArg::Expression("s/a/x/".to_string()),
                ScriptArg::File("one.sed".to_string()),
                ScriptArg::File("two.sed".to_string()),
                ScriptArg::Expression("s/b/y/".to_string()),
            ]
        );
        assert_eq!(parse(&["sed", "s/a/x/", "f.txt"]).scripts, Vec::new());
    }
}
