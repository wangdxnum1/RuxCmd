mod cli;

use cli::ScriptArg;
// fancy-regex (re-exported from ruxcmd-core) matches on raw bytes and
// implements the BRE/ERE back references that GNU sed supports; the plain
// `regex` crate would reject them at compile time.
use ruxcmd_core::bre;
use ruxcmd_core::fancy_regex::Regex;
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// GNU exit status for an input file that could not be read.
const EXIT_BAD_INPUT: u8 = 2;
/// GNU exit status for a script file that could not be opened.
const EXIT_SCRIPT_UNREADABLE: u8 = 4;
/// GNU sed version whose `v` command requirements this implementation meets.
const SED_VERSION: &str = "4.9";

// ---------- script model ----------

/// One address: a line number, `$` (last line), a basic regular expression
/// between slashes (compiled at parse time), or a step address `N~M` (every
/// Mth line starting at N; `0~M` = every Mth line). `+K` and `~M` are only
/// valid as the second address of a range and are resolved against the line
/// where the range opened. `Always` is GNU's null address (`+0`, `~0`).
#[derive(Debug, Clone)]
enum Address {
    Line(u64),
    LastLine,
    Regex(Regex),
    Step {
        start: u64,
        step: u64,
    },
    /// `+K`: the range ends K lines after it opened.
    Relative(u64),
    /// `~M`: the range ends at the next multiple of M.
    StepMod(u64),
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LineInfo {
    number: u64,
    /// No further line follows in this stream (GNU `test_eof`).
    is_last: bool,
}

impl Address {
    /// GNU `match_an_address_p`. `end_line` is the end line computed for
    /// `+K`/`~M` when their range opened.
    fn matches(&self, pattern_space: &[u8], line: LineInfo, end_line: u64) -> bool {
        match self {
            Address::Line(n) => line.number == *n,
            Address::LastLine => line.is_last,
            // fancy-regex only errors at match time on runtime limits
            // (e.g. backtracking); such a line counts as non-matching.
            Address::Regex(re) => re.is_match(pattern_space).unwrap_or(false),
            Address::Step { start, step } => {
                *step > 0 && line.number >= *start && (line.number - *start).is_multiple_of(*step)
            }
            Address::Relative(_) | Address::StepMod(_) => line.number >= end_line,
            Address::Always => true,
        }
    }
}

#[derive(Debug, Clone)]
enum CmdKind {
    Substitute {
        re: Regex,
        replacement: Vec<u8>,
        global: bool,
        print: bool,
        nth: u32,
    },
    /// `y/from/to/`: byte-for-byte transliteration; the first occurrence of
    /// a byte in `from` wins (GNU).
    Translit {
        from: Vec<u8>,
        to: Vec<u8>,
    },
    Print,
    Delete,
    /// `a TEXT`: append TEXT after the addressed line.
    Append(Vec<u8>),
    /// `i TEXT`: insert TEXT before the addressed line.
    Insert(Vec<u8>),
    /// `c TEXT`: change the addressed line(s) into TEXT.
    Change(Vec<u8>),
    /// `z`: clear the pattern space (GNU extension).
    Clear,
    /// `q [N]`: quit after this line with exit status N.
    Quit(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RangeState {
    Inactive,
    Active,
    Closed,
}

#[derive(Debug, Clone)]
struct Command {
    addr1: Option<Address>,
    addr2: Option<Address>,
    /// `!` negation: invert the address match for this command.
    negated: bool,
    kind: CmdKind,
}

impl Command {
    /// GNU `match_address_p`: the two-address state machine. `state` and
    /// `end_line` belong to this command for the lifetime of one stream.
    fn selected(
        &self,
        state: &mut RangeState,
        end_line: &mut u64,
        pattern_space: &[u8],
        line: LineInfo,
    ) -> bool {
        let (Some(addr1), Some(addr2)) = (&self.addr1, &self.addr2) else {
            return match &self.addr1 {
                Some(address) => address.matches(pattern_space, line, *end_line),
                None => true,
            };
        };
        let matches = |address: &Address| address.matches(pattern_space, line, *end_line);
        if *state != RangeState::Active {
            match addr1 {
                // A numeric first address is an absolute position: the range
                // starts at that line and never reopens once it has closed.
                Address::Line(n) => {
                    if *state == RangeState::Closed || line.number < *n {
                        return false;
                    }
                }
                address => {
                    if !matches(address) {
                        return false;
                    }
                }
            }
            *state = RangeState::Active;
            match addr2 {
                // Never tested on the line that opened the range.
                Address::Regex(_) => return true,
                Address::Line(n) => {
                    if line.number >= *n {
                        *state = RangeState::Closed;
                    }
                    return line.number <= *n || matches(addr1);
                }
                Address::Relative(k) => {
                    *end_line = line.number.wrapping_add(*k);
                    return true;
                }
                Address::StepMod(m) => {
                    *end_line = line.number.wrapping_add(*m) - line.number % *m;
                    return true;
                }
                _ => {}
            }
        }
        match addr2 {
            Address::Line(n) => {
                if line.number >= *n {
                    *state = RangeState::Closed;
                }
                line.number <= *n
            }
            Address::Relative(_) | Address::StepMod(_) => {
                if line.number >= *end_line {
                    *state = RangeState::Closed;
                }
                true
            }
            address => {
                if matches(address) {
                    *state = RangeState::Closed;
                }
                true
            }
        }
    }
}

// ---------- script parsing ----------

/// Where a script came from. GNU reports `-e` errors as
/// `-e expression #N, char P` (P = characters consumed so far) and `-f`
/// errors as `file NAME line L`.
enum Origin {
    Expression(usize),
    File(String),
}

/// An a/i/c text block that is still open: its last line ended in a
/// backslash, so it continues in the next script source (`sed -e 'a\' -e x`).
struct PendingText {
    buf: Vec<u8>,
    /// Index of the a/i/c command the text belongs to.
    target: usize,
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

struct ExprParser<'a> {
    src: &'a [u8],
    pos: usize,
    origin: &'a Origin,
    extended: bool,
}

impl<'a> ExprParser<'a> {
    fn new(src: &'a str, origin: &'a Origin, extended: bool) -> Self {
        ExprParser {
            src: src.as_bytes(),
            pos: 0,
            origin,
            extended,
        }
    }

    /// GNU `bad_prog`: the position is the number of characters consumed.
    fn error(&self, msg: &str) -> String {
        format!("{}: {msg}", self.location())
    }

    /// `sed: -e expression #N, char P` or `sed: file NAME line L`.
    fn location(&self) -> String {
        match self.origin {
            Origin::Expression(number) => {
                format!("sed: -e expression #{number}, char {}", self.pos)
            }
            Origin::File(name) => {
                let line = 1 + self.src[..self.pos]
                    .iter()
                    .filter(|&&byte| byte == b'\n')
                    .count();
                format!("sed: file {name} line {line}")
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    /// GNU `inchar`.
    fn inchar(&mut self) -> Option<u8> {
        let byte = self.peek();
        if byte.is_some() {
            self.pos += 1;
        }
        byte
    }

    /// GNU `in_nonblank`: the next character, skipping blanks (space, tab).
    fn in_nonblank(&mut self) -> Option<u8> {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
        self.inchar()
    }

    /// GNU `in_integer`: a decimal number starting at `first` (already
    /// consumed); the character that ends the number is pushed back.
    fn in_integer(&mut self, first: Option<u8>) -> u64 {
        let mut number = 0u64;
        let mut ch = first;
        while let Some(byte) = ch {
            if !byte.is_ascii_digit() {
                break;
            }
            number = number.wrapping_mul(10).wrapping_add((byte - b'0') as u64);
            ch = self.inchar();
        }
        if ch.is_some() {
            self.pos -= 1;
        }
        number
    }

    /// GNU `read_end_of_cmd`: after a command without arguments only a
    /// comment, `}`, a newline, `;` or the end of the script may follow.
    fn read_end_of_cmd(&mut self) -> Result<(), String> {
        match self.in_nonblank() {
            None | Some(b'\n' | b';') => Ok(()),
            Some(b'}' | b'#') => {
                self.pos -= 1;
                Ok(())
            }
            Some(_) => Err(self.error("extra characters after command")),
        }
    }

    /// GNU `read_label`: the argument of `v` up to a blank, `;`, `}` or `#`.
    fn read_label(&mut self) -> Vec<u8> {
        let mut label = Vec::new();
        let mut ch = self.in_nonblank();
        while let Some(byte) = ch {
            if matches!(byte, b' ' | b'\t' | b'\n' | b';' | b'}' | b'#') {
                break;
            }
            label.push(byte);
            ch = self.inchar();
        }
        if ch.is_some() {
            self.pos -= 1;
        }
        label
    }

    /// GNU `match_slash`: read up to `delimiter`. `\delimiter` is the
    /// literal delimiter and a backslash before a newline continues the
    /// text on the next line; every other backslash sequence is preserved
    /// (the BRE engine and the replacement expander own them).
    fn match_slash(
        &mut self,
        delimiter: u8,
        regex: bool,
        unterminated: &str,
    ) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            match self.inchar() {
                // GNU pushes a newline back so the error names the line the
                // command started on.
                None => return Err(self.error(unterminated)),
                Some(b'\n') => {
                    self.pos -= 1;
                    return Err(self.error(unterminated));
                }
                Some(byte) if byte == delimiter => return Ok(out),
                Some(b'\\') => match self.inchar() {
                    None => return Err(self.error(unterminated)),
                    Some(b'\n') => {}
                    Some(escaped) => {
                        if escaped != delimiter || (!regex && escaped == b'&') {
                            out.push(b'\\');
                        }
                        out.push(escaped);
                    }
                },
                Some(byte) => out.push(byte),
            }
        }
    }

    /// GNU `compile_address`; `ch` is the first character of the address
    /// (already consumed). `Ok(None)` means it does not start an address.
    fn compile_address(&mut self, ch: Option<u8>) -> Result<Option<Address>, String> {
        let Some(ch) = ch else {
            return Ok(None);
        };
        match ch {
            b'/' | b'\\' => {
                let delimiter = if ch == b'\\' { self.inchar() } else { Some(ch) };
                let Some(delimiter) = delimiter else {
                    return Err(self.error("unterminated address regex"));
                };
                let pattern = self.match_slash(delimiter, true, "unterminated address regex")?;
                // GNU modifiers `I` (ignore case) and `M`.
                let mut case_insensitive = false;
                let mut modifier = self.in_nonblank();
                while let Some(byte) = modifier {
                    match byte {
                        b'I' => case_insensitive = true,
                        b'M' => {}
                        _ => {
                            self.pos -= 1;
                            break;
                        }
                    }
                    modifier = self.in_nonblank();
                }
                let regex = self.compile_regex(&pattern, case_insensitive)?;
                Ok(Some(Address::Regex(regex)))
            }
            byte if byte.is_ascii_digit() => {
                let number = self.in_integer(Some(byte));
                let next = self.in_nonblank();
                if next == Some(b'~') {
                    let step_start = self.in_nonblank();
                    let step = self.in_integer(step_start);
                    if step > 0 {
                        return Ok(Some(Address::Step {
                            start: number,
                            step,
                        }));
                    }
                } else if next.is_some() {
                    self.pos -= 1;
                }
                Ok(Some(Address::Line(number)))
            }
            b'+' | b'~' => {
                let step_start = self.in_nonblank();
                let step = self.in_integer(step_start);
                Ok(Some(match (step, ch) {
                    (0, _) => Address::Always,
                    (_, b'+') => Address::Relative(step),
                    (_, _) => Address::StepMod(step),
                }))
            }
            b'$' => Ok(Some(Address::LastLine)),
            _ => Ok(None),
        }
    }

    /// GNU `mark_subst_opts`: the flags of `s///`. Blanks may separate
    /// them; each of `p`, `g` and the occurrence number may be given once.
    fn mark_subst_opts(&mut self) -> Result<(bool, bool, bool, u32), String> {
        let mut global = false;
        let mut print = false;
        let mut case_insensitive = false;
        let mut nth: Option<u32> = None;
        loop {
            let byte = self.in_nonblank();
            match byte {
                Some(b'i' | b'I') => case_insensitive = true,
                Some(b'p') => {
                    if print {
                        return Err(self.error("multiple `p' options to `s' command"));
                    }
                    print = true;
                }
                Some(b'g') => {
                    if global {
                        return Err(self.error("multiple `g' options to `s' command"));
                    }
                    global = true;
                }
                Some(digit) if digit.is_ascii_digit() => {
                    if nth.is_some() {
                        return Err(self.error("multiple number options to `s' command"));
                    }
                    let mut number = u32::from(digit - b'0');
                    let mut next = self.inchar();
                    while let Some(digit) = next {
                        if !digit.is_ascii_digit() {
                            break;
                        }
                        number = number
                            .wrapping_mul(10)
                            .wrapping_add(u32::from(digit - b'0'));
                        next = self.inchar();
                    }
                    if next.is_some() {
                        self.pos -= 1;
                    }
                    if number == 0 {
                        return Err(self.error("number option to `s' command may not be zero"));
                    }
                    nth = Some(number);
                }
                Some(b'}' | b'#') => {
                    self.pos -= 1;
                    break;
                }
                None | Some(b'\n' | b';') => break,
                // GNU accepts a CRLF line ending here and nothing else.
                Some(b'\r') if self.peek() == Some(b'\n') => break,
                Some(_) => return Err(self.error("unknown option to `s'")),
            }
        }
        Ok((global, print, case_insensitive, nth.unwrap_or(1)))
    }

    /// GNU `read_text`: collect the text of `a`/`i`/`c` into `text.buf`.
    /// `lead` is the character GNU hands over after the command:
    /// `Some(b'\n')` starts a text line, `None` is EOF right after the
    /// backslash. Returns false while the text stays open (its last line
    /// ended in a backslash).
    fn read_text(&mut self, text: &mut PendingText, lead: Option<u8>) -> bool {
        let Some(lead) = lead else {
            return false;
        };
        if lead != b'\n' {
            text.buf.push(lead);
        }
        let mut ch = self.inchar();
        while let Some(byte) = ch {
            if byte == b'\n' {
                break;
            }
            if byte == b'\\' {
                ch = self.inchar();
                if ch.is_some() {
                    text.buf.push(b'\\');
                }
            }
            let Some(byte) = ch else {
                text.buf.push(b'\n');
                return false;
            };
            text.buf.push(byte);
            ch = self.inchar();
        }
        text.buf.push(b'\n');
        true
    }

    /// GNU `normalize_text` for a/i/c text and the `y` sets: `\a \f \n \r
    /// \t \v`, `\dNNN` `\oNNN` `\xHH` and `\cX` become single bytes, a
    /// backslash before a newline (a continued text line) yields one `\n`,
    /// and any other backslash is dropped.
    fn normalize_text(&self, raw: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(raw.len());
        let mut i = 0;
        while i < raw.len() {
            if raw[i] != b'\\' || i + 1 >= raw.len() {
                out.push(raw[i]);
                i += 1;
                continue;
            }
            let (byte, next) = match raw[i + 1] {
                b'a' => (0x07, i + 2),
                b'f' => (0x0c, i + 2),
                b'\n' | b'n' => (b'\n', i + 2),
                b'r' => (b'\r', i + 2),
                b't' => (b'\t', i + 2),
                b'v' => (0x0b, i + 2),
                b'd' => convert_number(raw, i + 1, 10),
                b'x' => convert_number(raw, i + 1, 16),
                b'o' => convert_number(raw, i + 1, 8),
                b'c' => {
                    // `\c` as the last two characters of the text yields nothing.
                    if i + 2 >= raw.len() {
                        i += 2;
                        continue;
                    }
                    out.push(raw[i + 2].to_ascii_uppercase() ^ 0x40);
                    if raw[i + 2] == b'\\' {
                        if raw.get(i + 3) != Some(&b'\\') {
                            return Err(self.error("recursive escaping after \\c not allowed"));
                        }
                        i += 5;
                    } else {
                        i += 3;
                    }
                    continue;
                }
                // The backslash is dropped; the character stands for itself.
                byte => (byte, i + 2),
            };
            out.push(byte);
            i = next;
        }
        Ok(out)
    }

    /// GNU `compile_program`: parse commands up to the end of this source.
    /// `first_script` marks the first script overall (`#n` is only magic
    /// there). Returns true when `#n` asked for quiet mode.
    fn compile_program(
        &mut self,
        commands: &mut Vec<Command>,
        pending: &mut Option<PendingText>,
        first_script: bool,
    ) -> Result<bool, String> {
        let mut quiet = false;
        // A text block left open by the previous script source continues here.
        if let Some(mut text) = pending.take() {
            if self.read_text(&mut text, Some(b'\n')) {
                let normalized = self.normalize_text(&text.buf)?;
                set_text(commands, text.target, normalized);
            } else {
                *pending = Some(text);
            }
        }

        loop {
            // GNU skips `;` and all whitespace between commands, newlines included.
            while matches!(self.peek(), Some(b';')) || self.peek().is_some_and(is_space) {
                self.pos += 1;
            }
            let Some(ch) = self.inchar() else {
                break;
            };

            let mut addr1 = None;
            let mut addr2 = None;
            let mut ch = Some(ch);
            if let Some(address) = self.compile_address(ch)? {
                if matches!(address, Address::Relative(_) | Address::StepMod(_)) {
                    return Err(self.error("invalid usage of +N or ~N as first address"));
                }
                addr1 = Some(address);
                ch = self.in_nonblank();
                if ch == Some(b',') {
                    let first = self.in_nonblank();
                    let Some(address) = self.compile_address(first)? else {
                        return Err(self.error("unexpected `,'"));
                    };
                    addr2 = Some(address);
                    ch = self.in_nonblank();
                }
                let regex_follows = matches!(addr2, Some(Address::Regex(_)));
                if matches!(addr1, Some(Address::Line(0))) && !regex_follows {
                    return Err(self.error("invalid usage of line address 0"));
                }
            }

            let mut negated = false;
            if ch == Some(b'!') {
                negated = true;
                ch = self.in_nonblank();
                if ch == Some(b'!') {
                    return Err(self.error("multiple `!'s"));
                }
            }
            let Some(cmd) = ch else {
                return Err(self.error("missing command"));
            };

            let kind = match cmd {
                b'#' => {
                    if addr1.is_some() {
                        return Err(self.error("comments don't accept any addresses"));
                    }
                    // `#n` as the very first characters of the first script
                    // turns the default output off.
                    if first_script && self.pos == 1 && self.peek() == Some(b'n') {
                        quiet = true;
                    }
                    while let Some(byte) = self.inchar() {
                        if byte == b'\n' {
                            break;
                        }
                    }
                    continue;
                }
                b'v' => {
                    let label = self.read_label();
                    let version = if label.is_empty() {
                        "4.0"
                    } else {
                        std::str::from_utf8(&label).unwrap_or_default()
                    };
                    if version_is_newer(version, SED_VERSION) {
                        return Err(self.error("expected newer version of sed"));
                    }
                    continue;
                }
                b's' => {
                    let Some(delimiter) = self.inchar() else {
                        return Err(self.error("unterminated `s' command"));
                    };
                    let pattern = self.match_slash(delimiter, true, "unterminated `s' command")?;
                    let replacement =
                        self.match_slash(delimiter, false, "unterminated `s' command")?;
                    let (global, print, case_insensitive, nth) = self.mark_subst_opts()?;
                    // Translate the BRE/ERE first; prepending (?i) before
                    // translation would escape the inline flag into a literal.
                    // Both dialects go through the fancy-regex paths so back
                    // references work like GNU's.
                    let translated = if self.extended {
                        bre::to_regex_ere_fancy(&String::from_utf8_lossy(&pattern))
                    } else {
                        bre::to_regex_fancy(&String::from_utf8_lossy(&pattern))
                    }
                    .map_err(|e| format!("{}: {e}", self.prefix()))?;
                    let re = self.compile_regex_translated(&translated, case_insensitive)?;

                    CmdKind::Substitute {
                        re,
                        replacement,
                        global,
                        print,
                        nth,
                    }
                }
                b'y' => {
                    let Some(delimiter) = self.inchar() else {
                        return Err(self.error("unterminated `y' command"));
                    };
                    let from = self.match_slash(delimiter, false, "unterminated `y' command")?;
                    let from = self.normalize_text(&from)?;
                    let to = self.match_slash(delimiter, false, "unterminated `y' command")?;
                    let to = self.normalize_text(&to)?;
                    if from.len() != to.len() {
                        return Err(self.error("strings for `y' command are different lengths"));
                    }
                    self.read_end_of_cmd()?;
                    CmdKind::Translit { from, to }
                }
                b'a' | b'i' | b'c' => {
                    // GNU: `a\` + newline starts a block of text lines; any
                    // other character starts a one-line text that runs to the
                    // end of the line (`;` included). Leading blanks are
                    // skipped. Nothing at all is an error; a lone backslash
                    // at the end of the script gives empty text.
                    let lead = match self.in_nonblank() {
                        None => return Err(self.error("expected \\ after `a', `c' or `i'")),
                        Some(b'\\') => self.inchar(),
                        Some(_) => {
                            self.pos -= 1;
                            Some(b'\n')
                        }
                    };
                    let kind = match cmd {
                        b'a' => CmdKind::Append(Vec::new()),
                        b'i' => CmdKind::Insert(Vec::new()),
                        _ => CmdKind::Change(Vec::new()),
                    };
                    let target = commands.len();
                    commands.push(Command {
                        addr1,
                        addr2,
                        negated,
                        kind,
                    });
                    let mut text = PendingText {
                        buf: Vec::new(),
                        target,
                    };
                    if self.read_text(&mut text, lead) {
                        let normalized = self.normalize_text(&text.buf)?;
                        set_text(commands, target, normalized);
                    } else {
                        *pending = Some(text);
                    }
                    continue;
                }
                b'q' => {
                    if addr2.is_some() {
                        return Err(self.error("command only uses one address"));
                    }
                    // GNU: `q N` sets the exit status.
                    let code = match self.in_nonblank() {
                        Some(digit) if digit.is_ascii_digit() => self.in_integer(Some(digit)) as u8,
                        other => {
                            if other.is_some() {
                                self.pos -= 1;
                            }
                            0
                        }
                    };
                    self.read_end_of_cmd()?;
                    CmdKind::Quit(code)
                }
                b'p' => {
                    self.read_end_of_cmd()?;
                    CmdKind::Print
                }
                b'd' => {
                    self.read_end_of_cmd()?;
                    CmdKind::Delete
                }
                b'z' => {
                    self.read_end_of_cmd()?;
                    CmdKind::Clear
                }
                other => {
                    let mut message = b"unknown command: `".to_vec();
                    message.push(other);
                    message.push(b'\'');
                    return Err(format!(
                        "{}: {}",
                        self.location(),
                        String::from_utf8_lossy(&message)
                    ));
                }
            };
            commands.push(Command {
                addr1,
                addr2,
                negated,
                kind,
            });
        }
        Ok(quiet)
    }

    /// `sed: -e expression #N` or `sed: file NAME line L` without the
    /// character position, for regex compiler errors.
    fn prefix(&self) -> String {
        match self.origin {
            Origin::Expression(number) => format!("sed: -e expression #{number}"),
            Origin::File(name) => format!("sed: file {name}"),
        }
    }

    fn compile_regex(&self, pattern: &[u8], case_insensitive: bool) -> Result<Regex, String> {
        let source = String::from_utf8_lossy(pattern).into_owned();
        let translated = if self.extended {
            bre::to_regex_ere_fancy(&source)
        } else {
            bre::to_regex_fancy(&source)
        }
        .map_err(|e| format!("{}: {e}", self.prefix()))?;
        self.compile_regex_translated(&translated, case_insensitive)
    }

    fn compile_regex_translated(
        &self,
        translated: &str,
        case_insensitive: bool,
    ) -> Result<Regex, String> {
        let source = if case_insensitive {
            format!("(?i){translated}")
        } else {
            translated.to_string()
        };
        Regex::new(&source).map_err(|e| format!("{}: invalid BRE: {e}", self.prefix()))
    }
}

/// GNU `convert_number`: the `\d`, `\o` or `\x` value that starts at the
/// letter `raw[at]`. Up to three digits are read (two for `\x`) and a
/// missing number yields the letter itself. Returns the byte and the
/// position after the escape.
fn convert_number(raw: &[u8], at: usize, base: u32) -> (u8, usize) {
    let mut value = 0u32;
    let mut max = 1u32;
    let mut pos = at + 1;
    while pos < raw.len() && max <= 255 {
        let digit = match raw[pos] {
            byte @ b'0'..=b'9' => u32::from(byte - b'0'),
            byte @ b'a'..=b'f' => u32::from(byte - b'a' + 10),
            _ => break,
        };
        if digit >= base {
            break;
        }
        value = value * base + digit;
        pos += 1;
        max *= base;
    }
    if pos == at + 1 {
        (raw[at], pos)
    } else {
        (value as u8, pos)
    }
}

/// Store the text of the a/i/c command at `target`.
fn set_text(commands: &mut [Command], target: usize, text: Vec<u8>) {
    match &mut commands[target].kind {
        CmdKind::Append(current) | CmdKind::Insert(current) | CmdKind::Change(current) => {
            *current = text;
        }
        _ => {}
    }
}

/// Compile every script source (in command-line order) into one command
/// list. Returns the commands and whether quiet mode was requested
/// (`-n` or a leading `#n`), or the exit status for an unreadable `-f` file.
fn compile_scripts(
    scripts: &[ScriptArg],
    extended: bool,
    quiet: bool,
) -> Result<(Vec<Command>, bool), ExitCode> {
    let mut commands: Vec<Command> = Vec::new();
    let mut pending: Option<PendingText> = None;
    let mut quiet = quiet;
    let mut expression_number = 0usize;

    for (index, script) in scripts.iter().enumerate() {
        let (text, origin) = match script {
            ScriptArg::Expression(expression) => {
                expression_number += 1;
                (expression.clone(), Origin::Expression(expression_number))
            }
            ScriptArg::File(name) => match read_script_file(name) {
                Ok(text) => (text, Origin::File(name.clone())),
                Err(message) => {
                    eprintln!("{message}");
                    return Err(ExitCode::from(EXIT_SCRIPT_UNREADABLE));
                }
            },
        };
        let mut parser = ExprParser::new(&text, &origin, extended);
        match parser.compile_program(&mut commands, &mut pending, index == 0) {
            Ok(requested) => quiet |= requested,
            Err(message) => {
                eprintln!("{message}");
                return Err(ExitCode::FAILURE);
            }
        }
    }
    // The last command may be an a/i/c whose text never closed; GNU keeps
    // what was collected, without normalizing it.
    if let Some(text) = pending {
        set_text(&mut commands, text.target, text.buf);
    }
    Ok((commands, quiet))
}

/// Read a `-f` script file. Like GNU sed on Windows (text mode), CRLF line
/// endings become LF. `-` reads the script from stdin.
fn read_script_file(name: &str) -> Result<String, String> {
    let bytes = if name == "-" {
        let mut bytes = Vec::new();
        io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|e| format!("sed: can't read {name}: {}", io_message(&e)))?;
        bytes
    } else {
        fs::read(name).map_err(|e| {
            format!(
                "sed: couldn't open file {name}: {}",
                open_message(Path::new(name), &e)
            )
        })?
    };
    let mut text = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
            index += 1;
        }
        text.push(bytes[index]);
        index += 1;
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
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

/// GNU reports ENAMETOOLONG for a path component beyond the file system's
/// 255-character limit.
fn name_too_long(name: &str) -> bool {
    name.split(['/', '\\'])
        .any(|component| component.encode_utf16().count() > 255)
}

/// The message for a file that could not be opened: GNU reports
/// ENAMETOOLONG for a path component beyond the file system's
/// 255-character limit, where Windows itself answers ENOENT.
fn open_message(name: &Path, error: &std::io::Error) -> String {
    if name_too_long(&name.to_string_lossy()) {
        "File name too long".to_string()
    } else {
        io_message(error)
    }
}

/// `sed: can't read NAME: MESSAGE` for an input file that could not be
/// opened.
fn read_error(file: &Path, error: &std::io::Error) -> String {
    format!(
        "sed: can't read {}: {}",
        file.display(),
        open_message(file, error)
    )
}

/// GNU `strverscmp` on dotted versions, reduced to the numeric case: digit
/// runs compare by value, a leading zero makes them fractional, and other
/// characters compare as bytes.
fn version_is_newer(candidate: &str, reference: &str) -> bool {
    let mut left = candidate.as_bytes();
    let mut right = reference.as_bytes();
    loop {
        let Some((&l, l_rest)) = left.split_first() else {
            return false;
        };
        let Some((&r, r_rest)) = right.split_first() else {
            return true;
        };
        if l.is_ascii_digit() && r.is_ascii_digit() {
            let (l_num, l_rest) = split_digits(l_rest, l);
            let (r_num, r_rest) = split_digits(r_rest, r);
            left = l_rest;
            right = r_rest;
            if l_num != r_num {
                return version_digits_greater(&l_num, &r_num);
            }
        } else if l != r {
            return l > r;
        } else {
            left = l_rest;
            right = r_rest;
        }
    }
}

/// The digit run starting at `first`, as a string.
fn split_digits(mut rest: &[u8], first: u8) -> (Vec<u8>, &[u8]) {
    let mut digits = vec![first];
    while let Some((&byte, tail)) = rest.split_first() {
        if !byte.is_ascii_digit() {
            break;
        }
        digits.push(byte);
        rest = tail;
    }
    (digits, rest)
}

/// Compare two digit runs the strverscmp way: integers by value (length,
/// then digits), fractions (a leading zero) digit by digit.
fn version_digits_greater(left: &[u8], right: &[u8]) -> bool {
    let fractional = |digits: &[u8]| digits.first() == Some(&b'0');
    if fractional(left) || fractional(right) {
        for (&l, &r) in left.iter().zip(right.iter()) {
            if l != r {
                return l > r;
            }
        }
        return left.len() > right.len();
    }
    if left.len() != right.len() {
        return left.len() > right.len();
    }
    left > right
}

// ---------- substitution ----------

/// Apply one `s` command: replace the `nth`-th match (or it and every later
/// match with `g`), expand
/// `&` and `\1`-`\9` in the replacement, and report whether anything
/// changed (for the `p` flag).
fn apply_substitute(
    pattern_space: &[u8],
    re: &Regex,
    replacement: &[u8],
    global: bool,
    nth: u32,
) -> (Vec<u8>, bool) {
    let mut out: Vec<u8> = Vec::with_capacity(pattern_space.len());
    let mut last_end = 0usize;
    let mut count = 0u32;
    let mut changed = false;

    // fancy-regex yields a Result per match; a runtime error (e.g. the
    // backtracking limit) ends matching like no further match.
    let mut matches = re.captures_iter(pattern_space);
    while let Some(Ok(captures)) = matches.next() {
        count += 1;
        let whole = captures.get(0).unwrap();
        // A number selects the Nth match; with `g` GNU replaces it and
        // every later match.
        if count < nth || (!global && count > nth) {
            continue;
        }
        out.extend_from_slice(&pattern_space[last_end..whole.start()]);
        expand_replacement(&captures, replacement, &mut out);
        last_end = whole.end();
        changed = true;
    }
    out.extend_from_slice(&pattern_space[last_end..]);
    (out, changed)
}

/// Expand the replacement text: `&` inserts the whole match, `\1`-`\9`
/// insert groups, `\\` and `\&` escape themselves, `\n`/`\t`/`\r` emit
/// control characters like GNU sed, and any other `\x` yields `x`.
fn expand_replacement(
    captures: &ruxcmd_core::fancy_regex::Captures<'_, [u8]>,
    replacement: &[u8],
    out: &mut Vec<u8>,
) {
    let mut i = 0;
    while i < replacement.len() {
        match replacement[i] {
            b'&' => {
                out.extend_from_slice(captures.get(0).unwrap().as_bytes());
                i += 1;
            }
            b'\\' => {
                i += 1;
                match replacement.get(i) {
                    Some(b'&') => {
                        out.push(b'&');
                        i += 1;
                    }
                    Some(b'\\') => {
                        out.push(b'\\');
                        i += 1;
                    }
                    Some(b'n') => {
                        out.push(b'\n');
                        i += 1;
                    }
                    Some(b't') => {
                        out.push(b'\t');
                        i += 1;
                    }
                    Some(b'r') => {
                        out.push(b'\r');
                        i += 1;
                    }
                    Some(n @ b'1'..=b'9') => {
                        if let Some(group) = captures.get((n - b'0') as usize) {
                            out.extend_from_slice(group.as_bytes());
                        }
                        i += 1;
                    }
                    Some(other) => {
                        out.push(*other);
                        i += 1;
                    }
                    None => {
                        out.push(b'\\');
                    }
                }
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
}

// ---------- execution ----------

/// GNU's output model: a line written without its newline leaves a
/// "missing newline" pending. It is written before the next output (a/i/c
/// text, the first line of the next file) but not at the end of the output,
/// so an input that lacks a final newline still lacks one.
struct LineWriter<W: Write> {
    inner: W,
    missing_newline: bool,
}

impl<W: Write> LineWriter<W> {
    /// `output_line`: write `text`, then `\n` when `terminated`.
    fn write_line(&mut self, text: &[u8], terminated: bool) -> io::Result<()> {
        self.write_missing_newline()?;
        self.inner.write_all(text)?;
        if terminated {
            self.inner.write_all(b"\n")?;
        } else {
            self.missing_newline = true;
        }
        Ok(())
    }

    /// `output_missing_newline`.
    fn write_missing_newline(&mut self) -> io::Result<()> {
        if self.missing_newline {
            self.inner.write_all(b"\n")?;
            self.missing_newline = false;
        }
        Ok(())
    }

    /// GNU `dump_append_queue`. An empty queue writes nothing: GNU only
    /// calls it when an entry is queued, so a pending missing newline stays
    /// pending.
    fn write_appends(&mut self, texts: &[&[u8]]) -> io::Result<()> {
        if texts.is_empty() {
            return Ok(());
        }
        self.write_missing_newline()?;
        for text in texts {
            self.inner.write_all(text)?;
        }
        Ok(())
    }
}

/// Per-stream execution state: the line counter and, for every command, the
/// range state plus the end line computed when a `+K`/`~M` range opened.
struct Stream<'a> {
    commands: &'a [Command],
    quiet: bool,
    range_state: Vec<RangeState>,
    range_end: Vec<u64>,
    line_num: u64,
}

impl<'a> Stream<'a> {
    fn new(commands: &'a [Command], quiet: bool) -> Self {
        Stream {
            commands,
            quiet,
            range_state: vec![RangeState::Inactive; commands.len()],
            range_end: vec![0; commands.len()],
            line_num: 0,
        }
    }

    /// Apply the script to one input stream. `lines` yields each line with a
    /// flag telling whether it ended with a newline; `last_input` says no
    /// later input follows this stream (so the last line is `$`). Returns
    /// false when `q` ended the run; `exit_code` receives the status of `q N`.
    fn run(
        &mut self,
        lines: impl IntoIterator<Item = (Vec<u8>, bool)>,
        out: &mut LineWriter<impl Write>,
        exit_code: &mut u8,
        last_input: bool,
    ) -> io::Result<bool> {
        let mut lines = lines.into_iter().peekable();
        while let Some((mut pattern_space, terminated)) = lines.next() {
            self.line_num += 1;
            let line = LineInfo {
                number: self.line_num,
                is_last: last_input && lines.peek().is_none(),
            };
            // GNU queues `a` text and writes it before the next line is
            // read, even under `-n` or after `d`.
            let mut appends: Vec<&[u8]> = Vec::new();
            let mut deleted = false;
            for (index, command) in self.commands.iter().enumerate() {
                let selected = command.selected(
                    &mut self.range_state[index],
                    &mut self.range_end[index],
                    &pattern_space,
                    line,
                );
                if selected == command.negated {
                    continue;
                }
                match &command.kind {
                    CmdKind::Substitute {
                        re,
                        replacement,
                        global,
                        print,
                        nth,
                    } => {
                        let (next, changed) =
                            apply_substitute(&pattern_space, re, replacement, *global, *nth);
                        pattern_space = next;
                        if *print && changed {
                            out.write_line(&pattern_space, terminated)?;
                        }
                    }
                    CmdKind::Translit { from, to } => {
                        pattern_space = pattern_space
                            .iter()
                            .map(|byte| match from.iter().position(|f| f == byte) {
                                Some(i) => to[i],
                                None => *byte,
                            })
                            .collect();
                    }
                    CmdKind::Print => out.write_line(&pattern_space, terminated)?,
                    // GNU starts the next cycle at once; later commands on
                    // this line are skipped.
                    CmdKind::Delete => {
                        deleted = true;
                        break;
                    }
                    CmdKind::Append(text) => appends.push(text),
                    // The text of `i` ends with its newline; GNU writes all
                    // but that byte and then adds it back.
                    CmdKind::Insert(text) => {
                        if !text.is_empty() {
                            out.write_missing_newline()?;
                            out.inner.write_all(text)?;
                        }
                    }
                    CmdKind::Change(text) => {
                        // GNU writes the text unless the range is still
                        // open (then the line that ends the range writes it
                        // once), even under `-n`, and starts the next cycle.
                        if self.range_state[index] != RangeState::Active && !text.is_empty() {
                            out.write_missing_newline()?;
                            out.inner.write_all(text)?;
                        }
                        deleted = true;
                        break;
                    }
                    CmdKind::Clear => pattern_space.clear(),
                    CmdKind::Quit(code) => {
                        *exit_code = *code;
                        if !self.quiet {
                            out.write_line(&pattern_space, terminated)?;
                        }
                        // Unlike the cycle end, `q` dumps the queue even when
                        // it is empty, which writes a pending missing newline.
                        out.write_missing_newline()?;
                        out.write_appends(&appends)?;
                        return Ok(false);
                    }
                }
            }
            if !deleted && !self.quiet {
                out.write_line(&pattern_space, terminated)?;
            }
            out.write_appends(&appends)?;
        }
        Ok(true)
    }
}

/// Split input into lines with a flag telling whether each one ended with a
/// newline; a final chunk without a newline is still a line (any `\r` stays
/// part of the line so CRLF survives).
fn lines_of(data: &[u8]) -> Vec<(Vec<u8>, bool)> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (index, byte) in data.iter().enumerate() {
        if *byte == b'\n' {
            lines.push((data[start..index].to_vec(), true));
            start = index + 1;
        }
    }
    if start < data.len() {
        lines.push((data[start..].to_vec(), false));
    }
    lines
}

/// `-i`: rewrite one file in place through a temp file + rename. Every file
/// is its own stream (GNU implies `-s` with `-i`).
fn edit_file(commands: &[Command], quiet: bool, file: &Path, suffix: &str) -> Result<(), String> {
    let data = fs::read(file).map_err(|e| read_error(file, &e))?;

    // Path::new("..").file_name() is None — report it instead of panicking.
    let name = match file.file_name() {
        Some(name) => name.to_os_string(),
        None => {
            return Err(format!(
                "sed: cannot edit in place: {}: no file name component",
                file.display()
            ));
        }
    };

    if !suffix.is_empty() {
        let mut backup_name = name.clone();
        backup_name.push(suffix);
        let backup = file.with_file_name(backup_name);
        fs::copy(file, &backup)
            .map_err(|e| format!("sed: can't create backup {}: {}", backup.display(), e))?;
    }

    // Write the edited content to a temp file next to the target and
    // rename it over the original, so a failed write never truncates it.
    let temp = file.with_file_name(format!(
        ".{}.sed-tmp-{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    let mut exit_code = 0u8;
    let written = (|| -> io::Result<()> {
        let tmp = fs::File::create(&temp)?;
        let mut out = LineWriter {
            inner: BufWriter::new(tmp),
            missing_newline: false,
        };
        let mut stream = Stream::new(commands, quiet);
        stream.run(lines_of(&data), &mut out, &mut exit_code, true)?;
        out.inner.flush()?;
        drop(out);
        fs::rename(&temp, file)?;
        Ok(())
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written.map_err(|e| format!("sed: {}: {}", file.display(), e))
}

fn main() -> ExitCode {
    let args = cli::parse_args();

    // -e/-f scripts in command-line order; without any, the first positional
    // argument is the script and the rest are the files (GNU `sed 's/a/b/' file`).
    let (scripts, files): (Vec<ScriptArg>, Vec<PathBuf>) = if args.scripts.is_empty() {
        match args.operands.split_first() {
            Some((script, rest)) => (
                vec![ScriptArg::Expression(script.clone())],
                rest.iter().map(PathBuf::from).collect(),
            ),
            None => (Vec::new(), Vec::new()),
        }
    } else {
        (
            args.scripts.clone(),
            args.operands.iter().map(PathBuf::from).collect(),
        )
    };

    if scripts.is_empty() {
        eprintln!("sed: no expression given");
        return ExitCode::FAILURE;
    }

    // Parse every script up front so nothing is processed on a bad command.
    let (commands, quiet) = match compile_scripts(&scripts, args.extended, args.quiet) {
        Ok(compiled) => compiled,
        Err(code) => return code,
    };

    let mut exit_code = 0u8;
    let mut bad_input = false;
    let stdout = io::stdout();
    let mut out = LineWriter {
        inner: BufWriter::new(stdout.lock()),
        missing_newline: false,
    };

    if let Some(suffix) = args.in_place.as_deref() {
        for file in &files {
            if let Err(message) = edit_file(&commands, quiet, file, suffix) {
                eprintln!("{message}");
                bad_input = true;
            }
        }
    } else if files.is_empty() {
        let mut data = Vec::new();
        if let Err(e) = io::stdin().read_to_end(&mut data) {
            eprintln!("sed: read error on stdin: {e}");
            return ExitCode::FAILURE;
        }
        if let Err(e) =
            Stream::new(&commands, quiet).run(lines_of(&data), &mut out, &mut exit_code, true)
        {
            eprintln!("sed: write error on stdout: {e}");
            bad_input = true;
        }
    } else {
        // With `-s` every file is its own stream (line numbers and ranges
        // restart); otherwise all files form one continuous stream and `$`
        // is the last line of the last file that has data.
        let mut keep_going = true;
        let mut stream = Stream::new(&commands, quiet);
        for (index, file) in files.iter().enumerate() {
            if !keep_going {
                break;
            }
            let data = match fs::read(file) {
                Ok(data) => data,
                Err(e) => {
                    eprintln!("{}", read_error(file, &e));
                    bad_input = true;
                    continue;
                }
            };
            // `$` is the last line of every file with `-s`, otherwise of the
            // last file that has data.
            let last_input = args.separate
                || files[index + 1..].iter().all(|later| {
                    fs::metadata(later)
                        .map(|meta| meta.len() == 0)
                        .unwrap_or(true)
                });
            let result = stream.run(lines_of(&data), &mut out, &mut exit_code, last_input);
            match result {
                Ok(true) => {}
                Ok(false) => keep_going = false,
                Err(e) => {
                    eprintln!("sed: write error on stdout: {e}");
                    bad_input = true;
                    keep_going = false;
                }
            }
            if args.separate {
                stream = Stream::new(&commands, quiet);
            }
        }
    }
    if let Err(e) = out.inner.flush() {
        eprintln!("sed: write error on stdout: {e}");
        bad_input = true;
    }

    if bad_input {
        ExitCode::from(EXIT_BAD_INPUT)
    } else {
        ExitCode::from(exit_code)
    }
}
