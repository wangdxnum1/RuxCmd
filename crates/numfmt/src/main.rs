mod cli;

use clap::Parser;
use cli::{From, Round, To};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::process::ExitCode;

const SI_SUFFIXES: [char; 8] = [' ', 'K', 'M', 'G', 'T', 'P', 'E', 'Z'];
const IEC_SUFFIXES: [char; 8] = SI_SUFFIXES;

fn main() -> ExitCode {
    let args = cli::Args::parse();

    if args.version {
        println!("numfmt 0.1.0");
        return ExitCode::SUCCESS;
    }

    let suffix = args.suffix_opt.clone().unwrap_or_default();
    let is_file = !args.rest.is_empty() && std::path::Path::new(&args.rest[0]).exists();
    let delimiter = args.delimiter.clone();
    let mut exit_code = ExitCode::SUCCESS;

    let process = |line: &str, is_header: bool| -> Result<(), ()> {
        let mut out = std::io::stdout().lock();
        if is_header {
            let _ = writeln!(out, "{line}");
            return Ok(());
        }
        let (pieces, separators) = split_fields(line, delimiter.as_deref());
        let fidx = args.field.saturating_sub(1);
        if fidx >= pieces.len() {
            let _ = writeln!(out, "{line}");
            return Ok(());
        }
        // Rebuild with the selected separator behavior. On conversion
        // failure, keep only the fields and separators before the bad field.
        let mut joined = String::new();
        for (i, piece) in pieces.iter().enumerate() {
            if i > 0 {
                joined.push_str(separators[i - 1]);
            }
            if i != fidx {
                joined.push_str(piece);
                continue;
            }
            let token = piece.trim();
            let Some(value) = parse_numeric(token, args.from, args.from_unit, &suffix) else {
                let _ = write!(out, "{joined}");
                let _ = out.flush();
                eprintln!("numfmt: invalid number: '{token}'");
                return Err(());
            };
            let formatted = format_numeric(
                value,
                args.to,
                args.to_unit,
                args.round,
                &suffix,
                args.grouping,
            );
            joined.push_str(&apply_padding(&formatted, args.padding));
        }
        let _ = writeln!(out, "{joined}");
        Ok(())
    };

    if args.rest.is_empty() || !is_file {
        let numbers: Vec<String> = args.rest.clone();
        if numbers.is_empty() {
            let stdin = std::io::stdin();
            for (i, line) in BufReader::new(stdin.lock()).lines().enumerate() {
                match line {
                    Ok(l) => {
                        if process(&l, i < args.header).is_err() {
                            return ExitCode::from(2);
                        }
                    }
                    Err(e) => {
                        eprintln!("numfmt: stdin: {}", e);
                        exit_code = ExitCode::FAILURE;
                    }
                }
            }
        } else {
            for (i, n) in numbers.iter().enumerate() {
                if process(n, i < args.header).is_err() {
                    return ExitCode::from(2);
                }
            }
        }
    } else {
        let fname = &args.rest[0];
        match File::open(fname) {
            Ok(f) => {
                for (i, line) in BufReader::new(f).lines().enumerate() {
                    match line {
                        Ok(l) => {
                            if process(&l, i < args.header).is_err() {
                                return ExitCode::from(2);
                            }
                        }
                        Err(e) => {
                            eprintln!("numfmt: {}: {}", fname, e);
                            exit_code = ExitCode::FAILURE;
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("numfmt: {}: {}", fname, e);
                exit_code = ExitCode::FAILURE;
            }
        }
    }

    exit_code
}

/// Split a line into fields plus the separator text between them.
///
/// Without an explicit delimiter (GNU default) fields are whitespace runs
/// and consecutive separators fold into a single space on output. With an
/// explicit `-d` the delimiter is literal: empty fields are kept and the
/// original separator characters are preserved.
fn split_fields<'a>(line: &'a str, delim: Option<&str>) -> (Vec<&'a str>, Vec<&'a str>) {
    let chars: Vec<char> = line.chars().collect();
    match delim {
        None => {
            let ws: Vec<char> = vec![' ', '\t'];
            let mut fields = Vec::new();
            let mut start: Option<usize> = None;
            for (i, c) in chars.iter().enumerate() {
                if ws.contains(c) {
                    if let Some(s) = start.take() {
                        fields.push(slice_from_chars(line, &chars, s, i));
                    }
                } else if start.is_none() {
                    start = Some(i);
                }
            }
            if let Some(s) = start {
                fields.push(slice_from_chars(line, &chars, s, chars.len()));
            }
            let separators = vec![" "; fields.len().saturating_sub(1)];
            (fields, separators)
        }
        Some(_) => {
            let ds: Vec<char> = delim.unwrap_or(" \t").chars().collect();
            if chars.is_empty() {
                return (Vec::new(), Vec::new());
            }
            let mut fields = Vec::new();
            let mut separators = Vec::new();
            let mut field_start = 0usize;
            let mut i = 0usize;
            while i < chars.len() {
                if ds.contains(&chars[i]) {
                    // Literal delimiter: no folding — each separator
                    // character delimits an (possibly empty) field.
                    fields.push(slice_from_chars(line, &chars, field_start, i));
                    separators.push(slice_from_chars(line, &chars, i, i + 1));
                    i += 1;
                    field_start = i;
                } else {
                    i += 1;
                }
            }
            fields.push(slice_from_chars(line, &chars, field_start, chars.len()));
            (fields, separators)
        }
    }
}

fn slice_from_chars<'a>(src: &'a str, chars: &[char], s: usize, e: usize) -> &'a str {
    let byte_s = chars[..s].iter().map(|c| c.len_utf8()).sum::<usize>();
    let byte_e = chars[s..e.min(chars.len())]
        .iter()
        .map(|c| c.len_utf8())
        .sum::<usize>()
        + byte_s;
    &src[byte_s..byte_e.min(src.len())]
}

