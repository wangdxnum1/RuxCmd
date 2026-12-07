mod cli;

use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::process::ExitCode;

/// GNU exit status for usage, unreadable input and unsorted input.
const EXIT_FAILURE: i32 = 1;

/// How input lines are split into fields (GNU `xfields`).
#[derive(Clone, Copy)]
enum FieldSplit {
    /// Runs of non-blank characters separated by blanks, leading blanks skipped.
    Whitespace,
    /// Every occurrence of the character separates two fields, empty ones included.
    Char(u8),
    /// `-t ''`: the whole line is one field.
    WholeLine,
}

/// Whether the locale is a UTF-8 one. GNU's `quotearg` picks its quotation
/// marks from the locale: `‘’` under UTF-8, plain `''` under C/POSIX.
/// The Windows C runtime does not track `LC_*`; read the environment the
/// way GNU does, so `LC_ALL=C` keeps producing straight quotes.
fn locale_is_utf8() -> bool {
    let value = std::env::var_os("LC_ALL")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("LC_CTYPE"))
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("LANG"));
    let Some(value) = value else { return false };
    let value = value.to_string_lossy().to_ascii_lowercase();
    if value == "c" || value == "posix" {
        return false;
    }
    value.ends_with("utf-8") || value.ends_with("utf8")
}

/// GNU's `quote()`: the quotation marks the locale prints.
fn quote(text: &str) -> String {
    if locale_is_utf8() {
        format!("\u{2018}{text}\u{2019}")
    } else {
        format!("'{text}'")
    }
}

/// Print a GNU-style diagnostic and exit.
fn die(message: impl std::fmt::Display) -> ! {
    eprintln!("join: {message}");
    std::process::exit(EXIT_FAILURE)
}

/// Print a GNU-style usage diagnostic and exit.
fn die_usage(message: impl std::fmt::Display) -> ! {
    eprintln!("join: {message}");
    eprintln!("Try 'join --help' for more information.");
    std::process::exit(EXIT_FAILURE)
}

/// GNU's `quotef()`: how a file name appears in a diagnostic. A name made
/// of ordinary characters is printed as it is; a shell-special character
/// makes GNU quote the whole name, and unprintable characters appear as
/// `$'...'` escapes.
fn quotef(name: &str) -> String {
    let unprintable = name.chars().any(|c| !is_printable(c));
    let needs_quotes = name.is_empty()
        || unprintable
        || name
            .char_indices()
            .any(|(index, c)| is_shell_special(c, index));
    if !needs_quotes {
        return name.to_string();
    }
    // A name holding a single quote and nothing that needs escaping goes in
    // double quotes instead.
    if name.contains('\'') && !name.contains('"') && !unprintable {
        return format!("\"{name}\"");
    }
    let mut out = String::from("'");
    let mut in_quotes = true;
    let mut in_escapes = false;
    for c in name.chars() {
        if !is_printable(c) {
            if in_escapes {
                push_escape(&mut out, c);
                continue;
            }
            // `'$'` closes the running quotation and opens the escapes.
            in_quotes = false;
            out.push_str("'$'");
            in_escapes = true;
            push_escape(&mut out, c);
        } else {
            if in_escapes {
                out.push('\'');
                in_escapes = false;
            }
            if c == '\'' {
                if in_quotes {
                    out.push('\'');
                }
                out.push_str("\\''");
                in_quotes = true;
            } else {
                if !in_quotes {
                    out.push('\'');
                    in_quotes = true;
                }
                out.push(c);
            }
        }
    }
    if in_quotes || in_escapes {
        out.push('\'');
    }
    out
}

/// The characters a shell treats specially, which GNU quotes anywhere in a
/// name; `~` and `#` only matter as the first character.
fn is_shell_special(c: char, index: usize) -> bool {
    matches!(
        c,
        ' ' | '!'
            | '"'
            | '$'
            | '&'
            | '\''
            | '('
            | ')'
            | '*'
            | ';'
            | '<'
            | '='
            | '>'
            | '?'
            | '['
            | '\\'
            | '^'
            | '`'
            | '|'
    ) || (index == 0 && matches!(c, '~' | '#'))
}

