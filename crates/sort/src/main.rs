mod cli;

use clap::Parser;
use ruxcmd_core::lines::ByteLines;
use std::cmp::Ordering;
use std::fs;
use std::io::{BufRead, BufReader, Write};

fn main() {
    let args = cli::Args::parse();
    let record_separator = if args.zero_terminated { 0 } else { b'\n' };

    check_numeric_exclusivity(&args);
    let separator = parse_separator(&args);
    let key = args.key.as_deref().map(parse_key_spec);

    let mut lines: Vec<Line> = Vec::new();
    // GNU sort exits 2 when an operand cannot be read, while still
    // processing and printing the remaining input.
    let mut failures = 0usize;

    if args.files.is_empty() {
        let stdin = std::io::stdin();
        if !read_lines(stdin.lock(), &mut lines, record_separator, 0) {
            failures += 1;
        }
    } else {
        for (operand, file) in args.files.iter().enumerate() {
            // `-` means standard input, like GNU sort.
            if file.as_os_str() == "-" {
                let stdin = std::io::stdin();
                if !read_lines(stdin.lock(), &mut lines, record_separator, operand) {
                    failures += 1;
                }
                continue;
            }
            let file_name = file.display().to_string();
            match fs::File::open(file) {
                Ok(f) => {
                    if !read_lines(BufReader::new(f), &mut lines, record_separator, operand) {
                        failures += 1;
                    }
                }
                Err(e) => {
                    // GNU: -c reports "open failed", other modes "cannot read".
                    if args.check || args.check_silent {
                        eprintln!("sort: open failed: {}: {}", file_name, c_error_message(&e));
                    } else {
                        eprintln!("sort: cannot read: {}: {}", file_name, c_error_message(&e));
                    }
                    failures += 1;
                }
            }
        }
    }

    if args.check || args.check_silent {
        // GNU: -c/-C accept exactly one operand.
        if args.files.len() > 1 {
            eprintln!(
                "sort: extra operand '{}' not allowed with -{}",
                args.files[1].display(),
                if args.check { "c" } else { "C" }
            );
            std::process::exit(2);
        }
        match first_disorder(&lines, key, separator, &args).map(|i| i + 1) {
            Some(index) => {
                if !args.check_silent {
                    let operand = if args.files.is_empty() {
                        "-".to_string()
                    } else {
                        args.files[lines[index].file_index].display().to_string()
                    };
                    eprintln!(
                        "sort: {}:{}: disorder: {}",
                        operand,
                        lines[index].line_no,
                        String::from_utf8_lossy(&lines[index].raw)
                    );
                }
                std::process::exit(1);
            }
            None => {
                if failures > 0 {
                    std::process::exit(2);
                }
                return;
            }
        }
    } else {
        lines.sort_by(|a, b| compare_lines(&a.raw, &b.raw, key, separator, &args));

        if args.unique {
            // Deduplicate after sorting: two lines are duplicates when their
            // sort keys compare equal (with -k the key, not the whole line,
            // decides).
            lines.dedup_by(|a, b| {
                compare_keys(&a.raw, &b.raw, key, separator, &args) == Ordering::Equal
            });
        }

        if args.reverse {
            lines.reverse();
        }

        let mut stdout = std::io::stdout().lock();
        for line in &lines {
            // Echo the original bytes and rebuild the selected terminator.
            let _ = stdout.write_all(&line.raw);
            let _ = stdout.write_all(&[record_separator]);
        }
        let _ = stdout.flush();
    }

    if failures > 0 {
        std::process::exit(2);
    }
}

/// One input record, with its original bytes and no record terminator.
struct Line {
    raw: Vec<u8>,
    /// Origin for `-c` diagnostics: operand index and line number within it.
    file_index: usize,
    line_no: u64,
}

impl Line {
    fn new(raw: Vec<u8>, file_index: usize, line_no: u64) -> Self {
        Line {
            raw,
            file_index,
            line_no,
        }
    }
}

/// Read raw records. LF mode retains historical CRLF stripping; NUL mode
/// removes only the NUL. A read error fails rather than truncating silently.
/// `file_index` tags every record with its operand for `-c` diagnostics.
fn read_lines<R: BufRead>(
    reader: R,
    lines: &mut Vec<Line>,
    separator: u8,
    file_index: usize,
) -> bool {
    let mut line_no = 0u64;
    for line in ByteLines::with_separator(reader, separator) {
        match line {
            Ok(raw) => {
                line_no += 1;
                lines.push(Line::new(raw, file_index, line_no));
            }
            Err(e) => {
                eprintln!("sort: read error: {}", e);
                return false;
            }
        }
    }
    true
}