struct ParsedNumber {
    value: f64,
    decimals: usize,
}

fn parse_numeric(s: &str, from: From, from_unit: f64, suffix: &str) -> Option<ParsedNumber> {
    let s = s.strip_suffix(suffix).unwrap_or(s);
    let (mult, rest) = match from {
        From::None => (1.0, s),
        // GNU auto semantics: "1K" = 1000 but "1Ki" = 1024 — only a trailing
        // 'i' selects the binary base.
        From::Auto => {
            let binary = s.ends_with('i') || s.ends_with('I');
            parse_suffix(s, binary)
        }
        From::Si => parse_suffix(s, false),
        From::Iec => parse_suffix(s, true),
        From::IecI => parse_suffix(s, true),
    };
    let v: f64 = rest.parse().ok()?;
    let decimals = if rest.len() == s.len() {
        let mantissa = rest.split(['e', 'E']).next().unwrap_or(rest);
        mantissa
            .split_once('.')
            .map_or(0, |(_, digits)| digits.len())
    } else {
        0
    };
    Some(ParsedNumber {
        value: v * mult * from_unit,
        decimals,
    })
}

fn parse_suffix(s: &str, binary: bool) -> (f64, &str) {
    let base: f64 = if binary { 1024.0 } else { 1000.0 };
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    if n == 0 {
        return (1.0, s);
    }
    let last = chars[n - 1];
    if last.is_ascii_digit() || last == '.' || last == '-' {
        return (1.0, s);
    }
    let (suffix_char, skip) = if (last == 'i' || last == 'I') && n >= 2 {
        (chars[n - 2].to_ascii_uppercase(), 2usize)
    } else {
        (last.to_ascii_uppercase(), 1usize)
    };
    let i = match suffix_char {
        'K' => 1,
        'M' => 2,
        'G' => 3,
        'T' => 4,
        'P' => 5,
        'E' => 6,
        'Z' => 7,
        _ => return (1.0, s),
    };
    let byte_end: usize = chars[..n - skip].iter().map(|c| c.len_utf8()).sum();
    (base.powi(i), &s[..byte_end])
}

fn format_numeric(
    number: ParsedNumber,
    to: To,
    to_unit: f64,
    rnd: Round,
    suffix: &str,
    grouping: bool,
) -> String {
    let value = number.value / to_unit;
    let base: f64 = match to {
        To::Si => 1000.0,
        To::Iec | To::IecI => 1024.0,
        To::Auto => {
            if value >= 1024.0 {
                1024.0
            } else {
                1000.0
            }
        }
        To::None => {
            let decimals = number.decimals;
            let factor = 10f64.powi(decimals.min(309) as i32);
            let scaled = value * factor;
            // Do not move a value already on the requested decimal grid
            // (e.g. 0.58) by one unit because multiplication rounded it.
            // If scaling overflows, format the original finite value.
            let rounded = if !scaled.is_finite() || scaled.round() / factor == value {
                value
            } else {
                apply_round(scaled, rnd) / factor
            };
            return format_plain(rounded, grouping, decimals, suffix);
        }
    };
    let mut idx = 0usize;
    let mut n = value;
    while idx + 1 < SI_SUFFIXES.len() && n.abs() >= base - 1e-9 {
        n /= base;
        idx += 1;
    }
    let s = if idx == 0 {
        String::new()
    } else {
        let ch = if matches!(to, To::Si) {
            SI_SUFFIXES[idx]
        } else {
            IEC_SUFFIXES[idx]
        };
        let ieci = if matches!(to, To::IecI) { "i" } else { "" };
        format!("{}{}", ch, ieci)
    };
    let precision = if idx == 0 { 0 } else { 1 };
    let factor = if idx == 0 { 1.0 } else { 10.0 };
    let rounded = apply_round(n * factor, rnd) / factor;
    let num_str = format_plain(rounded, grouping, precision, "");
    format!("{}{}{}", num_str, s, suffix)
}

fn format_plain(rounded: f64, grouping: bool, decimals: usize, suffix: &str) -> String {
    let mut out = format!("{rounded:.decimals$}");
    if grouping {
        out = add_grouping(&out);
    }
    out.push_str(suffix);
    out
}

fn apply_round(scaled: f64, r: Round) -> f64 {
    match r {
        Round::Up => scaled.ceil(),
        Round::Down => scaled.floor(),
        Round::FromZero => {
            if scaled >= 0.0 {
                scaled.ceil()
            } else {
                scaled.floor()
            }
        }
        Round::TowardsZero => scaled.trunc(),
        Round::Nearest => scaled.round(),
    }
}

fn add_grouping(s: &str) -> String {
    let neg = s.starts_with('-');
    let body = if neg { &s[1..] } else { s };
    let dot_idx = body.find('.').unwrap_or(body.len());
    let intp = &body[..dot_idx];
    let mut chars: Vec<char> = intp.chars().collect();
    chars.reverse();
    let mut out: Vec<char> = Vec::new();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(*c);
    }
    out.reverse();
    let mut result: String = out.into_iter().collect();
    if dot_idx < body.len() {
        result.push_str(&body[dot_idx..]);
    }
    if neg {
        result.insert(0, '-');
    }
    result
}

fn apply_padding(s: &str, padding: isize) -> String {
    if padding == 0 {
        return s.to_string();
    }
    let n = padding.unsigned_abs();
    if s.len() >= n {
        return s.to_string();
    }
    let pad = " ".repeat(n - s.len());
    if padding > 0 {
        format!("{pad}{s}")
    } else {
        format!("{s}{pad}")
    }
}