/// glibc `iswprint` for the characters a Windows file name can hold.
/// Control, formatting and private-use characters are not printable
/// (unassigned code points are taken as printable).
fn is_printable(c: char) -> bool {
    !(c.is_control()
        || matches!(
            c as u32,
            0xAD | 0x600..=0x605
                | 0x61C
                | 0x6DD
                | 0x70F
                | 0x890..=0x891
                | 0x8E2
                | 0x180E
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x2064
                | 0x2066..=0x206F
                | 0xE000..=0xF8FF
                | 0xFEFF
                | 0xFFF9..=0xFFFB
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0001
                | 0xE0020..=0xE007F
                | 0xF0000..=0xFFFFD
                | 0x100000..=0x10FFFD
        ))
}

/// The `$'...'` escape of one unprintable character: a short escape for
/// the usual control characters, octal bytes otherwise.
fn push_escape(out: &mut String, c: char) {
    let short = match c {
        '\u{7}' => Some('a'),
        '\u{8}' => Some('b'),
        '\u{c}' => Some('f'),
        '\n' => Some('n'),
        '\r' => Some('r'),
        '\t' => Some('t'),
        '\u{b}' => Some('v'),
        _ => None,
    };
    if let Some(letter) = short {
        out.push('\\');
        out.push(letter);
        return;
    }
    let mut buffer = [0; 4];
    for byte in c.encode_utf8(&mut buffer).bytes() {
        out.push('\\');
        out.push_str(&format!("{byte:03o}"));
    }
}

/// GNU reports ENAMETOOLONG for a path component beyond the file system's
/// 255-character limit.
fn name_too_long(name: &str) -> bool {
    name.split(['/', '\\'])
        .any(|component| component.encode_utf16().count() > 255)
}

/// GNU-style single-line io error: the OS message without Rust's
/// "(os error N)" suffix.
fn io_message(error: &std::io::Error) -> String {
    // Windows rejects a name no file can have (NUL, control characters, a
    // stray `:`) or one beyond its length limit; GNU reports ENOENT and
    // ENAMETOOLONG for the same names.
    if error.raw_os_error() == Some(206) {
        return "File name too long".to_string();
    }
    match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidFilename => {
            "No such file or directory".to_string()
        }
        std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
        _ => error.to_string(),
    }
}

/// Whether the input order is checked: the default warns once a line was
/// found unpairable, `--check-order` makes every disorder fatal at once and
/// `--nocheck-order` disables the check.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Default,
    Enabled,
    Disabled,
}

struct Options {
    /// Zero-based join field of each file.
    join_fields: [usize; 2],
    split: FieldSplit,
    separator: u8,
    /// Print the unpaired lines of each file (`-a N`, `-v N`).
    print_unpairables: [bool; 2],
    print_pairables: bool,
    /// `-o` list: (file, zero-based field); file 0 is the join key.
    outlist: Option<Vec<(u8, usize)>>,
    /// `-o auto`: the key and every field of both files.
    autoformat: bool,
    /// `-e`: replaces empty output fields.
    empty_filler: Option<Vec<u8>>,
    ignore_case: bool,
    check: Check,
}

/// GNU `string_to_join_field`: a positive decimal number; overflow gives a
/// field no line has.
fn string_to_join_field(text: &str) -> usize {
    let invalid = || die(format!("invalid field number: {}", quote(text)));
    let trimmed = text.trim_start();
    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        invalid();
    }
    match digits.parse::<usize>() {
        Ok(value) if value > 0 => value - 1,
        Ok(_) => invalid(),
        Err(_) => usize::MAX,
    }
}

/// GNU `decode_field_spec`: `0` is the join key, `F.N` selects field N of
/// file F (one-based).
fn decode_field_spec(spec: &str) -> (u8, usize) {
    match spec.as_bytes() {
        [b'0'] => (0, 0),
        [file @ (b'1' | b'2'), b'.', rest @ ..] => (
            file - b'0',
            string_to_join_field(&String::from_utf8_lossy(rest)),
        ),
        [b'0', ..] | [b'1' | b'2', ..] => die(format!("invalid field specifier: {}", quote(spec))),
        _ => die(format!(
            "invalid file number in field spec: {}",
            quote(spec)
        )),
    }
}