/// GNU rejects combining the numeric comparison families; the message names
/// the two conflicting options in a fixed order (-g, -h, -n).
fn check_numeric_exclusivity(args: &cli::Args) {
    let flags: [(&str, bool); 3] = [
        ("-g", args.general_numeric),
        ("-h", args.human_numeric),
        ("-n", args.numeric),
    ];
    for i in 0..flags.len() {
        for j in i + 1..flags.len() {
            if flags[i].1 && flags[j].1 {
                eprintln!(
                    "sort: options '{}{}' are incompatible",
                    flags[i].0,
                    &flags[j].0[1..]
                );
                std::process::exit(2);
            }
        }
    }
}

/// `-t` accepts exactly one character; anything else is a usage error (exit 1).
fn parse_separator(args: &cli::Args) -> Option<char> {
    let spec = args.delimiter.as_deref()?;
    let mut chars = spec.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        (None, _) => {
            eprintln!("sort: empty field separator");
            std::process::exit(1);
        }
        _ => {
            eprintln!("sort: multi-character field separator '{}'", spec);
            std::process::exit(1);
        }
    }
}

/// GNU `-k F1[,F2]` key: fields are 1-indexed; the key spans field F1
/// through field F2 (inclusive), or through end of line when F2 is omitted.
/// Per-key modifiers (`-k2n`, `-k2nr`, `-k2,3f`) overlay the global flags.
/// Field-character offsets (`-k2.3`) and the M/R/V modifiers stay
/// unsupported.
#[derive(Debug, Clone, Copy, Default)]
struct KeyMods {
    numeric: bool,
    general: bool,
    human: bool,
    fold: bool,
    blanks: bool,
    reverse: bool,
}

#[derive(Debug, Clone, Copy)]
struct KeySpec {
    start: usize,
    end: Option<usize>,
    mods: KeyMods,
    /// `-k2,1` style: end before start, GNU keeps an empty key.
    empty_key: bool,
}

fn parse_key_spec(spec: &str) -> KeySpec {
    /// `2n` -> (2, mods); letters after the number are the modifiers. An
    /// empty or non-numeric count gets GNU's two-part wording.
    fn parse_part(part: &str, spec: &str, after_comma: bool) -> (usize, KeyMods) {
        let digits = part.len() - part.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (num_str, flags) = part.split_at(digits);
        let num: usize = num_str.parse().unwrap_or_else(|_| {
            // GNU: "invalid number at field start: invalid count at start
            // of ‘f’" (after a comma: "invalid number after ','").
            let first = flags.chars().next().unwrap_or('\u{0}');
            let where_ = if after_comma {
                "invalid number after ','"
            } else {
                "invalid number at field start"
            };
            eprintln!("sort: {}: invalid count at start of ‘{}’", where_, first);
            std::process::exit(2);
        });
        let mut mods = KeyMods::default();
        for c in flags.chars() {
            match c {
                'n' => mods.numeric = true,
                'g' => mods.general = true,
                'h' => mods.human = true,
                'f' => mods.fold = true,
                'b' => mods.blanks = true,
                'r' => mods.reverse = true,
                // .char offsets and the M/R/V modifiers are not supported;
                // GNU: "stray character in field spec: invalid field
                // specification ‘…’".
                _ => {
                    eprintln!(
                        "sort: stray character in field spec: invalid field specification ‘{}’",
                        spec
                    );
                    std::process::exit(2);
                }
            }
        }
        (num, mods)
    }

    let (start_str, end_str) = match spec.split_once(',') {
        Some((s, e)) => (s, Some(e)),
        None => (spec, None),
    };
    let (start, mut mods) = parse_part(start_str.trim(), spec, false);
    let end = match end_str {
        Some(e) => {
            let (num, end_mods) = parse_part(e.trim(), spec, true);
            // GNU: modifiers on the end field apply to the whole key.
            if end_mods.numeric {
                mods.numeric = true;
            }
            if end_mods.general {
                mods.general = true;
            }
            if end_mods.human {
                mods.human = true;
            }
            if end_mods.fold {
                mods.fold = true;
            }
            if end_mods.blanks {
                mods.blanks = true;
            }
            if end_mods.reverse {
                mods.reverse = true;
            }
            Some(num)
        }
        None => None,
    };
    if start == 0 || end == Some(0) {
        eprintln!(
            "sort: field number is zero: invalid field specification ‘{}’",
            spec
        );
        std::process::exit(2);
    }
    // GNU: an end before the start yields an empty key (lines compare equal
    // until the last-resort comparison).
    let empty_key = end.is_some_and(|e| e < start);
    KeySpec {
        start,
        end,
        mods,
        empty_key,
    }
}

