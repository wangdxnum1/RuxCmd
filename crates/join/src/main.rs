mod cli;

use clap::Parser;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// How input lines are split into fields.
///
/// GNU join splits on runs of blanks (collapsing them, ignoring leading
/// whitespace) unless `-t` is given, in which case the single character is
/// used verbatim (consecutive occurrences yield empty fields).
#[derive(Clone, Copy)]
enum Separator {
    Whitespace,
    Char(char),
}

impl Separator {
    fn split<'a>(&self, line: &'a str) -> Vec<&'a str> {
        match self {
            Separator::Char(c) => line.split(*c).collect(),
            Separator::Whitespace => line.split_whitespace().collect(),
        }
    }

    /// The separator used between output fields.
    fn output_sep(&self) -> String {
        match self {
            Separator::Char(c) => c.to_string(),
            Separator::Whitespace => " ".to_string(),
        }
    }
}

/// One input line reduced to its split fields and extracted join key.
struct JoinLine {
    fields: Vec<String>,
    key: String,
}

impl JoinLine {
    fn new(line: &str, separator: Separator, key_index: usize) -> Option<Self> {
        let parts = separator.split(line);
        let key = parts.get(key_index)?.to_string();
        Some(Self {
            fields: parts.into_iter().map(|s| s.to_string()).collect(),
            key,
        })
    }
}

/// A parsed `-o` field selector: (1 for file1 / 2 for file2 / 0 for key, N).
type FieldSpec = (usize, usize);

fn main() {
    // GNU spells "only unpaired" as -v1/-v2, but this crate historically uses
    // -v for --version. Translate the attached GNU forms to -u1/-u2 so both
    // behaviors are available.
    let raw: Vec<std::ffi::OsString> = std::env::args_os()
        .map(|arg| {
            if arg == "-v1" {
                std::ffi::OsString::from("-u1")
            } else if arg == "-v2" {
                std::ffi::OsString::from("-u2")
            } else {
                arg
            }
        })
        .collect();
    let args = cli::Args::parse_from(raw);

    // Fields are numbered from 1 (GNU convention); 0 would underflow below.
    if args.field1 == 0 || args.field2 == 0 {
        let bad = if args.field1 == 0 {
            args.field1
        } else {
            args.field2
        };
        eprintln!("join: invalid field number '{}'", bad);
        std::process::exit(1);
    }

    let field1 = args.field1 - 1;
    let field2 = args.field2 - 1;
    let separator = match args.delimiter {
        Some(c) => Separator::Char(c),
        None => Separator::Whitespace,
    };
    let output_sep = separator.output_sep();

    // -v1/-v2 imply -a1/-a2, but suppress matched lines entirely.
    let unpaired1 = matches!(args.unpaired, Some(1)) || matches!(args.only_unpaired, Some(1));
    let unpaired2 = matches!(args.unpaired, Some(2)) || matches!(args.only_unpaired, Some(2));
    let emit_matches = args.only_unpaired.is_none();

    let field_specs: Option<Vec<FieldSpec>> = args.output_format.as_deref().map(|spec| {
        spec.split(',')
            .map(|part| {
                let (file, number) = part.split_once('.').unwrap_or((part, "0"));
                let (file, number) = (
                    file.parse::<usize>().unwrap_or(0),
                    number.parse::<usize>().unwrap_or(0),
                );
                // GNU: `0.N` is not a field specifier (0 alone is the key),
                // and `F.0` is an invalid field number.
                if (file == 0 && part.contains('.')) || (file != 0 && number == 0) {
                    let message = if file == 0 {
                        format!("join: invalid field specifier: '{}'\n", part)
                    } else {
                        format!("join: invalid field number: '{}'\n", number)
                    };
                    eprint!("{}", message);
                    std::process::exit(1);
                }
                (file, number)
            })
            .collect()
    });
    // GNU rejects `-a`/`-u` values other than 1 or 2; use `-a1 -a2` for both.
    for value in [args.unpaired, args.only_unpaired] {
        if let Some(value) = value
            && value != 1
            && value != 2
        {
            eprintln!("join: invalid field number: '{}'", value);
            std::process::exit(1);
        }
    }

    let mut exit_code = 0i32;
    let lines1 = match read_lines(&args.file1) {
        Ok(lines) => lines,
        Err(e) => {
            eprintln!("join: {}: {}", args.file1.display(), e);
            exit_code = 1;
            Vec::new()
        }
    };
    let lines2 = match read_lines(&args.file2) {
        Ok(lines) => lines,
        Err(e) => {
            eprintln!("join: {}: {}", args.file2.display(), e);
            exit_code = 1;
            Vec::new()
        }
    };
    if exit_code != 0 {
        std::process::exit(exit_code);
    }

    // Each file must be sorted on its join field for GNU's merge algorithm.
    let rows1: Vec<JoinLine> = lines1
        .iter()
        .filter_map(|line| JoinLine::new(line, separator, field1))
        .collect();
    let rows2: Vec<JoinLine> = lines2
        .iter()
        .filter_map(|line| JoinLine::new(line, separator, field2))
        .collect();

    let mut i = 0usize;
    let mut j = 0usize;
    while i < rows1.len() && j < rows2.len() {
        match rows1[i].key.cmp(&rows2[j].key) {
            std::cmp::Ordering::Equal => {
                let key = rows1[i].key.clone();
                let start1 = i;
                while i < rows1.len() && rows1[i].key == key {
                    i += 1;
                }
                let start2 = j;
                while j < rows2.len() && rows2[j].key == key {
                    j += 1;
                }
                if emit_matches {
                    for left in &rows1[start1..i] {
                        for right in &rows2[start2..j] {
                            let line = match &field_specs {
                                Some(specs) => format_output(
                                    specs,
                                    Some(left),
                                    Some(right),
                                    &key,
                                    field1,
                                    field2,
                                    &output_sep,
                                ),
                                None => {
                                    format_default(left, right, &key, field1, field2, &output_sep)
                                }
                            };
                            println!("{}", line);
                        }
                    }
                }
            }
            std::cmp::Ordering::Less => {
                if unpaired1 {
                    emit_unpaired(&rows1[i], 1, field_specs.as_deref(), field1, &output_sep);
                }
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                if unpaired2 {
                    emit_unpaired(&rows2[j], 2, field_specs.as_deref(), field2, &output_sep);
                }
                j += 1;
            }
        }
    }
    while i < rows1.len() {
        if unpaired1 {
            emit_unpaired(&rows1[i], 1, field_specs.as_deref(), field1, &output_sep);
        }
        i += 1;
    }
    while j < rows2.len() {
        if unpaired2 {
            emit_unpaired(&rows2[j], 2, field_specs.as_deref(), field2, &output_sep);
        }
        j += 1;
    }

    std::process::exit(exit_code);
}