/// GNU `add_field_list`: comma or blank separated field specs.
fn add_field_list(list: &str) -> Vec<(u8, usize)> {
    list.split([',', ' ', '\t'])
        .map(decode_field_spec)
        .collect()
}

impl Options {
    /// Validate the options the way GNU does, in command-line order, so the
    /// first faulty option is the one reported.
    fn parse(args: &cli::Args) -> Self {
        let mut join_fields: [Option<usize>; 2] = [None, None];
        let mut tab: Option<Option<u8>> = None;
        let mut unpairables: [bool; 2] = [false, false];
        let mut print_pairables = true;
        let mut outlist: Option<Vec<(u8, usize)>> = None;
        let mut autoformat = false;

        // GNU `set_join_field`: -1/-2/-j must agree on a file's join field.
        let mut set_join_field = |file: usize, value: usize| {
            if let Some(current) = join_fields[file]
                && current != value
            {
                die(format!(
                    "incompatible join fields {}, {}",
                    current + 1,
                    value + 1
                ));
            }
            join_fields[file] = Some(value);
        };

        for (_, letter, value) in &args.ordered {
            match letter {
                'a' | 'v' | 'u' => {
                    let file: u8 = match file_number(value) {
                        Some(file) => file,
                        None => die(format!("invalid field number: {}", quote(value))),
                    };
                    unpairables[usize::from(file - 1)] = true;
                    if *letter != 'a' {
                        print_pairables = false;
                    }
                }
                '1' => set_join_field(0, string_to_join_field(value)),
                '2' => set_join_field(1, string_to_join_field(value)),
                'j' => {
                    let field = string_to_join_field(value);
                    set_join_field(0, field);
                    set_join_field(1, field);
                }
                't' => {
                    tab = Some(Some(match value.as_bytes() {
                        [] => b'\n',
                        b"\\0" => 0,
                        [byte] => *byte,
                        _ => die(format!("multi-character tab {}", quote(value))),
                    }));
                }
                'o' => {
                    if value == "auto" {
                        autoformat = true;
                    } else {
                        outlist
                            .get_or_insert_with(Vec::new)
                            .extend(add_field_list(value));
                    }
                }
                _ => unreachable!("only the recorded value options are validated"),
            }
        }

        let tab = tab.flatten();
        Self {
            join_fields: [join_fields[0].unwrap_or(0), join_fields[1].unwrap_or(0)],
            split: match tab {
                None => FieldSplit::Whitespace,
                Some(b'\n') => FieldSplit::WholeLine,
                Some(byte) => FieldSplit::Char(byte),
            },
            separator: match tab {
                Some(byte) if byte != b'\n' => byte,
                _ => b' ',
            },
            print_unpairables: unpairables,
            print_pairables,
            outlist,
            autoformat,
            empty_filler: args.empty.as_deref().map(|text| text.as_bytes().to_vec()),
            ignore_case: args.ignore_case,
            check: if args.nocheck_order {
                Check::Disabled
            } else if args.check_order {
                Check::Enabled
            } else {
                Check::Default
            },
        }
    }
}

/// One input line split into fields: byte ranges into `text`.
struct Line {
    text: Vec<u8>,
    fields: Vec<(usize, usize)>,
    join_field: usize,
}