/// Byte spans (start, end) of the fields in `line`.
///
/// With a separator: fields are the runs between separator occurrences, and
/// a leading separator creates an empty first field (GNU `-t` semantics).
///
/// Without a separator: fields are the whitespace-separated tokens, and the
/// run of blanks preceding a token is part of that field (GNU behavior),
/// so a field's span starts at the first blank of the preceding run.
fn field_spans(line: &[u8], separator: Option<char>) -> Vec<(usize, usize)> {
    match separator {
        Some(sep) => {
            let mut spans = Vec::new();
            let mut start = 0;
            let mut encoded = [0; 4];
            let sep = sep.encode_utf8(&mut encoded).as_bytes();
            let mut idx = 0;
            while idx + sep.len() <= line.len() {
                if &line[idx..idx + sep.len()] == sep {
                    spans.push((start, idx));
                    idx += sep.len();
                    start = idx;
                } else {
                    idx += 1;
                }
            }
            spans.push((start, line.len()));
            spans
        }
        None => {
            let mut spans = Vec::new();
            let bytes = line;
            let mut i = 0;
            while i < bytes.len() {
                let run_start = i;
                while i < bytes.len() && is_blank(bytes[i]) {
                    i += 1;
                }
                if i == bytes.len() {
                    break;
                }
                while i < bytes.len() && !is_blank(bytes[i]) {
                    i += 1;
                }
                spans.push((run_start, i));
            }
            spans
        }
    }
}

/// GNU reports file errors through strerror text; the localized Windows
/// message would diverge byte-for-byte, so the common codes map to the
/// C library wording.
fn c_error_message(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
        std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
        _ => e.to_string(),
    }
}

fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n'
}

/// The comparison key for `line`: the whole line, or the substring spanning
/// the selected fields. Fields beyond the end of the line are empty, and an
/// end field beyond the line extends the key to the end of the line.
fn extract_key(line: &[u8], key: Option<KeySpec>, separator: Option<char>) -> &[u8] {
    let Some(spec) = key else {
        return line;
    };
    if spec.empty_key {
        return b"";
    }
    let spans = field_spans(line, separator);
    if spec.start > spans.len() {
        return b"";
    }
    let start = spans[spec.start - 1].0;
    let end = match spec.end {
        Some(m) if m - 1 < spans.len() => spans[m - 1].1,
        _ => line.len(),
    };
    &line[start..end]
}

fn fold_key(bytes: &[u8]) -> Vec<u8> {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_lowercase().into_bytes(),
        Err(_) => bytes.iter().map(u8::to_ascii_lowercase).collect(),
    }
}
/// Primary comparison: only the sort keys decide (used for `-u` equality).
/// Per-key modifiers overlay the global flags (GNU semantics).
fn compare_keys(
    a: &[u8],
    b: &[u8],
    key: Option<KeySpec>,
    separator: Option<char>,
    args: &cli::Args,
) -> Ordering {
    let mods = key.map(|k| k.mods).unwrap_or_default();
    let numeric = args.numeric || mods.numeric;
    let general = args.general_numeric || mods.general;
    let human = args.human_numeric || mods.human;
    let fold = args.ignore_case || mods.fold;
    let blanks = args.ignore_blanks || mods.blanks;
    let ka = extract_key(a, key, separator);
    let kb = extract_key(b, key, separator);
    let (ka, kb) = if blanks {
        (trim_leading_blanks(ka), trim_leading_blanks(kb))
    } else {
        (ka, kb)
    };
    let ord = if numeric {
        leading_number(&String::from_utf8_lossy(ka))
            .partial_cmp(&leading_number(&String::from_utf8_lossy(kb)))
            .unwrap_or(Ordering::Equal)
    } else if general {
        general_number(&String::from_utf8_lossy(ka))
            .partial_cmp(&general_number(&String::from_utf8_lossy(kb)))
            .unwrap_or(Ordering::Equal)
    } else if human {
        human_number(&String::from_utf8_lossy(ka))
            .partial_cmp(&human_number(&String::from_utf8_lossy(kb)))
            .unwrap_or(Ordering::Equal)
    } else if fold {
        fold_key(ka).cmp(&fold_key(kb))
    } else {
        ka.cmp(kb)
    };
    if mods.reverse { ord.reverse() } else { ord }
}

