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
    let mode = detect_last_mode();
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
        match first_disorder(&lines, key, separator, &args, mode).map(|i| i + 1) {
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
        lines.sort_by(|a, b| compare_lines(&a.raw, &b.raw, key, separator, &args, mode));

        if args.unique {
            // Deduplicate after sorting: two lines are duplicates when their
            // sort keys compare equal (with -k the key, not the whole line,
            // decides).
            lines.dedup_by(|a, b| {
                compare_keys(&a.raw, &b.raw, key, separator, &args, mode) == Ordering::Equal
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

/// Which comparison mode is active once GNU's "last mode flag wins" rule is
/// applied. Clap only records presence, so argv order comes from `args_os()`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SortMode {
    #[default]
    Lexicographic,
    Numeric,
    General,
    Human,
    Month,
}

/// GNU lets the last of -n/-g/-h/-M on the command line decide the comparison
/// mode (e.g. `sort -M -n` sorts numerically, not by month). Scan argv rather
/// than the parsed flags, which lose their relative order.
fn detect_last_mode() -> SortMode {
    let mut mode = SortMode::Lexicographic;
    let mut long_mode = false;
    for arg in std::env::args_os() {
        let text = arg.to_string_lossy();
        if long_mode {
            long_mode = false;
            mode = match text.as_ref() {
                "numeric-sort" => SortMode::Numeric,
                "general-numeric-sort" => SortMode::General,
                "human-numeric-sort" => SortMode::Human,
                "month-sort" => SortMode::Month,
                _ => mode,
            };
            continue;
        }
        if text == "--" {
            break;
        }
        if let Some(value) = text.strip_prefix("--") {
            match value {
                "numeric-sort" => mode = SortMode::Numeric,
                "general-numeric-sort" => mode = SortMode::General,
                "human-numeric-sort" => mode = SortMode::Human,
                "month-sort" => mode = SortMode::Month,
                // GNU also accepts abbreviated long options such as --num.
                _ if "numeric-sort".starts_with(value) && !value.is_empty() => {
                    mode = SortMode::Numeric
                }
                _ if "general-numeric-sort".starts_with(value) && !value.is_empty() => {
                    mode = SortMode::General
                }
                _ if "human-numeric-sort".starts_with(value) && !value.is_empty() => {
                    mode = SortMode::Human
                }
                _ if "month-sort".starts_with(value) && !value.is_empty() => mode = SortMode::Month,
                _ => {}
            }
            continue;
        }
        // Short options may be bundled (-rnM); the last mode letter in the
        // bundle wins, but `-k` takes the next argument rather than letters.
        if let Some(short) = text.strip_prefix('-') {
            if short.is_empty() {
                continue;
            }
            let mut chars = short.chars().peekable();
            while let Some(c) = chars.next() {
                mode = match c {
                    'n' => SortMode::Numeric,
                    'g' => SortMode::General,
                    'h' => SortMode::Human,
                    'M' => SortMode::Month,
                    'k' | 't' | 'o' => {
                        chars.next();
                        mode
                    }
                    _ => mode,
                };
            }
        }
    }
    mode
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

/// GNU `-k F1.C1[,F2.C2]` key: fields are 1-indexed; the key spans field F1
/// through field F2 (inclusive), or through end of line when F2 is omitted.
/// Character offsets C1/C2 are 1-indexed within the field (after the
/// separator); a zero offset means "start/end of field". Per-key modifiers
/// (`-k2n`, `-k2nr`, `-k2,3f`) overlay the global flags. The M/R/V modifiers
/// stay unsupported.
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
    /// 1-indexed character offset within the start field (0 = field start).
    start_char: usize,
    /// 1-indexed character offset within the end field (0 = field end).
    end_char: usize,
    mods: KeyMods,
    /// `-k2,1` style: end before start, GNU keeps an empty key.
    empty_key: bool,
}

fn parse_key_spec(spec: &str) -> KeySpec {
    /// `2.3n` -> (2, 3, mods); letters after the optional `.C` are the
    /// modifiers. An empty or non-numeric field count gets GNU's two-part
    /// wording.
    fn parse_part(part: &str, spec: &str, after_comma: bool) -> (usize, usize, KeyMods) {
        let digits = part.len() - part.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (num_str, rest) = part.split_at(digits);
        let num: usize = num_str.parse().unwrap_or_else(|_| {
            // GNU: "invalid number at field start: invalid count at start
            // of ‘f’" (after a comma: "invalid number after ','").
            let first = rest.chars().next().unwrap_or('\u{0}');
            let where_ = if after_comma {
                "invalid number after ','"
            } else {
                "invalid number at field start"
            };
            eprintln!("sort: {}: invalid count at start of ‘{}’", where_, first);
            std::process::exit(2);
        });
        // Optional 1-indexed character offset within the field.
        let (char_offset, flags) = if let Some(tail) = rest.strip_prefix('.') {
            let cdigits = tail.len() - tail.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let (c_str, flags) = tail.split_at(cdigits);
            let c: usize = c_str.parse().unwrap_or_else(|_| {
                eprintln!(
                    "sort: stray character in field spec: invalid field specification ‘{}’",
                    spec
                );
                std::process::exit(2);
            });
            (c, flags)
        } else {
            (0, rest)
        };
        let mut mods = KeyMods::default();
        for c in flags.chars() {
            match c {
                'n' => mods.numeric = true,
                'g' => mods.general = true,
                'h' => mods.human = true,
                'f' => mods.fold = true,
                'b' => mods.blanks = true,
                'r' => mods.reverse = true,
                // The M/R/V modifiers are not supported; GNU: "stray
                // character in field spec: invalid field specification ‘…’".
                _ => {
                    eprintln!(
                        "sort: stray character in field spec: invalid field specification ‘{}’",
                        spec
                    );
                    std::process::exit(2);
                }
            }
        }
        (num, char_offset, mods)
    }

    let (start_str, end_str) = match spec.split_once(',') {
        Some((s, e)) => (s, Some(e)),
        None => (spec, None),
    };
    let (start, start_char, mut mods) = parse_part(start_str.trim(), spec, false);
    let (end, end_char) = match end_str {
        Some(e) => {
            let (num, char_offset, end_mods) = parse_part(e.trim(), spec, true);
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
            (Some(num), char_offset)
        }
        None => (None, 0),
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
        start_char,
        end_char,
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
/// the selected fields and optional character offsets. Fields beyond the end
/// of the line are empty, and an end field beyond the line extends the key to
/// the end of the line. `-b` trims blanks at the start of the key—explicit or
/// default whole-line—before character offsets are applied. (GNU attaches a
/// global `-b` to the default whole-line key when no `-k` is given.)
fn extract_key(line: &[u8], key: Option<KeySpec>, separator: Option<char>, blanks: bool) -> &[u8] {
    let Some(spec) = key else {
        return if blanks {
            trim_leading_blanks(line)
        } else {
            line
        };
    };
    if spec.empty_key {
        return b"";
    }
    let spans = field_spans(line, separator);
    if spec.start > spans.len() {
        return b"";
    }
    let field_start = spans[spec.start - 1].0;
    let field_end = match spec.end {
        Some(m) if m - 1 < spans.len() => spans[m - 1].1,
        _ => line.len(),
    };
    let mut start = field_start;
    let mut end = field_end;
    if blanks {
        start += line[start..end]
            .iter()
            .position(|b| *b != b' ' && *b != b'\t')
            .unwrap_or(end - start);
    }
    // A 1-indexed character offset C starts after C-1 bytes of the field.
    if spec.start_char > 0 {
        start += (spec.start_char - 1).min(end - start);
    }
    if spec.end_char > 0 {
        // The end offset is inclusive: -k2.2,2.3 covers characters 2 and 3.
        end = start
            .min(end)
            .saturating_add(spec.end_char.min(end - start));
    }
    if start > end {
        return b"";
    }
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
    mode: SortMode,
) -> Ordering {
    let mods = key.map(|k| k.mods).unwrap_or_default();
    let fold = args.ignore_case || mods.fold;
    let blanks = args.ignore_blanks || mods.blanks;
    let ka = extract_key(a, key, separator, blanks);
    let kb = extract_key(b, key, separator, blanks);
    // Per-key modifiers are applied first; global mode flags override them
    // only when no mode was selected globally (GNU: last global flag wins).
    let numeric = mode == SortMode::Numeric || mods.numeric;
    let general = mode == SortMode::General || mods.general;
    let human = mode == SortMode::Human || mods.human;
    let ord = if mode == SortMode::Month {
        month_number(ka).cmp(&month_number(kb))
    } else if numeric {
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

/// GNU `-M`: the leading (after optional blanks) three-letter English month
/// abbreviation, case-insensitive, mapped to 1..=12. Unrecognized text maps
/// to 0, so it sorts before January.
fn month_number(key: &[u8]) -> u8 {
    let text = trim_leading_blanks(key);
    if text.len() < 3 {
        return 0;
    }
    let abbrev = &text[..3];
    const MONTHS: [&[u8; 3]; 12] = [
        b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov",
        b"Dec",
    ];
    for (i, month) in MONTHS.iter().enumerate() {
        if abbrev.eq_ignore_ascii_case(*month) {
            return i as u8 + 1;
        }
    }
    0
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
    mode: SortMode,
) -> Ordering {
    let ord = compare_keys(a, b, key, separator, args, mode);
    if ord == Ordering::Equal && !args.unique {
        // -s disables the last-resort whole-line comparison; Rust's stable
        // sort preserves input order for equal keys.
        if !args.stable {
            // GNU's last-resort whole-line comparison always uses raw
            // bytes: a global -b (or -f) changes the sort keys, never this
            // tie-break.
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
    mode: SortMode,
) -> Option<usize> {
    lines.windows(2).position(|w| {
        let cmp = compare_lines(&w[0].raw, &w[1].raw, key, separator, args, mode);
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