impl Line {
    fn new(text: Vec<u8>, join_field: usize, split: FieldSplit) -> Self {
        let mut fields = Vec::new();
        if !text.is_empty() {
            match split {
                FieldSplit::WholeLine => fields.push((0, text.len())),
                FieldSplit::Char(tab) => {
                    let mut start = 0;
                    for (index, byte) in text.iter().enumerate() {
                        if *byte == tab {
                            fields.push((start, index - start));
                            start = index + 1;
                        }
                    }
                    fields.push((start, text.len() - start));
                }
                FieldSplit::Whitespace => {
                    let mut start = None;
                    for index in 0..=text.len() {
                        let blank = index == text.len() || matches!(text[index], b' ' | b'\t');
                        match (blank, start) {
                            (false, None) => start = Some(index),
                            (true, Some(begin)) => {
                                fields.push((begin, index - begin));
                                start = None;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Line {
            text,
            fields,
            join_field,
        }
    }

    /// The join field; a line without that field has the empty key.
    fn key(&self) -> &[u8] {
        self.field(self.join_field).unwrap_or(&[])
    }

    fn field(&self, number: usize) -> Option<&[u8]> {
        self.fields
            .get(number)
            .map(|&(start, len)| &self.text[start..start + len])
    }
}

/// GNU `keycmp`: empty keys sort first, the rest compare byte by byte.
fn keycmp(left: &[u8], right: &[u8], ignore_case: bool) -> Ordering {
    if left.is_empty() {
        return if right.is_empty() {
            Ordering::Equal
        } else {
            Ordering::Less
        };
    }
    if right.is_empty() {
        return Ordering::Greater;
    }
    if ignore_case {
        for (l, r) in left.iter().zip(right) {
            let order = l.to_ascii_lowercase().cmp(&r.to_ascii_lowercase());
            if order != Ordering::Equal {
                return order;
            }
        }
        left.len().cmp(&right.len())
    } else {
        left.cmp(right)
    }
}

/// The argument of `-a`/`-v`: a decimal 1 or 2 (GNU `xstrtoul`).
fn file_number(text: &str) -> Option<u8> {
    let trimmed = text.trim_start();
    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    match digits.parse::<u64>() {
        Ok(1) => Some(1),
        Ok(2) => Some(2),
        _ => None,
    }
}

/// Output of joined lines. `None` stands for GNU's `uni_blank`, the empty
/// line put opposite an unpaired one.
struct Formatter<'a> {
    out: &'a mut dyn Write,
    options: &'a Options,
    /// `-o auto`: the field count of the first line of each file.
    autocount: [usize; 2],
}

impl<'a> Formatter<'a> {
    /// GNU `prfield`: an existing non-empty field, otherwise the `-e` filler.
    fn prfield(&mut self, number: usize, line: Option<&Line>) -> io::Result<()> {
        let field = line.and_then(|line| line.field(number));
        match field {
            Some(field) if !field.is_empty() => self.out.write_all(field),
            _ => match &self.options.empty_filler {
                Some(filler) => self.out.write_all(filler),
                None => Ok(()),
            },
        }
    }

    /// GNU `prfields`: every field of the line but its join field.
    fn prfields(
        &mut self,
        line: Option<&Line>,
        join_field: usize,
        autocount: usize,
    ) -> io::Result<()> {
        let count = if self.options.autoformat {
            autocount
        } else {
            line.map_or(0, |line| line.fields.len())
        };
        for number in 0..count {
            if number != join_field {
                self.out.write_all(&[self.options.separator])?;
                self.prfield(number, line)?;
            }
        }
        Ok(())
    }

    fn prjoin(&mut self, line1: Option<&Line>, line2: Option<&Line>) -> io::Result<()> {
        let [join_field_1, join_field_2] = self.options.join_fields;
        match &self.options.outlist {
            Some(outlist) => {
                for (position, &(file, number)) in outlist.iter().enumerate() {
                    let (line, number) = match file {
                        // The join key comes from file 1, or file 2 for an
                        // unpaired line of file 2.
                        0 if line1.is_none() => (line2, join_field_2),
                        0 => (line1, join_field_1),
                        1 => (line1, number),
                        _ => (line2, number),
                    };
                    if position > 0 {
                        self.out.write_all(&[self.options.separator])?;
                    }
                    self.prfield(number, line)?;
                }
            }
            None => {
                let (line, number) = if line1.is_none() {
                    (line2, join_field_2)
                } else {
                    (line1, join_field_1)
                };
                self.prfield(number, line)?;
                self.prfields(line1, join_field_1, self.autocount[0])?;
                self.prfields(line2, join_field_2, self.autocount[1])?;
            }
        }
        self.out.write_all(b"\n")
    }

    fn flush(&mut self) {
        let _ = self.out.flush();
    }
}

/// Shared state of one run.
struct Ctx<'a> {
    options: &'a Options,
    formatter: Formatter<'a>,
    /// A line was found unpairable; from then on the default order check
    /// compares every line with its predecessor.
    seen_unpairable: bool,
}

/// One input file with GNU's read position and order-check state.
struct Input {
    /// The operand as given, for diagnostics.
    name: String,
    /// The lines without their newline.
    raw: Vec<Vec<u8>>,
    pos: usize,
    line_no: u64,
    prev_key: Option<Vec<u8>>,
    /// A disorder warning was issued for this file (GNU does so once).
    warned: bool,
    join_field: usize,
}

impl Input {
    /// Read the whole file (`-` is stdin) and split it into lines.
    fn open(name: &OsString, join_field: usize) -> Self {
        let lossy = name.to_string_lossy();
        let data = if lossy == "-" {
            let mut data = Vec::new();
            match io::stdin().read_to_end(&mut data) {
                Ok(_) => data,
                Err(e) => die(format!("-: {}", io_message(&e))),
            }
        } else {
            // A component beyond the file system's limit fails like GNU's
            // ENAMETOOLONG; Windows itself answers ENOENT for such a name.
            if name_too_long(&lossy) {
                die(format!("{}: File name too long", quotef(&lossy)));
            }
            match fs::read(Path::new(name)) {
                Ok(data) => data,
                Err(e) => die(format!("{}: {}", quotef(&lossy), io_message(&e))),
            }
        };
        let mut raw = Vec::new();
        let mut start = 0;
        for (index, byte) in data.iter().enumerate() {
            if *byte == b'\n' {
                raw.push(data[start..index].to_vec());
                start = index + 1;
            }
        }
        if start < data.len() {
            raw.push(data[start..].to_vec());
        }
        Input {
            name: lossy.into_owned(),
            raw,
            pos: 0,
            line_no: 0,
            prev_key: None,
            warned: false,
            join_field,
        }
    }

    /// GNU `get_line`: read the next line and, when the order check applies,
    /// compare its key with the previous line of this file.
    fn get_line(&mut self, ctx: &mut Ctx) -> Option<Line> {
        let text = self.raw.get(self.pos)?.clone();
        self.pos += 1;
        self.line_no += 1;
        let line = Line::new(text, self.join_field, ctx.options.split);
        let key = line.key().to_vec();
        let check = ctx.options.check;
        let active = check == Check::Enabled || ctx.seen_unpairable;
        if check != Check::Disabled && active && !self.warned {
            let disordered = self.prev_key.as_deref().is_some_and(|prev| {
                keycmp(prev, &key, ctx.options.ignore_case) == Ordering::Greater
            });
            if disordered {
                eprintln!(
                    "join: {}:{}: is not sorted: {}",
                    self.name,
                    self.line_no,
                    String::from_utf8_lossy(&line.text)
                );
                if check == Check::Enabled {
                    ctx.formatter.flush();
                    std::process::exit(EXIT_FAILURE);
                }
                self.warned = true;
            }
        }
        self.prev_key = Some(key);
        Some(line)
    }

    /// GNU `advance_seq`: start a new group of equal keys, or extend it.
    fn advance_seq(&mut self, ctx: &mut Ctx, seq: &mut Vec<Line>, first: bool) -> bool {
        if first {
            seq.clear();
        }
        match self.get_line(ctx) {
            Some(line) => {
                seq.push(line);
                true
            }
            None => false,
        }
    }
}

/// GNU `join`: merge the two sorted inputs group by group.
fn join(first: &mut Input, second: &mut Input, ctx: &mut Ctx) {
    let mut seq1 = Vec::new();
    let mut seq2 = Vec::new();
    first.advance_seq(ctx, &mut seq1, true);
    second.advance_seq(ctx, &mut seq2, true);
    if ctx.options.autoformat {
        ctx.formatter.autocount = [
            seq1.first().map_or(0, |line| line.fields.len()),
            seq2.first().map_or(0, |line| line.fields.len()),
        ];
    }

    while !seq1.is_empty() && !seq2.is_empty() {
        let (unpaired, input, seq) =
            match keycmp(seq1[0].key(), seq2[0].key(), ctx.options.ignore_case) {
                Ordering::Less => (0, &mut *first, &mut seq1),
                Ordering::Greater => (1, &mut *second, &mut seq2),
                Ordering::Equal => {
                    // Collect the lines of both files that share this key. The
                    // line that ends a group (or the end of the file) starts the
                    // next one.
                    let mut eof1 = false;
                    loop {
                        if !first.advance_seq(ctx, &mut seq1, false) {
                            eof1 = true;
                            break;
                        }
                        if keycmp(
                            seq1.last().unwrap().key(),
                            seq2[0].key(),
                            ctx.options.ignore_case,
                        ) != Ordering::Equal
                        {
                            break;
                        }
                    }
                    let mut eof2 = false;
                    loop {
                        if !second.advance_seq(ctx, &mut seq2, false) {
                            eof2 = true;
                            break;
                        }
                        if keycmp(
                            seq1[0].key(),
                            seq2.last().unwrap().key(),
                            ctx.options.ignore_case,
                        ) != Ordering::Equal
                        {
                            break;
                        }
                    }
                    if ctx.options.print_pairables {
                        for line1 in &seq1[..seq1.len() - usize::from(!eof1)] {
                            for line2 in &seq2[..seq2.len() - usize::from(!eof2)] {
                                let _ = ctx.formatter.prjoin(Some(line1), Some(line2));
                            }
                        }
                    }
                    keep_lookahead(&mut seq1, eof1);
                    keep_lookahead(&mut seq2, eof2);
                    continue;
                }
            };
        if ctx.options.print_unpairables[unpaired] {
            let (line1, line2) = if unpaired == 0 {
                (Some(&seq[0]), None)
            } else {
                (None, Some(&seq[0]))
            };
            let _ = ctx.formatter.prjoin(line1, line2);
        }
        input.advance_seq(ctx, seq, true);
        ctx.seen_unpairable = true;
    }

    // GNU reads the tail of an input that still has lines to verify its
    // order, and to print the lines when they are unpaired.
    let checktail = ctx.options.check != Check::Disabled && !(first.warned && second.warned);
    for (index, (input, seq, other_len)) in [
        (&mut *first, &seq1, seq2.len()),
        (&mut *second, &seq2, seq1.len()),
    ]
    .into_iter()
    .enumerate()
    {
        let print = ctx.options.print_unpairables[index];
        if !(print || checktail) || seq.is_empty() {
            continue;
        }
        if print {
            let (line1, line2) = if index == 0 {
                (Some(&seq[0]), None)
            } else {
                (None, Some(&seq[0]))
            };
            let _ = ctx.formatter.prjoin(line1, line2);
        }
        if other_len > 0 {
            ctx.seen_unpairable = true;
        }
        while let Some(line) = input.get_line(ctx) {
            if print {
                let (line1, line2) = if index == 0 {
                    (Some(&line), None)
                } else {
                    (None, Some(&line))
                };
                let _ = ctx.formatter.prjoin(line1, line2);
            }
            if input.warned && !print {
                break;
            }
        }
    }

    if first.warned || second.warned {
        ctx.formatter.flush();
        die("input is not in sorted order");
    }
}

/// After a group was output only its last line, the lookahead, remains as
/// the start of the next group.
fn keep_lookahead(seq: &mut Vec<Line>, eof: bool) {
    if eof {
        seq.clear();
    } else {
        let lookahead = seq.pop().unwrap();
        seq.clear();
        seq.push(lookahead);
    }
}

fn main() -> ExitCode {
    let args = cli::parse_args();
    let options = Options::parse(&args);

    // Operands: exactly two files. clap reports the same problems with its
    // own wording, so they are optional for it and checked here instead.
    let operands: Vec<OsString> = args
        .file1
        .iter()
        .chain(args.file2.iter())
        .map(|path| path.as_os_str().to_os_string())
        .chain(args.extra.iter().cloned())
        .collect();
    match operands.len() {
        0 => die_usage("missing operand"),
        1 => die_usage(format!(
            "missing operand after {}",
            quote(&operands[0].to_string_lossy())
        )),
        2 => {}
        _ => die_usage(format!("extra operand '{}'", operands[2].to_string_lossy())),
    }
    if operands[0] == "-" && operands[1] == "-" {
        die("both files cannot be standard input");
    }

    // GNU opens the first file before the second, so its error comes first.
    let mut first = Input::open(&operands[0], options.join_fields[0]);
    let mut second = Input::open(&operands[1], options.join_fields[1]);

    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let mut ctx = Ctx {
        options: &options,
        formatter: Formatter {
            out: &mut out,
            options: &options,
            autocount: [0, 0],
        },
        seen_unpairable: false,
    };
    join(&mut first, &mut second, &mut ctx);
    if let Err(e) = ctx.formatter.out.flush() {
        eprintln!("join: write error: {}", io_message(&e));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{quote, quotef};
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn with_env<T>(set: &[(&str, &str)], f: impl FnOnce() -> T) -> T {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved: Vec<(String, Option<std::ffi::OsString>)> = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .map(|k| (k.to_string(), std::env::var_os(k)))
            .collect();
        for (k, _) in &saved {
            // SAFETY: no other thread reads the environment during this test
            // (serialized by ENV_LOCK); the test harness itself spawns no threads.
            unsafe { std::env::remove_var(k) };
        }
        for (k, v) in set {
            unsafe { std::env::set_var(k, v) };
        }
        let out = f();
        for (k, v) in saved {
            match v {
                Some(v) => unsafe { std::env::set_var(&k, v) },
                None => unsafe { std::env::remove_var(&k) },
            }
        }
        out
    }

    /// Every value is how GNU join 8.32 prints an unreadable file of that
    /// name (probed through MSYS bash so the names reach it unchanged).
    #[test]
    fn file_names_are_quoted_like_gnu() {
        for (name, shown) in [
            ("plain", "plain"),
            ("a-b_c.d/e,]+%@{}", "a-b_c.d/e,]+%@{}"),
            ("", "''"),
            ("~ab", "'~ab'"),
            ("#ab", "'#ab'"),
            ("ab~", "ab~"),
            ("a#b", "a#b"),
            ("a b", "'a b'"),
            ("C:\\nope.txt", "'C:\\nope.txt'"),
            // GNU 8.32 (CI) prints a drive path plain: `:` is not shell-special.
            ("C:/nope.txt", "C:/nope.txt"),
            ("a\"b", "'a\"b'"),
            ("a'b", "\"a'b\""),
            // A colon is not shell-special for GNU; a Windows drive path
            // stays unquoted (CI GNU 8.32 prints C:/x/nope.txt plain).
            ("a:b", "a:b"),
            ("a'\"b", r#"'a'\''"b'"#),
            ("aéb中", "aéb中"),
            ("a\tb", r"'a'$'\t''b'"),
            ("\tab", r"''$'\t''ab'"),
            ("ab\t", r"'ab'$'\t'"),
            ("a\t\t\u{b}b", r"'a'$'\t\t\v''b'"),
            ("a\u{1}b", r"'a'$'\001''b'"),
            ("a\u{1b}b", r"'a'$'\033''b'"),
            ("a\u{7f}b", r"'a'$'\177''b'"),
            ("a\u{85}b", r"'a'$'\302\205''b'"),
            ("a\u{200b}b", r"'a'$'\342\200\213''b'"),
            ("a'\tb", r"'a'\'''$'\t''b'"),
            ("a\t'b", r"'a'$'\t'\''b'"),
            ("a\t'\tb", r"'a'$'\t'\'''$'\t''b'"),
            ("a\"\tb", r#"'a"'$'\t''b'"#),
        ] {
            assert_eq!(quotef(name), shown, "name {name:?}");
        }
    }

    /// GNU's `quote()` uses the locale's quotation marks: `‘’` under
    /// UTF-8, plain `''` under C/POSIX or with no locale set.
    #[test]
    fn quote_follows_the_locale() {
        let cases: [(&str, Option<&str>, bool); 8] = [
            ("C", None, false),
            ("POSIX", None, false),
            ("C.UTF-8", None, true),
            ("en_US.UTF-8", None, true),
            ("en_US.utf8", None, true),
            ("", Some("C"), false),
            ("", Some("en_US.UTF-8"), true),
            ("", Some(""), false),
        ];
        for (lc_all, lang, curly) in cases {
            let mut names: Vec<(&str, &str)> = Vec::new();
            if !lc_all.is_empty() {
                names.push(("LC_ALL", lc_all));
            }
            if let Some(v) = lang {
                if !v.is_empty() {
                    names.push(("LANG", v));
                }
            }
            let quoted = with_env(&names, || quote("3"));
            let want = if curly { "\u{2018}3\u{2019}" } else { "'3'" };
            assert_eq!(quoted, want, "LC_ALL={lc_all:?} LANG={lang:?}");
        }
    }
}