/// Full floating-point value of `s` (leading blanks skip, scientific
/// notation accepted); strings without a number are 0, like GNU -g.
fn general_number(s: &str) -> f64 {
    let text = s.trim_start_matches([' ', '\t', '\n']);
    text.parse::<f64>().unwrap_or(0.0)
}

/// Full comparison used for ordering (sort and `-c`): falls back to a
/// whole-line byte comparison when keys tie, unless `-u` (GNU last-resort
/// comparison, disabled by -u/-s).
fn compare_lines(
    a: &[u8],
    b: &[u8],
    key: Option<KeySpec>,
    separator: Option<char>,
    args: &cli::Args,
) -> Ordering {
    let ord = compare_keys(a, b, key, separator, args);
    if ord == Ordering::Equal && !args.unique {
        // -s disables the last-resort whole-line comparison; Rust's stable
        // sort preserves input order for equal keys.
        if !args.stable {
            if args.ignore_blanks {
                let (a_trim, b_trim) = (trim_leading_blanks(a), trim_leading_blanks(b));
                return a_trim.cmp(b_trim);
            }
            return a.cmp(b);
        }
    }
    ord
}

/// Strips leading spaces and tabs, like GNU sort -b.
fn trim_leading_blanks(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| *b != b' ' && *b != 9)
        .unwrap_or(bytes.len());
    &bytes[start..]
}

/// Index of the first line that breaks the (possibly reverse) order, like
/// GNU `sort -c` reports; `None` when the input is ordered.
fn first_disorder(
    lines: &[Line],
    key: Option<KeySpec>,
    separator: Option<char>,
    args: &cli::Args,
) -> Option<usize> {
    lines.windows(2).position(|w| {
        let cmp = compare_lines(&w[0].raw, &w[1].raw, key, separator, args);
        if args.reverse {
            // Reverse-sorted means non-increasing.
            cmp == Ordering::Less
        } else {
            cmp == Ordering::Greater
        }
    })
}

/// The leading number of `s` (optional +/- sign, digits, optional decimal
/// fraction) as used by GNU `-n`. Strings without a leading number are 0.
fn leading_number(s: &str) -> f64 {
    scan_leading_number(s.trim_start_matches([' ', '\t', '\n'])).0
}

/// Scans the leading number in `s`; returns its value and the byte offset
/// just past it, or (0.0, 0) when `s` does not start with a number.
fn scan_leading_number(s: &str) -> (f64, usize) {
    let bytes = s.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if i < bytes.len() && bytes[i] == b'.' {
        let frac_start = i + 1;
        let mut j = frac_start;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        frac_digits = j - frac_start;
        if frac_digits > 0 {
            i = j;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return (0.0, 0);
    }
    (s[..i].parse::<f64>().unwrap_or(0.0), i)
}

/// Human-readable number as used by GNU `-h`: a leading number followed by
/// an optional K/M/G/T/P/E/Z/Y suffix, 1024-based. Strings without a
/// leading number are 0.
fn human_number(s: &str) -> f64 {
    let trimmed = s.trim_start_matches([' ', '\t', '\n']);
    let (value, end) = scan_leading_number(trimmed);
    if end == 0 {
        return 0.0;
    }
    let rest = trimmed[end..].trim_start_matches([' ', '\t']);
    let multiplier = match rest.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('k') => 1024.0,
        Some('m') => 1024f64.powi(2),
        Some('g') => 1024f64.powi(3),
        Some('t') => 1024f64.powi(4),
        Some('p') => 1024f64.powi(5),
        Some('e') => 1024f64.powi(6),
        Some('z') => 1024f64.powi(7),
        Some('y') => 1024f64.powi(8),
        _ => 1.0,
    };
    value * multiplier
}