fn format_default(
    left: &JoinLine,
    right: &JoinLine,
    key: &str,
    key_index1: usize,
    key_index2: usize,
    sep: &str,
) -> String {
    let mut out = Vec::with_capacity(left.fields.len() + right.fields.len());
    out.push(key.to_string());
    for (idx, field) in left.fields.iter().enumerate() {
        if idx != key_index1 {
            out.push(field.clone());
        }
    }
    for (idx, field) in right.fields.iter().enumerate() {
        if idx != key_index2 {
            out.push(field.clone());
        }
    }
    out.join(sep)
}

fn format_output(
    specs: &[FieldSpec],
    left: Option<&JoinLine>,
    right: Option<&JoinLine>,
    key: &str,
    key_index1: usize,
    key_index2: usize,
    sep: &str,
) -> String {
    specs
        .iter()
        .map(|&(file, number)| {
            if file == 0 {
                if number == 0 || number == 1 {
                    key.to_string()
                } else {
                    String::new()
                }
            } else if file == 1 {
                select_field(left, number, key, key_index1)
            } else if file == 2 {
                select_field(right, number, key, key_index2)
            } else {
                String::new()
            }
        })
        .collect::<Vec<_>>()
        .join(sep)
}

fn select_field(row: Option<&JoinLine>, number: usize, key: &str, key_index: usize) -> String {
    let Some(row) = row else {
        return String::new();
    };
    if number == 0 {
        return key.to_string();
    }
    // GNU: selecting the key field prints the key even when no other field
    // exists; any other out-of-range field prints empty.
    if number - 1 == key_index {
        return key.to_string();
    }
    row.fields.get(number - 1).cloned().unwrap_or_default()
}

fn emit_unpaired(
    row: &JoinLine,
    file_number: usize,
    specs: Option<&[FieldSpec]>,
    key_index: usize,
    sep: &str,
) {
    let line = match specs {
        Some(specs) => format_output(
            specs,
            (file_number == 1).then_some(row),
            (file_number == 2).then_some(row),
            &row.key,
            key_index,
            key_index,
            sep,
        ),
        None => {
            let mut out = vec![row.key.clone()];
            for (idx, field) in row.fields.iter().enumerate() {
                if idx != key_index {
                    out.push(field.clone());
                }
            }
            out.join(sep)
        }
    };
    println!("{}", line);
}

fn read_lines(path: &Path) -> Result<Vec<String>, std::io::Error> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let mut lines = Vec::new();
    for line in reader.lines() {
        lines.push(line?);
    }
    Ok(lines)
}
