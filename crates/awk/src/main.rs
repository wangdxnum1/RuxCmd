mod cli;

use clap::Parser;
use regex::Regex;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};

/// Separator between an array name and its element key inside the variable
/// store, so arrays cannot collide with scalar variables.
const ARRAY_SEP: &str = "\u{1}";

/// An open `getline < file` source. GNU awk keeps the descriptor open until
/// `close(file)`, so records are pulled on demand instead of preloading the
/// whole file; memory stays bounded by one line.
struct GetlineSource {
    reader: BufReader<File>,
    read_state: ReadState,
}

type GetlineSources = std::cell::RefCell<HashMap<String, GetlineSource>>;

enum OutHandle {
    File(std::fs::File),
    Stdout(std::io::Stdout),
    Stderr(std::io::Stderr),
    Pipe(std::process::Child),
}

impl OutHandle {
    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        match self {
            OutHandle::File(f) => f.write_all(bytes).map_err(|e| e.to_string()),
            OutHandle::Stdout(s) => s.write_all(bytes).map_err(|e| e.to_string()),
            OutHandle::Stderr(s) => s.write_all(bytes).map_err(|e| e.to_string()),
            OutHandle::Pipe(c) => c
                .stdin
                .as_mut()
                .ok_or_else(|| "pipe stdin already closed".to_string())?
                .write_all(bytes)
                .map_err(|e| e.to_string()),
        }
    }

    fn flush(&mut self) -> Result<(), String> {
        use std::io::Write;
        match self {
            OutHandle::File(f) => f.flush().map_err(|e| e.to_string()),
            OutHandle::Stdout(s) => s.flush().map_err(|e| e.to_string()),
            OutHandle::Stderr(s) => s.flush().map_err(|e| e.to_string()),
            OutHandle::Pipe(_) => Ok(()),
        }
    }

    /// Close the handle, returning the command's exit status for pipes.
    fn close(&mut self) -> Option<i32> {
        if let OutHandle::Pipe(c) = self {
            c.stdin.take();
            c.wait().ok().and_then(|status| status.code())
        } else {
            None
        }
    }
}

/// One running `cmd | getline` producer. Keyed by the command string so
/// repeated getlines reuse the same process and advance line by line.
struct PipeInput {
    child: std::process::Child,
    reader: std::io::BufReader<std::process::ChildStdout>,
    read_state: ReadState,
    lines_read: usize,
    exit_status: Option<i32>,
}

/// A `|&` child with both directions open.
struct CoProcess {
    child: std::process::Child,
    writer: Option<std::process::ChildStdin>,
    read_state: ReadState,
    reader: std::io::BufReader<std::process::ChildStdout>,
    lines_read: usize,
    exit_status: Option<i32>,
}

/// `cmd.exe` exit codes for an unknown command: `cmd /C` reports 1, while
/// some interactive shells report 9009.
const CMD_COMMAND_NOT_FOUND: [i32; 2] = [1, 9009];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RedirectMode {
    Truncate,
    Append,
    Pipe,
    /// `|&`: one child process used for both writing and reading.
    CoProcess,
}

/// User-defined function: parameter names plus the body tokens.
type UserFunction = (Vec<String>, Vec<Token>);

thread_local! {
    /// Open print-redirection targets by destination name (GNU semantics:
    /// a target opened once stays open and subsequent writes append).
    static REDIRECTS: std::cell::RefCell<HashMap<String, OutHandle>> =
        std::cell::RefCell::new(HashMap::new());
    /// User-defined functions: name -> (parameters, body tokens).
    /// Installed once at parse time; fixed for the program duration.
    static FUNCTIONS: std::cell::RefCell<HashMap<String, UserFunction>> =
        std::cell::RefCell::new(HashMap::new());
    /// The value of the most recent `return` inside a user function body.
    static GETLINE_SOURCES: GetlineSources =
        std::cell::RefCell::new(HashMap::new());
    /// Open `cmd | getline` pipes, keyed by the command string.
    static PIPE_INPUTS: std::cell::RefCell<HashMap<String, PipeInput>> =
        std::cell::RefCell::new(HashMap::new());
    /// Open `|&` coprocesses, keyed by the command string.
    static COPROCESSES: std::cell::RefCell<HashMap<String, CoProcess>> =
        std::cell::RefCell::new(HashMap::new());
    static RETURN_VALUE: std::cell::RefCell<Value> =
        const { std::cell::RefCell::new(Value::Str(String::new())) };
    /// Recursion guard for user function calls.
    static CALL_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

const MAX_CALL_DEPTH: u32 = 512;

#[derive(Debug, Clone)]
enum PrintDest {
    Target(String, RedirectMode),
}

/// Collect print/printf arguments, splitting off a trailing output
/// redirection (`> file`, `>> file`, `| command`) if present.
fn collect_print_args(
    tokens: &[Token],
    start: usize,
    vars: &mut HashMap<String, String>,
) -> (Vec<Value>, usize, Option<PrintDest>) {
    let mut depth = 0usize;
    let mut redir_at: Option<(usize, RedirectMode)> = None;
    let mut j = start;
    while j < tokens.len() {
        match tokens.get(j) {
            Some(Token::LParen) => depth += 1,
            Some(Token::RParen) => depth = depth.saturating_sub(1),
            Some(Token::Op(op)) if depth == 0 && matches!(op.as_str(), ">" | ">>" | "|" | "|&") => {
                let mode = match op.as_str() {
                    ">>" => RedirectMode::Append,
                    "|" => RedirectMode::Pipe,
                    "|&" => RedirectMode::CoProcess,
                    _ => RedirectMode::Truncate,
                };
                redir_at = Some((j, mode));
                break;
            }
            Some(t)
                if depth == 0
                    && matches!(
                        t,
                        Token::Semicolon
                            | Token::If
                            | Token::Else
                            | Token::Print
                            | Token::Printf
                            | Token::Next
                            | Token::Begin
                            | Token::End
                            | Token::Action(_)
                    ) =>
            {
                break;
            }
            _ => {}
        }
        j += 1;
    }

    let Some((redir_index, mode)) = redir_at else {
        let (args, next) = collect_args(tokens, start, false, vars);
        return (args, next, None);
    };

    let dest_end = expr_end(tokens, redir_index + 1);
    let dest_tokens = &tokens[redir_index + 1..dest_end];
    let dest_expr = if dest_tokens.is_empty() {
        None
    } else {
        Some(eval_tokens(dest_tokens, vars).to_str())
    };

    let mut args: Vec<Value> = Vec::new();
    let mut seg = start;
    let mut k = start;
    while k < redir_index {
        if matches!(tokens.get(k), Some(Token::Comma)) && depth == 0 {
            if seg < k {
                args.push(eval_tokens(&tokens[seg..k], vars));
            }
            seg = k + 1;
        }
        if matches!(tokens.get(k), Some(Token::LParen)) {
            depth += 1;
        }
        if matches!(tokens.get(k), Some(Token::RParen)) {
            depth = depth.saturating_sub(1);
        }
        k += 1;
    }
    if seg < redir_index {
        args.push(eval_tokens(&tokens[seg..redir_index], vars));
    }

    let dest = dest_expr.map(|d| match mode {
        RedirectMode::Pipe => PrintDest::Target(d, RedirectMode::Pipe),
        m => PrintDest::Target(d, m),
    });
    (args, redir_index.max(start), dest)
}

fn dest_mode(dest: &PrintDest) -> RedirectMode {
    let PrintDest::Target(_, mode) = dest;
    *mode
}

/// Write one print/printf result to the resolved destination.
fn write_output(text: &str, add_newline: bool, dest: Option<&PrintDest>) {
    let payload = if add_newline {
        format!("{}\n", text)
    } else {
        text.to_string()
    };
    let result = match dest {
        None => {
            use std::io::Write;
            let stdout = std::io::stdout();
            let mut lock = stdout.lock();
            lock.write_all(payload.as_bytes())
                .and_then(|()| lock.flush())
                .map_err(|e| e.to_string())
        }
        Some(PrintDest::Target(name, _)) => {
            let mode = dest_mode(dest.unwrap());
            if mode == RedirectMode::CoProcess {
                coprocess_write(name, payload.as_bytes())
            } else {
                REDIRECTS.with(|r| -> Result<(), String> {
                    let mut map = r.borrow_mut();
                    if !map.contains_key(name) {
                        let handle = match name.as_str() {
                            "/dev/stdout" => OutHandle::Stdout(std::io::stdout()),
                            "/dev/stderr" => OutHandle::Stderr(std::io::stderr()),
                            pipe if mode == RedirectMode::Pipe => {
                                let child = std::process::Command::new("cmd")
                                    .args(["/C", pipe])
                                    .stdin(std::process::Stdio::piped())
                                    .spawn()
                                    .map_err(|e| format!("cannot open pipe '{}': {}", pipe, e))?;
                                OutHandle::Pipe(child)
                            }
                            path => {
                                let file = std::fs::OpenOptions::new()
                                    .write(true)
                                    .create(true)
                                    .append(mode == RedirectMode::Append)
                                    .open(path)
                                    .map_err(|e| format!("cannot open '{}': {}", path, e))?;
                                OutHandle::File(file)
                            }
                        };
                        map.insert(name.to_string(), handle);
                    }
                    let handle = map.get_mut(name).unwrap();
                    handle.write(payload.as_bytes())?;
                    handle.flush()
                })
            }
        }
    };
    if let Err(e) = result {
        eprintln!("awk: print redirection failed: {}", e);
    }
}

fn close_redirects(redirects: &mut HashMap<String, OutHandle>) {
    for handle in redirects.values_mut() {
        handle.close();
    }
    redirects.clear();
}

/// Reap every input pipe before the program exits.
fn close_pipe_inputs(pipes: &mut HashMap<String, PipeInput>) {
    for (_, mut pipe) in pipes.drain() {
        let _ = pipe.child.wait();
    }
}

fn spawn_coprocess(cmd: &str) -> Result<CoProcess, String> {
    let mut child = std::process::Command::new("cmd")
        .args(["/C", cmd])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot execute '{}': {}", cmd, e))?;
    let writer = child
        .stdin
        .take()
        .ok_or_else(|| format!("cannot capture stdin of '{}'", cmd))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("cannot capture stdout of '{}'", cmd))?;
    Ok(CoProcess {
        child,
        writer: Some(writer),
        reader: std::io::BufReader::new(stdout),
        read_state: ReadState::default(),
        lines_read: 0,
        exit_status: None,
    })
}

fn coprocess_write(cmd: &str, payload: &[u8]) -> Result<(), String> {
    use std::io::Write;
    COPROCESSES.with(|pipes| {
        let mut map = pipes.borrow_mut();
        if !map.contains_key(cmd) {
            map.insert(cmd.to_string(), spawn_coprocess(cmd)?);
        }
        let pipe = map.get_mut(cmd).expect("coprocess just opened");
        let writer = pipe
            .writer
            .as_mut()
            .ok_or_else(|| format!("coprocess '{}' stdin is closed", cmd))?;
        writer
            .write_all(payload)
            .and_then(|()| writer.flush())
            .map_err(|e| format!("write to '{}' failed: {}", cmd, e))
    })
}

fn coprocess_getline(cmd: &str, rs: &str) -> (Value, String, Option<String>) {
    COPROCESSES.with(|pipes| {
        let mut map = pipes.borrow_mut();
        if !map.contains_key(cmd) {
            match spawn_coprocess(cmd) {
                Ok(pipe) => {
                    map.insert(cmd.to_string(), pipe);
                }
                Err(e) => return (Value::Num(-1.0), String::new(), Some(e)),
            }
        }
        let outcome = {
            let pipe = map.get_mut(cmd).expect("coprocess just opened");
            let kind = rs_kind(rs);
            read_record(&mut pipe.reader, &kind, &mut pipe.read_state)
        };
        let read = match &outcome {
            Ok(Some(_)) => Ok(1usize),
            Ok(None) => Ok(0usize),
            Err(_) => Err(std::io::Error::other("read failed")),
        };
        let line = match outcome {
            Ok(Some(record)) => record.text,
            _ => String::new(),
        };
        match read {
            Ok(0) => {
                let lines_read = map.get(cmd).map(|p| p.lines_read).unwrap_or(0);
                if let Some(pipe) = map.get_mut(cmd) {
                    // EOF means the child closed stdout; release its stdin so
                    // a command that waits for EOF can terminate.
                    pipe.writer.take();
                    if pipe.exit_status.is_none() {
                        pipe.exit_status = pipe.child.wait().ok().and_then(|s| s.code());
                    }
                }
                let status = map.get(cmd).and_then(|p| p.exit_status);
                if lines_read == 0
                    && status.is_some_and(|code| CMD_COMMAND_NOT_FOUND.contains(&code))
                {
                    map.remove(cmd);
                    let message = format!(
                        "cannot execute '{}': command not found (exit {})",
                        cmd,
                        status.unwrap_or(1)
                    );
                    return (Value::Num(-1.0), String::new(), Some(message));
                }
                (Value::Num(0.0), String::new(), None)
            }
            Ok(_) => {
                if let Some(pipe) = map.get_mut(cmd) {
                    pipe.lines_read += 1;
                }
                let text = line.trim_end_matches(['\r', '\n']).to_string();
                (Value::Num(1.0), text, None)
            }
            Err(e) => {
                map.remove(cmd);
                (
                    Value::Num(-1.0),
                    String::new(),
                    Some(format!("getline from '{}': {}", cmd, e)),
                )
            }
        }
    })
}

fn coprocess_pipe_getline(
    cmd: &str,
    target: Option<&str>,
    vars: &mut HashMap<String, String>,
) -> Value {
    let rs = vars.get("RS").cloned().unwrap_or_else(|| {
        "
"
        .to_string()
    });
    let (result, line, errno) = coprocess_getline(cmd, &rs);
    if let Some(message) = errno {
        vars.insert("ERRNO".to_string(), message);
    }
    // gawk leaves the variable and $0 untouched unless the read succeeded.
    if matches!(result, Value::Num(value) if value == 1.0) {
        if let Some(name) = target {
            vars.insert(name.to_string(), line);
        } else {
            install_record(vars, &line);
        }
    }
    result
}

fn close_coprocess(pipe: CoProcess) -> Option<i32> {
    let CoProcess {
        mut child,
        writer,
        reader,
        exit_status,
        ..
    } = pipe;
    drop(writer);
    drop(reader);
    match exit_status {
        Some(code) => Some(code),
        None => child.wait().ok().and_then(|s| s.code()),
    }
}

fn close_coprocesses(pipes: &mut HashMap<String, CoProcess>) {
    for (_, pipe) in pipes.drain() {
        let _ = close_coprocess(pipe);
    }
}

fn call_user_function(
    name: &str,
    args: Vec<Value>,
    vars: &mut HashMap<String, String>,
) -> Option<Value> {
    let (params, body) = FUNCTIONS.with(|f| f.borrow().get(name).cloned())?;
    let depth = CALL_DEPTH.with(|d| d.get());
    if depth >= MAX_CALL_DEPTH {
        return Some(Value::Str(String::new()));
    }
    CALL_DEPTH.with(|d| d.set(depth + 1));
    eprintln!("DBGF name={:?} params={:?} args={:?}", name, params, args);

    // Parameters are dynamic locals: save their current values, bind the
    // arguments, run the body, then restore. Extra params default to "".
    let mut saved: Vec<(String, Option<String>)> = Vec::new();
    for (idx, param) in params.iter().enumerate() {
        saved.push((param.clone(), vars.get(param).cloned()));
        let value = args.get(idx).cloned().unwrap_or(Value::Str(String::new()));
        vars.insert(param.clone(), value.to_str());
    }

    let flow = execute_block(&body, vars);
    let result = if matches!(flow, Flow::Return) {
        RETURN_VALUE.with(|r| r.borrow().clone())
    } else {
        Value::Str(String::new())
    };

    for (param, old) in saved {
        match old {
            Some(v) => {
                vars.insert(param, v);
            }
            None => {
                vars.remove(&param);
            }
        }
    }
    eprintln!("DBGF result={:?}", result);
    CALL_DEPTH.with(|d| d.set(depth));
    Some(result)
}

fn main() {
    let args = cli::Args::parse();

    if args.version {
        println!("awk 0.1.0");
        return;
    }

    let program = if let Some(f) = &args.file {
        let mut content = String::new();
        match File::open(f) {
            Ok(mut file) => {
                if let Err(e) = file.read_to_string(&mut content) {
                    eprintln!("awk: {}: {}", f.display(), e);
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("awk: {}: {}", f.display(), e);
                std::process::exit(1);
            }
        }
        content
    } else if let Some(p) = &args.program {
        p.clone()
    } else {
        eprintln!("awk: missing program");
        std::process::exit(1);
    };

    // Parse once for the whole run: action bodies are stored as pre-tokenized
    // fragments so if/else conditions are evaluated against the original
    // tokens, and BEGIN/END are not re-run per input file.
    let tokens = tokenize(&program);
    let parsed = match parse_program(&tokens) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("awk: {}", msg);
            std::process::exit(1);
        }
    };

    let mut vars: HashMap<String, String> = HashMap::new();
    for (k, v) in &args.vars {
        vars.insert(k.clone(), v.clone());
    }
    vars.insert("FS".to_string(), args.field_separator.clone());
    vars.insert("OFS".to_string(), " ".to_string());
    vars.insert("RS".to_string(), "\n".to_string());
    vars.insert("ORS".to_string(), "\n".to_string());
    vars.insert("NR".to_string(), "0".to_string());
    vars.insert("FNR".to_string(), "0".to_string());
    vars.insert("NF".to_string(), "0".to_string());
    vars.insert("RT".to_string(), String::new());

    // The cursor exists before BEGIN so a BEGIN-stage `getline` reads the
    // first record of the first operand (gawk); a missing file there is fatal.
    MAIN_INPUT.with(|input| {
        *input.borrow_mut() = MainInput::new(&args);
    });

    // BEGINFILE/ENDFILE bodies are installed before BEGIN so a BEGIN-stage
    // getline that opens the first operand still fires BEGINFILE (gawk).
    BEGINFILE_BLOCKS.with(|b| *b.borrow_mut() = parsed.beginfile_actions.clone());
    ENDFILE_BLOCKS.with(|b| *b.borrow_mut() = parsed.endfile_actions.clone());

    // BEGIN runs exactly once, before any input file is read.
    for action in &parsed.begin_actions {
        execute_block(action, &mut vars);
    }
    MAIN_INPUT.with(|input| input.borrow_mut().phase = Phase::Main);

    // The record cursor is shared with `getline` from the main input, so a
    // getline consumes the next record of the same file and can cross into the
    // following input file, exactly like gawk. BEGINFILE/ENDFILE hooks fire
    // between records from inside the cursor.
    while let Some(record) = next_main_event(&mut vars) {
        let line = record.text;
        install_record(&mut vars, &line);
        for (pattern, action) in &parsed.pattern_actions {
            if !match_pattern(pattern, &line, &mut vars) {
                continue;
            }
            let flow = execute_block(action, &mut vars);
            if matches!(flow, Flow::Next | Flow::Nextfile | Flow::Return) {
                break;
            }
        }
    }

    // END runs exactly once, after all input files have been processed.
    for action in &parsed.end_actions {
        execute_block(action, &mut vars);
    }

    // Flush and close any open print-redirection targets, then reap pipes
    // and coprocesses.
    REDIRECTS.with(|r| close_redirects(&mut r.borrow_mut()));
    PIPE_INPUTS.with(|p| close_pipe_inputs(&mut p.borrow_mut()));
    COPROCESSES.with(|p| close_coprocesses(&mut p.borrow_mut()));

    let exit_code = MAIN_INPUT.with(|input| input.borrow().exit_code);
    std::process::exit(exit_code);
}

/// One operand of the main input stream.
enum MainSource {
    Stdin,
    File(std::path::PathBuf),
}

/// Execution phase: BEGIN blocks run before any input file is read; a
/// BEGIN-stage `getline` opens the first operand and a missing file there is
/// fatal (gawk), while main-loop misses warn and continue.
#[derive(PartialEq, Eq, Clone, Copy)]
enum Phase {
    Begin,
    Main,
}

/// Lazily opened main input: only the current file is open and only one record
/// is buffered, so peak memory does not grow with the input size. The main loop
/// and main-input `getline` share this cursor, so `getline` consumes the same
/// records and can cross into the following file, exactly like gawk.
struct MainInput {
    sources: Vec<MainSource>,
    next_source: usize,
    reader: Option<Box<dyn BufRead>>,
    /// Name of the current operand for `FILENAME` ("-": standard input).
    current_name: String,
    read_state: ReadState,
    exit_code: i32,
    phase: Phase,
    /// Set by a `nextfile` statement: drop the reader, still run ENDFILE.
    nextfile_requested: bool,
    /// Set when a BEGINFILE `nextfile` skips a file that never opened: no
    /// ENDFILE for it (gawk).
    skip_endfile: bool,
}

impl MainInput {
    fn empty() -> Self {
        Self {
            sources: Vec::new(),
            next_source: 0,
            reader: None,
            current_name: String::new(),
            read_state: ReadState::default(),
            exit_code: 0,
            phase: Phase::Begin,
            nextfile_requested: false,
            skip_endfile: false,
        }
    }

    fn new(args: &cli::Args) -> Self {
        let sources = if args.files.is_empty() {
            vec![MainSource::Stdin]
        } else {
            args.files
                .iter()
                .map(|path| {
                    if path.to_string_lossy() == "-" {
                        MainSource::Stdin
                    } else {
                        MainSource::File(path.clone())
                    }
                })
                .collect()
        };
        Self {
            sources,
            ..Self::empty()
        }
    }

    /// Open the next operand, resetting `FNR` when the open succeeds (an empty
    /// file still resets it, like gawk). Missing files are reported by the
    /// caller; the BEGINFILE/ENDFILE hooks and the phase decide the outcome.
    fn open_next(&mut self, vars: &mut HashMap<String, String>) -> OpenOutcome {
        while self.next_source < self.sources.len() {
            let source = &self.sources[self.next_source];
            self.next_source += 1;
            let opened: Option<Box<dyn BufRead>> = match source {
                MainSource::Stdin => {
                    self.current_name = "-".to_string();
                    Some(Box::new(BufReader::new(std::io::stdin())))
                }
                MainSource::File(path) => match File::open(path) {
                    Ok(file) => {
                        self.current_name = path.display().to_string();
                        Some(Box::new(BufReader::new(file)))
                    }
                    Err(e) => {
                        self.current_name = path.display().to_string();
                        return OpenOutcome::Failed(self.current_name.clone(), c_error_message(&e));
                    }
                },
            };
            if let Some(reader) = opened {
                self.reader = Some(reader);
                self.skip_endfile = false;
                vars.insert("FNR".to_string(), "0".to_string());
                return OpenOutcome::Opened;
            }
        }
        OpenOutcome::Exhausted
    }
}

enum OpenOutcome {
    Opened,
    Failed(String, String),
    Exhausted,
}

/// How records are split, derived from the current `RS` value at read time
/// (user code may change RS mid-stream, like gawk).
enum RsKind {
    /// RS = "\n": newline-terminated lines, `\r\n` pairs stripped.
    Newline,
    /// RS = one character: records end at that character, which is consumed.
    Literal(Vec<u8>),
    /// RS = longer string: treated as an ERE (gawk extension).
    Regex(regex::Regex),
    /// RS = "": paragraph mode, blank-line separated, trailing newline gone.
    Paragraph,
}

/// gawk reports file errors through strerror text; the localized Windows
/// message would diverge byte-for-byte, so the common codes map to the
/// C library wording.
fn c_error_message(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
        std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
        _ => e.to_string(),
    }
}

fn rs_kind(rs: &str) -> RsKind {
    if rs.is_empty() {
        RsKind::Paragraph
    } else if rs == "\n" {
        RsKind::Newline
    } else if rs.chars().count() == 1 {
        RsKind::Literal(rs.as_bytes().to_vec())
    } else {
        match compile_ere(rs) {
            Ok(re) => RsKind::Regex(re),
            Err(msg) => {
                eprintln!("awk: fatal: {msg}");
                std::process::exit(2);
            }
        }
    }
}

/// One record as read: the text and the matched terminator (gawk's RT).
struct RawRecord {
    text: String,
    rt: String,
}

/// Cross-call read state: bytes accumulated since the last emitted record and
/// the blank-line run count for paragraph mode. One instance per input source.
#[derive(Default)]
struct ReadState {
    raw: Vec<u8>,
    blank_run: usize,
    /// Paragraph mode: whether the last content line ended with a newline
    /// (it counts toward RT when the record ends at EOF).
    paragraph_last_nl: bool,
}

/// Reads one record from `reader` per `kind`. Returns `None` at clean EOF.
/// The regex and paragraph paths are incremental across calls: leftover bytes
/// stay in `state` until a complete record can be emitted. Streaming keeps
/// peak memory bounded by the record length.
fn read_record(
    reader: &mut dyn BufRead,
    kind: &RsKind,
    state: &mut ReadState,
) -> io::Result<Option<RawRecord>> {
    match kind {
        RsKind::Newline => {
            state.raw.clear();
            let mut line = String::new();
            match reader.read_line(&mut line)? {
                0 => Ok(None),
                _ => {
                    let text = line
                        .strip_suffix("\r\n")
                        .or_else(|| line.strip_suffix('\n'))
                        .unwrap_or(&line);
                    Ok(Some(RawRecord {
                        text: text.to_string(),
                        rt: "\n".to_string(),
                    }))
                }
            }
        }
        RsKind::Literal(sep) => {
            state.raw.clear();
            loop {
                let read = reader.read_until(sep[0], &mut state.raw)?;
                if read == 0 {
                    // Trailing data without a terminator keep their bytes,
                    // including any final newline (gawk).
                    return if state.raw.is_empty() {
                        Ok(None)
                    } else {
                        Ok(Some(RawRecord {
                            text: String::from_utf8_lossy(&state.raw).into_owned(),
                            rt: String::new(),
                        }))
                    };
                }
                if state.raw.ends_with(sep.as_slice()) {
                    let split = state.raw.len() - sep.len();
                    let text = String::from_utf8_lossy(&state.raw[..split]).into_owned();
                    let rt = String::from_utf8_lossy(&state.raw[split..]).into_owned();
                    state.raw.clear();
                    return Ok(Some(RawRecord { text, rt }));
                }
                // A multi-byte separator whose prefix matched: keep reading.
            }
        }
        RsKind::Regex(re) => {
            loop {
                // Search the longest valid UTF-8 prefix; a match is emitted
                // only once its bytes are complete.
                let found = {
                    let searchable = match std::str::from_utf8(&state.raw) {
                        Ok(text) => text,
                        Err(e) => {
                            std::str::from_utf8(&state.raw[..e.valid_up_to()]).unwrap_or_default()
                        }
                    };
                    re.find(searchable)
                        .map(|m| (m.start(), m.end(), m.is_empty()))
                };
                if let Some((start, end, is_empty)) = found {
                    if is_empty {
                        // gawk 5.4: an RS that matches empty yields the rest
                        // of the input as one record.
                        let text = String::from_utf8_lossy(&state.raw).into_owned();
                        state.raw.clear();
                        return Ok(Some(RawRecord {
                            text,
                            rt: String::new(),
                        }));
                    }
                    let text = String::from_utf8_lossy(&state.raw[..start]).into_owned();
                    let rt = String::from_utf8_lossy(&state.raw[start..end]).into_owned();
                    state.raw.drain(..end);
                    return Ok(Some(RawRecord { text, rt }));
                }
                let chunk = reader.fill_buf()?;
                if chunk.is_empty() {
                    return if state.raw.is_empty() {
                        Ok(None)
                    } else {
                        let text = String::from_utf8_lossy(&state.raw).into_owned();
                        state.raw.clear();
                        Ok(Some(RawRecord {
                            text,
                            rt: String::new(),
                        }))
                    };
                }
                let len = chunk.len();
                state.raw.extend_from_slice(chunk);
                reader.consume(len);
            }
        }
        RsKind::Paragraph => {
            loop {
                let mut line = String::new();
                let read = reader.read_line(&mut line)?;
                if read == 0 {
                    return if state.raw.is_empty() {
                        Ok(None)
                    } else {
                        // gawk: at EOF the terminator is the last content
                        // line's own newline plus any blank-run newlines.
                        let rt =
                            "\n".repeat(state.blank_run + usize::from(state.paragraph_last_nl));
                        let text = String::from_utf8_lossy(&state.raw).into_owned();
                        state.raw.clear();
                        state.blank_run = 0;
                        state.paragraph_last_nl = false;
                        Ok(Some(RawRecord { text, rt }))
                    };
                }
                let had_nl = line.ends_with('\n');
                let line = line
                    .strip_suffix("\r\n")
                    .or_else(|| line.strip_suffix('\n'))
                    .unwrap_or(&line)
                    .to_string();
                if line.is_empty() {
                    if !state.raw.is_empty() {
                        state.blank_run += 1;
                    }
                    continue;
                }
                if state.blank_run > 0 && !state.raw.is_empty() {
                    // The blank run ended: release the completed record and
                    // start the next one with the current line.
                    let rt = "\n".repeat(state.blank_run + 1);
                    let text = String::from_utf8_lossy(&state.raw).into_owned();
                    state.raw.clear();
                    state.blank_run = 0;
                    state.raw.extend_from_slice(line.as_bytes());
                    state.paragraph_last_nl = had_nl;
                    return Ok(Some(RawRecord { text, rt }));
                }
                if !state.raw.is_empty() {
                    state.raw.push(b'\n');
                }
                state.raw.extend_from_slice(line.as_bytes());
                state.blank_run = 0;
                state.paragraph_last_nl = had_nl;
            }
        }
    }
}

thread_local! {
    /// BEGINFILE action bodies, installed once before the input loop.
    static BEGINFILE_BLOCKS: std::cell::RefCell<Vec<Vec<Token>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// ENDFILE action bodies, installed once before the input loop.
    static ENDFILE_BLOCKS: std::cell::RefCell<Vec<Vec<Token>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// One step of the shared record cursor.
enum MainStep {
    Record(RawRecord),
    /// The current file ended (EOF, `nextfile`, or a read error): run ENDFILE
    /// unless the file never opened or was skipped by BEGINFILE.
    FileEnded,
    /// An operand was opened (or failed): run BEGINFILE with FILENAME set and
    /// ERRNO holding the open error, if any.
    Beginfile(String, Option<String>),
    Done,
}

fn next_main_step(inp: &mut MainInput, vars: &mut HashMap<String, String>) -> MainStep {
    if inp.nextfile_requested {
        inp.nextfile_requested = false;
        inp.reader = None;
        return MainStep::FileEnded;
    }
    loop {
        if inp.reader.is_none() {
            match inp.open_next(vars) {
                OpenOutcome::Opened => {
                    if !BEGINFILE_BLOCKS.with(|b| b.borrow().is_empty()) {
                        return MainStep::Beginfile(inp.current_name.clone(), None);
                    }
                }
                OpenOutcome::Failed(name, error) => {
                    if !BEGINFILE_BLOCKS.with(|b| b.borrow().is_empty()) {
                        return MainStep::Beginfile(name, Some(error));
                    }
                    if inp.phase == Phase::Begin {
                        // gawk: a BEGIN-stage getline hits a missing first
                        // operand as a fatal error.
                        eprintln!("awk: fatal: cannot open file `{name}' for reading: {error}");
                        std::process::exit(2);
                    }
                    eprintln!("awk: {name}: {error}");
                    inp.exit_code = 1;
                    continue;
                }
                OpenOutcome::Exhausted => return MainStep::Done,
            }
        }
        let kind = rs_kind(vars.get("RS").map(String::as_str).unwrap_or("\n"));
        let reader = inp.reader.as_mut().expect("reader opened above");
        match read_record(reader, &kind, &mut inp.read_state) {
            Ok(Some(record)) => {
                account_record(vars);
                vars.insert("RT".to_string(), record.rt);
                vars.insert("FILENAME".to_string(), inp.current_name.clone());
                return MainStep::Record(RawRecord {
                    text: record.text,
                    rt: String::new(),
                });
            }
            Ok(None) => {
                inp.reader = None;
                if inp.skip_endfile {
                    inp.skip_endfile = false;
                    continue;
                }
                return MainStep::FileEnded;
            }
            Err(e) => {
                eprintln!("awk: {e}");
                inp.exit_code = 1;
                inp.reader = None;
                // A read error abandons the file without ENDFILE (gawk would
                // fatal; RuxCmd keeps the established warn-and-continue).
                continue;
            }
        }
    }
}

/// Pulls the next main-input record, firing BEGINFILE/ENDFILE hooks between
/// steps (outside the cursor borrow so hooks may themselves call `getline`).
fn next_main_event(vars: &mut HashMap<String, String>) -> Option<RawRecord> {
    loop {
        let step = MAIN_INPUT.with(|input| next_main_step(&mut input.borrow_mut(), vars));
        match step {
            MainStep::Record(record) => return Some(record),
            MainStep::Done => return None,
            MainStep::Beginfile(name, errno) => {
                vars.insert("FILENAME".to_string(), name.clone());
                vars.insert("ERRNO".to_string(), errno.clone().unwrap_or_default());
                let mut skip = false;
                for action in BEGINFILE_BLOCKS.with(|b| b.borrow().clone()) {
                    let flow = execute_block(&action, vars);
                    if matches!(flow, Flow::Nextfile | Flow::Next) {
                        skip = true;
                        break;
                    }
                }
                if skip {
                    MAIN_INPUT.with(|input| {
                        let mut input = input.borrow_mut();
                        input.reader = None;
                        input.skip_endfile = true;
                        // The `nextfile` statement already raised the shared
                        // flag; do not let it fire a stray ENDFILE for the
                        // skipped file.
                        input.nextfile_requested = false;
                    });
                    continue;
                }
                if let Some(error) = errno {
                    // gawk: with a BEGINFILE rule, an unhandled open error is
                    // fatal instead of the usual warn-and-continue.
                    eprintln!("awk: fatal: cannot open file `{name}' for reading: {error}");
                    std::process::exit(2);
                }
            }
            MainStep::FileEnded => {
                for action in ENDFILE_BLOCKS.with(|b| b.borrow().clone()) {
                    execute_block(&action, vars);
                }
            }
        }
    }
}

/// Advance `NR` and `FNR` by one record. The variables are the source of truth
/// so user assignments such as `FNR = 100` carry over to the next record, as
/// in gawk.
fn account_record(vars: &mut HashMap<String, String>) {
    for name in ["NR", "FNR"] {
        let next = vars
            .get(name)
            .and_then(|value| value.trim().parse::<f64>().ok())
            .unwrap_or(0.0) as i64
            + 1;
        vars.insert(name.to_string(), next.to_string());
    }
}

#[derive(Debug, Clone)]
enum Token {
    /// Braced statement block, kept as pre-tokenized fragments.
    Action(Vec<Token>),
    Begin,
    Beginfile,
    End,
    Endfile,
    Print,
    Printf,
    If,
    Else,
    For,
    While,
    Do,
    Next,
    Nextfile,
    Delete,
    In,
    Getline,
    Function,
    Return,
    Index(String, Vec<Token>),
    LParen,
    RParen,
    Semicolon,
    Comma,
    Assign,
    Var(String),
    Number(f64),
    String(String),
    Op(String),
    Regex(String),
}

fn tokenize(s: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' => continue,
            '{' => {
                let mut action = String::new();
                let mut depth = 1;
                for ch in chars.by_ref() {
                    if ch == '{' {
                        depth += 1;
                    } else if ch == '}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    action.push(ch);
                }
                tokens.push(Token::Action(tokenize(&action)));
            }
            '/' => {
                let mut regex = String::new();
                for ch in chars.by_ref() {
                    if ch == '/' {
                        break;
                    }
                    regex.push(ch);
                }
                tokens.push(Token::Regex(regex));
            }
            '(' => tokens.push(Token::LParen),
            ')' => tokens.push(Token::RParen),
            ';' => tokens.push(Token::Semicolon),
            ',' => tokens.push(Token::Comma),
            '=' => {
                // `==` is a comparison operator; a lone `=` is assignment.
                if chars.peek() == Some(&'=') {
                    chars.next();
                    tokens.push(Token::Op("==".to_string()));
                } else {
                    tokens.push(Token::Assign);
                }
            }
            '+' | '-' | '*' | '<' | '>' | '!' | '&' | '|' => {
                let mut op = String::new();
                op.push(c);
                while let Some(&next) = chars.peek() {
                    if next == '=' || next == '&' || next == '|' || (op == ">" && next == '>') {
                        op.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                // Postfix/prefix increment and decrement.
                if (op == "+" || op == "-") && chars.peek() == Some(&c) {
                    chars.next();
                    op.push(c);
                }
                tokens.push(Token::Op(op));
            }
            '"' => {
                let mut str_val = String::new();
                while let Some(ch) = chars.next() {
                    if ch == '"' {
                        break;
                    } else if ch == '\\' {
                        if let Some(next) = chars.next() {
                            str_val.push(match next {
                                'n' => '\n',
                                't' => '\t',
                                'r' => '\r',
                                '\\' => '\\',
                                '"' => '"',
                                _ => next,
                            });
                        }
                    } else {
                        str_val.push(ch);
                    }
                }
                tokens.push(Token::String(str_val));
            }
            '0'..='9' => {
                let mut num = String::new();
                num.push(c);
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_digit() || next == '.' {
                        num.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                if let Ok(n) = num.parse::<f64>() {
                    tokens.push(Token::Number(n));
                } else {
                    tokens.push(Token::Var(num));
                }
            }
            '$' => {
                let mut var = String::new();
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_alphanumeric() || next == '_' {
                        var.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                tokens.push(Token::Var(format!("${}", var)));
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let mut word = String::new();
                word.push(c);
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_alphanumeric() || next == '_' {
                        word.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                match word.as_str() {
                    "BEGIN" => tokens.push(Token::Begin),
                    "BEGINFILE" => tokens.push(Token::Beginfile),
                    "END" => tokens.push(Token::End),
                    "ENDFILE" => tokens.push(Token::Endfile),
                    "print" => tokens.push(Token::Print),
                    "printf" => tokens.push(Token::Printf),
                    "if" => tokens.push(Token::If),
                    "else" => tokens.push(Token::Else),
                    "for" => tokens.push(Token::For),
                    "while" => tokens.push(Token::While),
                    "do" => tokens.push(Token::Do),
                    "next" => tokens.push(Token::Next),
                    "nextfile" => tokens.push(Token::Nextfile),
                    "delete" => tokens.push(Token::Delete),
                    "getline" => tokens.push(Token::Getline),
                    "function" | "func" => tokens.push(Token::Function),
                    "return" => tokens.push(Token::Return),
                    "in" => tokens.push(Token::In),
                    _ => {
                        // arr[expr] indexes an array element.
                        if chars.peek() == Some(&'[') {
                            chars.next();
                            let mut depth = 1usize;
                            let mut inner = Vec::new();
                            for ch in chars.by_ref() {
                                if ch == '[' {
                                    depth += 1;
                                } else if ch == ']' {
                                    depth -= 1;
                                    if depth == 0 {
                                        break;
                                    }
                                }
                                inner.push(ch);
                            }
                            tokens.push(Token::Index(
                                word,
                                tokenize(&inner.into_iter().collect::<String>()),
                            ));
                            continue;
                        }
                        tokens.push(Token::Var(word))
                    }
                }
            }
            _ => {}
        }
    }

    tokens
}

#[derive(Debug, Clone)]
enum Pattern {
    Always,
    /// `/ERE/` compiled once at parse time (extended regular expressions,
    /// like gawk/mawk).
    Regex(Regex),
    /// Expression pattern (single variable/field reference), evaluated with
    /// awk truthiness: non-zero number, or non-empty string other than "0".
    Expr(Vec<Token>),
}

#[derive(Debug, Clone)]
struct ParsedProgram {
    begin_actions: Vec<Vec<Token>>,
    beginfile_actions: Vec<Vec<Token>>,
    pattern_actions: Vec<(Pattern, Vec<Token>)>,
    endfile_actions: Vec<Vec<Token>>,
    end_actions: Vec<Vec<Token>>,
}

/// gawk rejects `next`/`nextfile` inside BEGIN/BEGINFILE/END/ENDFILE actions
/// at parse time ("`nextfile' used in ENDFILE action").
fn reject_flow_statements(action: &[Token], rule: &str) -> Result<(), String> {
    reject_flow_statements_if(
        action,
        |token| matches!(token, Token::Next | Token::Nextfile),
        rule,
    )
}

fn reject_flow_statements_if(
    action: &[Token],
    reject: impl Fn(&Token) -> bool + Copy,
    rule: &str,
) -> Result<(), String> {
    for token in action {
        if reject(token) {
            let name = match token {
                Token::Next => "next",
                _ => "nextfile",
            };
            return Err(format!("`{name}' used in {rule} action"));
        }
        if let Token::Action(nested) = token {
            reject_flow_statements_if(nested, reject, rule)?;
        }
    }
    Ok(())
}

fn parse_program(tokens: &[Token]) -> Result<ParsedProgram, String> {
    let mut parsed = ParsedProgram {
        begin_actions: Vec::new(),
        beginfile_actions: Vec::new(),
        pattern_actions: Vec::new(),
        endfile_actions: Vec::new(),
        end_actions: Vec::new(),
    };
    FUNCTIONS.with(|f| f.borrow_mut().clear());

    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Function => {
                // function name(param, ...) { body }
                let Some(Token::Var(name)) = tokens.get(i + 1) else {
                    return Err("function: expected a name".to_string());
                };
                let name = name.clone();
                let Some(Token::LParen) = tokens.get(i + 2) else {
                    return Err(format!("function {}: expected '('", name));
                };
                let Some(close) = find_matching_paren(tokens, i + 2) else {
                    return Err(format!("function {}: expected ')'", name));
                };
                let mut params = Vec::new();
                for t in &tokens[i + 3..close] {
                    if let Token::Var(v) = t
                        && !v.starts_with('$')
                    {
                        params.push(v.clone());
                    }
                }
                let Some(Token::Action(body)) = tokens.get(close + 1) else {
                    return Err(format!("function {}: expected '{{'", name));
                };
                FUNCTIONS.with(|f| f.borrow_mut().insert(name.clone(), (params, body.to_vec())));
                i = close + 2;
            }
            Token::Begin => {
                if let Some(Token::Action(a)) = tokens.get(i + 1) {
                    reject_flow_statements(a, "BEGIN")?;
                    parsed.begin_actions.push(a.clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            Token::Beginfile => {
                if let Some(Token::Action(a)) = tokens.get(i + 1) {
                    // gawk allows `nextfile` anywhere in BEGINFILE (it skips
                    // the file); only `next` is rejected.
                    reject_flow_statements_if(
                        a,
                        |token| matches!(token, Token::Next),
                        "BEGINFILE",
                    )?;
                    parsed.beginfile_actions.push(a.clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            Token::Endfile => {
                if let Some(Token::Action(a)) = tokens.get(i + 1) {
                    reject_flow_statements(a, "ENDFILE")?;
                    parsed.endfile_actions.push(a.clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            Token::End => {
                if let Some(Token::Action(a)) = tokens.get(i + 1) {
                    reject_flow_statements(a, "END")?;
                    parsed.end_actions.push(a.clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            Token::Regex(r) => {
                let compiled = compile_ere(r)?;
                if let Some(Token::Action(a)) = tokens.get(i + 1) {
                    parsed
                        .pattern_actions
                        .push((Pattern::Regex(compiled), a.clone()));
                    i += 2;
                } else {
                    // Pattern without an action defaults to `print`.
                    parsed
                        .pattern_actions
                        .push((Pattern::Regex(compiled), vec![Token::Print]));
                    i += 1;
                }
            }
            Token::Var(_) => {
                // Expression pattern: collect tokens up to the action block
                // so forms like `$1 == "a" { ... }` parse as a single rule.
                let end = expr_end(tokens, i);
                let expr: Vec<Token> = tokens[i..end].to_vec();
                if let Some(Token::Action(a)) = tokens.get(end) {
                    parsed
                        .pattern_actions
                        .push((Pattern::Expr(expr), a.clone()));
                    i = end + 1;
                } else {
                    parsed
                        .pattern_actions
                        .push((Pattern::Expr(expr), vec![Token::Print]));
                    i = end;
                }
            }
            Token::Action(a) => {
                parsed.pattern_actions.push((Pattern::Always, a.clone()));
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    Ok(parsed)
}

/// Compile one `/ERE/` pattern; errors surface at parse time like gawk.
fn compile_ere(pattern: &str) -> Result<Regex, String> {
    Regex::new(pattern)
        .map_err(|e| format!("awk: /{}/: invalid regular expression ({})", pattern, e))
}

fn match_pattern(pattern: &Pattern, line: &str, vars: &mut HashMap<String, String>) -> bool {
    match pattern {
        Pattern::Always => true,
        Pattern::Regex(re) => re.is_match(line),
        Pattern::Expr(tokens) => is_truthy(&eval_tokens(tokens, vars)),
    }
}

/// A dynamically typed awk value: numbers keep their numeric form, strings
/// keep their original text (so `print $1` never reformats the field).
#[derive(Debug, Clone)]
enum Value {
    Num(f64),
    Str(String),
}

fn fmt_num(n: f64) -> String {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}

impl Value {
    fn to_num(&self) -> f64 {
        match self {
            Value::Num(n) => *n,
            Value::Str(s) => s.trim().parse::<f64>().unwrap_or(0.0),
        }
    }

    fn to_str(&self) -> String {
        match self {
            Value::Num(n) => fmt_num(*n),
            Value::Str(s) => s.clone(),
        }
    }

    /// awk truthiness: a non-zero number, or a non-empty string that is
    /// not "0" (fields and variables are treated as numeric strings).
    fn is_truthy(&self) -> bool {
        match self {
            Value::Num(n) => *n != 0.0,
            Value::Str(s) => !s.is_empty() && s != "0",
        }
    }
}

fn is_truthy(v: &Value) -> bool {
    v.is_truthy()
}

fn num_str(v: &Value) -> Option<f64> {
    match v {
        Value::Num(n) => Some(*n),
        Value::Str(s) => s.trim().parse::<f64>().ok(),
    }
}

/// Comparison semantics: numeric when either side is a number or both sides
/// look numeric (fields are numeric strings), otherwise string comparison.
fn compare_values(a: &Value, b: &Value) -> Ordering {
    let numeric = matches!(a, Value::Num(_))
        || matches!(b, Value::Num(_))
        || (num_str(a).is_some() && num_str(b).is_some());
    if numeric {
        a.to_num()
            .partial_cmp(&b.to_num())
            .unwrap_or(Ordering::Equal)
    } else {
        a.to_str().cmp(&b.to_str())
    }
}

fn bool_val(b: bool) -> Value {
    Value::Num(if b { 1.0 } else { 0.0 })
}

fn eval_tokens(tokens: &[Token], vars: &mut HashMap<String, String>) -> Value {
    let mut stack: Vec<Value> = Vec::new();
    let mut ops: Vec<String> = Vec::new();

    let mut index = 0usize;
    let mut last_was_value = false;
    while index < tokens.len() {
        let token = &tokens[index];
        if last_was_value && is_value_start(token) {
            while let Some(top) = ops.last() {
                if precedence(top) >= precedence("concat") {
                    let pending = ops.pop().unwrap();
                    apply_op(&mut stack, &pending);
                } else {
                    break;
                }
            }
            ops.push("concat".to_string());
        }
        match token {
            Token::Number(n) => {
                stack.push(Value::Num(*n));
                last_was_value = true;
                index += 1;
            }
            Token::String(s) => {
                stack.push(Value::Str(s.clone()));
                last_was_value = true;
                index += 1;
            }
            Token::Var(v) => {
                // Assignment expression: `var = expr` evaluates and assigns
                // inline (patterns like `FS="," { ... }` and chains such as
                // `x=y=1`, like gawk). Statement-level assignments are
                // handled by the executor before reaching eval_tokens.
                if matches!(tokens.get(index + 1), Some(Token::Assign)) {
                    let end = expr_end(tokens, index + 2);
                    let value = eval_tokens(&tokens[index + 2..end], vars);
                    vars.insert(v.clone(), value.to_str());
                    stack.push(value);
                    last_was_value = true;
                    index = end;
                    continue;
                }
                // Builtin function call: name followed by an argument list.
                let is_builtin = matches!(
                    v.as_str(),
                    "length"
                        | "substr"
                        | "index"
                        | "sprintf"
                        | "toupper"
                        | "tolower"
                        | "sub"
                        | "gsub"
                        | "split"
                        | "close"
                );
                let is_user_fn = FUNCTIONS.with(|f| f.borrow().contains_key(v));
                if matches!(tokens.get(index + 1), Some(Token::LParen))
                    && (is_builtin || is_user_fn)
                {
                    let Some(close) = find_matching_paren(tokens, index + 1) else {
                        stack.push(Value::Str(String::new()));
                        index += 1;
                        continue;
                    };
                    let arg_tokens = &tokens[index + 2..close];
                    // split's second argument is a bare array name.
                    if v == "split" {
                        // find the second top-level comma segment's first token
                        let mut commas = 0usize;
                        let mut depth = 0usize;
                        let mut second_start = None;
                        for (j, t) in arg_tokens.iter().enumerate() {
                            match t {
                                Token::LParen => depth += 1,
                                Token::RParen => depth = depth.saturating_sub(1),
                                Token::Comma if depth == 0 => {
                                    commas += 1;
                                    if commas == 1 {
                                        second_start = Some(j + 1);
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(ts) = second_start
                            && let Some(Token::Var(name)) = arg_tokens.get(ts)
                        {
                            vars.insert("\u{0}split_arr".to_string(), name.clone());
                        }
                    }
                    // sub/gsub take an lvalue as their optional third
                    // argument; record its name before values are evaluated.
                    if matches!(v.as_str(), "sub" | "gsub") {
                        let mut commas = 0usize;
                        let mut depth = 0usize;
                        let mut third_start = None;
                        for (j, t) in arg_tokens.iter().enumerate() {
                            match t {
                                Token::LParen => depth += 1,
                                Token::RParen => depth = depth.saturating_sub(1),
                                Token::Comma if depth == 0 => {
                                    commas += 1;
                                    if commas == 2 {
                                        third_start = Some(j + 1);
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(ts) = third_start
                            && let Some(Token::Var(name)) = arg_tokens.get(ts)
                        {
                            vars.insert("\u{0}sub_target".to_string(), name.clone());
                        }
                    }
                    let eval_arg =
                        |segment: &[Token], vars: &mut HashMap<String, String>| -> Value {
                            // A bare /regex/ argument passes its source text.
                            if let [Token::Regex(r)] = segment {
                                Value::Str(r.clone())
                            } else {
                                eval_tokens(segment, vars)
                            }
                        };
                    let mut args: Vec<Value> = Vec::new();
                    let mut start = 0usize;
                    for (j, t) in arg_tokens.iter().enumerate() {
                        if matches!(t, Token::Comma) {
                            args.push(eval_arg(&arg_tokens[start..j], vars));
                            start = j + 1;
                        }
                    }
                    if start <= arg_tokens.len() {
                        args.push(eval_arg(&arg_tokens[start..], vars));
                    }
                    if v == "close" {
                        if let Some(target) = args.first() {
                            let name = target.to_str();
                            GETLINE_SOURCES.with(|g| {
                                g.borrow_mut().remove(&name);
                            });
                            // A coprocess, a pipe input and a pipe output can
                            // share a command string; close all of them and
                            // prefer the coprocess exit status.
                            let co_status = COPROCESSES.with(|c| {
                                c.borrow_mut()
                                    .remove(&name)
                                    .and_then(close_coprocess)
                                    .map(|code| code as f64)
                            });
                            let input_status = PIPE_INPUTS.with(|p| {
                                p.borrow_mut().remove(&name).map(|mut pipe| {
                                    match pipe.exit_status {
                                        Some(code) => code as f64,
                                        None => pipe
                                            .child
                                            .wait()
                                            .ok()
                                            .and_then(|status| status.code())
                                            .map(|code| code as f64)
                                            .unwrap_or(-1.0),
                                    }
                                })
                            });
                            let output_status = REDIRECTS
                                .with(|r| r.borrow_mut().remove(&name).map(|mut h| h.close()));
                            let status = match (co_status, input_status, output_status) {
                                (Some(code), _, _) => code,
                                (None, Some(code), _) => code,
                                (None, None, Some(Some(code))) => code as f64,
                                (None, None, Some(None)) => 0.0,
                                (None, None, None) => -1.0,
                            };
                            stack.push(Value::Num(status));
                        } else {
                            stack.push(Value::Num(-1.0));
                        }
                        index = close + 1;
                        continue;
                    }
                    if FUNCTIONS.with(|f| f.borrow().contains_key(v)) {
                        stack.push(
                            call_user_function(v, args, vars)
                                .unwrap_or_else(|| Value::Str(String::new())),
                        );
                    } else {
                        stack.push(call_builtin(v, args, vars));
                    }
                    index = close + 1;
                    continue;
                }
                // Dynamic field reference: `$name` that is not a cached
                // field evaluates the name as a number and reads $<n>.
                if let Some(inner) = v.strip_prefix('$')
                    && !inner.is_empty()
                    && !vars.contains_key(v)
                    && vars.contains_key(inner)
                {
                    let n = vars
                        .get(inner)
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let key = if n.fract() == 0.0 && n >= 0.0 {
                        format!("${}", n as u64)
                    } else {
                        "$0".to_string()
                    };
                    stack.push(Value::Str(vars.get(&key).cloned().unwrap_or_default()));
                    index += 1;
                    continue;
                }
                // Bare `length` means length($0) like POSIX awk.
                if v == "length" {
                    stack.push(Value::Num(
                        vars.get("$0").map(|s| s.chars().count()).unwrap_or(0) as f64,
                    ));
                    index += 1;
                    continue;
                }
                stack.push(Value::Str(vars.get(v).cloned().unwrap_or_default()));
                last_was_value = true;
                index += 1;
            }
            Token::Index(name, key_tokens) => {
                let key = eval_tokens(key_tokens, vars).to_str();
                let full = format!("{}{}{}", name, ARRAY_SEP, key);
                stack.push(Value::Str(vars.get(&full).cloned().unwrap_or_default()));
                index += 1;
            }
            Token::Getline => {
                let mut target: Option<String> = None;
                if let Some(Token::Var(v)) = tokens.get(index + 1)
                    && !v.starts_with('$')
                    && v != "in"
                {
                    target = Some(v.clone());
                    index += 1;
                }
                index += 1;
                let (result, line) = if matches!(tokens.get(index), Some(Token::Op(op)) if op == "<")
                {
                    index += 1;
                    let end = expr_end(tokens, index);
                    let file = eval_tokens(&tokens[index..end], vars).to_str();
                    index = end;
                    let rs = vars.get("RS").cloned().unwrap_or_else(|| "\n".to_string());
                    getline_from_file(&file, &rs)
                } else {
                    getline_main(vars)
                };
                // gawk leaves the target variable and $0 untouched unless the
                // read succeeded (return value 1).
                if matches!(result, Value::Num(value) if value == 1.0) {
                    if let Some(var) = target {
                        vars.insert(var, line);
                    } else {
                        install_record(vars, &line);
                    }
                }
                last_was_value = true;
                stack.push(result);
            }
            Token::In => {
                // `key in arr`: the left value was pushed; the right side is
                // the bare array name.
                let Some(Token::Var(arr)) = tokens.get(index + 1) else {
                    stack.push(Value::Num(0.0));
                    index += 1;
                    continue;
                };
                let key = stack.pop().map(|v| v.to_str()).unwrap_or_default();
                let present = vars.contains_key(&format!("{}{}{}", arr, ARRAY_SEP, key));
                stack.push(bool_val(present));
                index += 2;
            }
            Token::Op(op) => {
                last_was_value = false;
                if (op == "|" || op == "|&")
                    && matches!(tokens.get(index + 1), Some(Token::Getline))
                {
                    // `expr | getline [var]` / `expr |& getline [var]`:
                    // reduce the command expression first (stopping at an
                    // enclosing paren), then read.
                    while let Some(top) = ops.last() {
                        if top == "(" || precedence(top) < precedence(op) {
                            break;
                        }
                        let pending = ops.pop().unwrap();
                        apply_op(&mut stack, &pending);
                    }
                    let cmd = stack.pop().map(|v| v.to_str()).unwrap_or_default();
                    let mut next = index + 2;
                    let target = match tokens.get(next) {
                        Some(Token::Var(v)) if !v.starts_with('$') && v != "in" => {
                            next += 1;
                            Some(v.clone())
                        }
                        _ => None,
                    };
                    let value = if op == "|&" {
                        coprocess_pipe_getline(&cmd, target.as_deref(), vars)
                    } else {
                        pipe_getline(&cmd, target.as_deref(), vars)
                    };
                    stack.push(value);
                    last_was_value = true;
                    index = next;
                    continue;
                }
                while let Some(top) = ops.last() {
                    if top != "(" && precedence(top) >= precedence(op) {
                        let pending = ops.pop().unwrap();
                        apply_op(&mut stack, &pending);
                    } else {
                        break;
                    }
                }
                ops.push(op.clone());
                index += 1;
            }
            Token::LParen => {
                ops.push("(".to_string());
                last_was_value = false;
                index += 1;
            }
            Token::RParen => {
                while let Some(op) = ops.pop() {
                    if op == "(" {
                        break;
                    }
                    apply_op(&mut stack, &op);
                }
                last_was_value = true;
                index += 1;
            }
            _ => {
                index += 1;
            }
        }
    }

    while let Some(op) = ops.pop() {
        if op == "(" {
            break;
        }
        apply_op(&mut stack, &op);
    }

    stack.pop().unwrap_or(Value::Str(String::new()))
}

/// Install a record as `$0` and rebuild `$1..$NF` with the current `FS`.
fn install_record(vars: &mut HashMap<String, String>, line: &str) {
    vars.insert("$0".to_string(), line.to_string());
    let fs = vars.get("FS").cloned().unwrap_or_else(|| " ".to_string());
    let fields = split_fields(line, &fs);
    vars.retain(|k, _| !(k.starts_with('$') && k != "$0"));
    vars.insert("NF".to_string(), fields.len().to_string());
    for (j, f) in fields.iter().enumerate() {
        vars.insert(format!("${}", j + 1), (*f).to_string());
    }
}

/// gawk 5.4.0 field splitting: blank FS splits on whitespace runs, empty FS
/// yields one field per character, a single-character FS splits on that
/// literal character, and a longer FS is an ERE whose empty matches do not
/// split (FS="." on "aXb" leaves one field).
fn split_fields(line: &str, fs: &str) -> Vec<String> {
    if fs == " " {
        return line.split_whitespace().map(str::to_string).collect();
    }
    if fs.is_empty() {
        return line.chars().map(String::from).collect();
    }
    if fs.chars().count() == 1 {
        return line.split(fs).map(str::to_string).collect();
    }
    match compile_ere(fs) {
        Ok(re) => {
            let mut fields = Vec::new();
            let mut last = 0usize;
            for m in re.find_iter(line) {
                if m.is_empty() {
                    continue;
                }
                fields.push(line[last..m.start()].to_string());
                last = m.end();
            }
            fields.push(line[last..].to_string());
            fields
        }
        // An invalid ERE falls back to the literal string, like the historic
        // behavior; gawk errors at assignment time instead.
        Err(_) => line.split(fs).map(str::to_string).collect(),
    }
}

fn spawn_pipe_input(cmd: &str) -> Result<PipeInput, String> {
    let mut child = std::process::Command::new("cmd")
        .args(["/C", cmd])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot execute '{}': {}", cmd, e))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("cannot capture stdout of '{}'", cmd))?;
    Ok(PipeInput {
        child,
        reader: std::io::BufReader::new(stdout),
        read_state: ReadState::default(),
        lines_read: 0,
        exit_status: None,
    })
}

/// Read one record from `cmd | getline`. The child is opened once per
/// command string and reused until `close(cmd)` or program exit.
fn getline_from_cmd(cmd: &str, rs: &str) -> (Value, String, Option<String>) {
    PIPE_INPUTS.with(|pipes| {
        let mut map = pipes.borrow_mut();
        if !map.contains_key(cmd) {
            match spawn_pipe_input(cmd) {
                Ok(pipe) => {
                    map.insert(cmd.to_string(), pipe);
                }
                Err(e) => return (Value::Num(-1.0), String::new(), Some(e)),
            }
        }

        let outcome = {
            let pipe = map.get_mut(cmd).expect("pipe just opened");
            let kind = rs_kind(rs);
            read_record(&mut pipe.reader, &kind, &mut pipe.read_state)
        };
        let read = match &outcome {
            Ok(Some(_)) => Ok(1usize),
            Ok(None) => Ok(0usize),
            Err(_) => Err(std::io::Error::other("read failed")),
        };
        let line = match outcome {
            Ok(Some(record)) => record.text,
            _ => String::new(),
        };
        match read {
            Ok(0) => {
                let lines_read = map.get(cmd).map(|p| p.lines_read).unwrap_or(0);
                if let Some(pipe) = map.get_mut(cmd)
                    && pipe.exit_status.is_none()
                {
                    pipe.exit_status = pipe.child.wait().ok().and_then(|status| status.code());
                }
                let status = map.get(cmd).and_then(|p| p.exit_status);
                if lines_read == 0
                    && status.is_some_and(|code| CMD_COMMAND_NOT_FOUND.contains(&code))
                {
                    // cmd.exe accepted the line but could not find the
                    // command. GNU awk returns 0 here; RuxCmd reports the
                    // failure so scripts can react (declared difference).
                    map.remove(cmd);
                    let message = format!(
                        "cannot execute '{}': command not found (exit {})",
                        cmd,
                        status.unwrap_or(1)
                    );
                    return (Value::Num(-1.0), String::new(), Some(message));
                }
                (Value::Num(0.0), String::new(), None)
            }
            Ok(_) => {
                if let Some(pipe) = map.get_mut(cmd) {
                    pipe.lines_read += 1;
                }
                let text = line.trim_end_matches(['\r', '\n']).to_string();
                (Value::Num(1.0), text, None)
            }
            Err(e) => {
                map.remove(cmd);
                (
                    Value::Num(-1.0),
                    String::new(),
                    Some(format!("getline from '{}': {}", cmd, e)),
                )
            }
        }
    })
}

/// `cmd | getline [var]`: update ERRNO on failure, then either assign the
/// record to `var` (leaving `$0`/`NF` alone) or install it as the record.
fn pipe_getline(cmd: &str, target: Option<&str>, vars: &mut HashMap<String, String>) -> Value {
    let rs = vars.get("RS").cloned().unwrap_or_else(|| {
        "
"
        .to_string()
    });
    let (result, line, errno) = getline_from_cmd(cmd, &rs);
    if let Some(message) = errno {
        vars.insert("ERRNO".to_string(), message);
    }
    // gawk leaves the variable and $0 untouched unless the read succeeded.
    if matches!(result, Value::Num(value) if value == 1.0) {
        if let Some(name) = target {
            vars.insert(name.to_string(), line);
        } else {
            install_record(vars, &line);
        }
    }
    result
}

/// `getline < file`: reads per the current RS like main input, keeping the
/// source open across calls (gawk). Returns (read flag, text, paragraph flag).
fn getline_from_file(path: &str, rs: &str) -> (Value, String) {
    GETLINE_SOURCES.with(|src| {
        let mut map = src.borrow_mut();
        if !map.contains_key(path) {
            match File::open(path) {
                Ok(file) => {
                    map.insert(
                        path.to_string(),
                        GetlineSource {
                            reader: BufReader::new(file),
                            read_state: ReadState::default(),
                        },
                    );
                }
                Err(_) => return (Value::Num(-1.0), String::new()),
            }
        }
        // Records share the reference behavior: a trailing `\r\n` pair goes,
        // interior/trailing spaces stay (GNU awk for Windows reads text mode).
        let kind = rs_kind(rs);
        let outcome = {
            let source = map.get_mut(path).expect("source inserted above");
            read_record(&mut source.reader, &kind, &mut source.read_state)
        };
        match outcome {
            Ok(Some(record)) => (Value::Num(1.0), record.text),
            Ok(None) => (Value::Num(0.0), String::new()),
            Err(_) => {
                map.remove(path);
                (Value::Num(-1.0), String::new())
            }
        }
    })
}

thread_local! {
    /// Main input cursor, created before BEGIN so a BEGIN-stage `getline`
    /// reads the first record like gawk.
    static MAIN_INPUT: std::cell::RefCell<MainInput> =
        std::cell::RefCell::new(MainInput::empty());
}

/// `getline` from the main input: shares the main loop's cursor, so it consumes
/// the same records (and crosses input files) while incrementing NR and FNR.
/// Returns the read flag, the record text and the paragraph split flag.
fn getline_main(vars: &mut HashMap<String, String>) -> (Value, String) {
    match next_main_event(vars) {
        Some(record) => (Value::Num(1.0), record.text),
        None => (Value::Num(0.0), String::new()),
    }
}

/// Dispatch one builtin function call. Array-valued builtins such as `split`
/// write into the array named by their second argument.
fn call_builtin(name: &str, args: Vec<Value>, vars: &mut HashMap<String, String>) -> Value {
    let arg = |i: usize| args.get(i).map(Value::to_str).unwrap_or_default();
    match name {
        "length" => Value::Num(arg(0).chars().count() as f64),
        "substr" => {
            let text = arg(0);
            let chars: Vec<char> = text.chars().collect();
            let m = args.get(1).map(|v| v.to_num()).unwrap_or(1.0);
            if m < 1.0 {
                // gawk: positions before 1 clip to the start; the count
                // applies from there unchanged (substr("abc", 0, 2) == "ab").
                let n = args.get(2).map(|v| v.to_num());
                let take = match n {
                    Some(n) if n.is_finite() => (n.max(0.0) as usize).min(chars.len()),
                    _ => chars.len(),
                };
                return Value::Str(chars[..take].iter().collect());
            }
            let start = ((m as usize).saturating_sub(1)).min(chars.len());
            let take = match args.get(2).map(|v| v.to_num()) {
                Some(n) if n.is_finite() => (n.max(0.0) as usize).min(chars.len() - start),
                Some(_) => 0,
                None => chars.len() - start,
            };
            Value::Str(chars[start..start + take].iter().collect())
        }
        "index" => {
            let hay = arg(0);
            let needle = arg(1);
            Value::Num(match hay.find(&needle) {
                Some(byte_pos) => hay[..byte_pos].chars().count() as f64 + 1.0,
                None => 0.0,
            })
        }
        "sprintf" => {
            let fmt = arg(0);
            let rest: Vec<String> = args.iter().skip(1).map(Value::to_str).collect();
            let mut bytes = Vec::new();
            let mut stop = false;
            let _ = printf::run_format(&mut bytes, &fmt, &rest, &mut stop);
            Value::Str(String::from_utf8_lossy(&bytes).into_owned())
        }
        "toupper" => Value::Str(arg(0).to_uppercase()),
        "tolower" => Value::Str(arg(0).to_lowercase()),
        "split" => {
            let source = arg(0);
            let arr = vars.get("\u{0}split_arr").cloned().unwrap_or_default();
            vars.remove("\u{0}split_arr");
            if arr.is_empty() {
                return Value::Num(0.0);
            }
            let fs = if args.len() >= 3 {
                arg(2)
            } else {
                vars.get("FS").cloned().unwrap_or_else(|| " ".to_string())
            };
            let parts: Vec<String> = if fs == " " {
                source.split_whitespace().map(str::to_string).collect()
            } else if fs.is_empty() {
                source.chars().map(|c| c.to_string()).collect()
            } else {
                source.split(&fs).map(str::to_string).collect()
            };
            for (j, part) in parts.iter().enumerate() {
                vars.insert(format!("{}{}{}", arr, ARRAY_SEP, j + 1), part.clone());
            }
            Value::Num(parts.len() as f64)
        }
        "sub" | "gsub" => {
            // The third argument names the lvalue; eval passes values only,
            // so the caller stashes the target key beforehand.
            let target_key = vars
                .get("\u{0}sub_target")
                .cloned()
                .unwrap_or_else(|| "$0".to_string());
            vars.remove("\u{0}sub_target");
            let current = vars.get(&target_key).cloned().unwrap_or_default();
            let Ok(re) = Regex::new(&arg(0)) else {
                return Value::Num(0.0);
            };
            let global = name == "gsub";
            let (new_value, count) = awk_sub(&current, &re, &arg(1), global);
            let was_record = target_key == "$0";
            vars.insert(target_key, new_value);
            if was_record {
                resplit_fields(vars);
            }
            Value::Num(count as f64)
        }
        _ => Value::Str(String::new()),
    }
}

/// awk sub/gsub replacement: `&` inserts the whole match, `\&` is literal.
fn awk_sub(text: &str, re: &Regex, replacement: &str, global: bool) -> (String, usize) {
    let mut count = 0usize;
    let mut out = String::new();
    let mut last = 0usize;
    for m in re.find_iter(text) {
        count += 1;
        out.push_str(&text[last..m.start()]);
        for ch in replacement.chars() {
            if ch == '&' {
                out.push_str(m.as_str());
            } else {
                out.push(ch);
            }
        }
        last = m.end();
        if !global {
            break;
        }
    }
    out.push_str(&text[last..]);
    (out, count)
}

/// Re-split $0 into $1..$NF with the current FS after an in-place edit.
fn resplit_fields(vars: &mut HashMap<String, String>) {
    let line = vars.get("$0").cloned().unwrap_or_default();
    let fs = vars.get("FS").cloned().unwrap_or_else(|| " ".to_string());
    let fields = split_fields(&line, &fs);
    vars.retain(|k, _| !(k.starts_with('$') && k != "$0"));
    vars.insert("NF".to_string(), fields.len().to_string());
    for (j, f) in fields.iter().enumerate() {
        vars.insert(format!("${}", j + 1), (*f).to_string());
    }
}

fn precedence(op: &str) -> i32 {
    match op {
        "*" | "/" => 2,
        "+" | "-" => 1,
        "concat" => 0,
        "<" | ">" | "<=" | ">=" | "==" | "!=" => -1,
        "&&" => -2,
        "||" => -3,
        "(" => -4,
        _ => -5,
    }
}

fn apply_op(stack: &mut Vec<Value>, op: &str) {
    let b = stack.pop().unwrap_or(Value::Num(0.0));
    let a = stack.pop().unwrap_or(Value::Num(0.0));
    let result = match op {
        "+" => Value::Num(a.to_num() + b.to_num()),
        "-" => Value::Num(a.to_num() - b.to_num()),
        "*" => Value::Num(a.to_num() * b.to_num()),
        "/" => {
            let divisor = b.to_num();
            if divisor != 0.0 {
                Value::Num(a.to_num() / divisor)
            } else {
                Value::Num(0.0)
            }
        }
        "<" => bool_val(compare_values(&a, &b) == Ordering::Less),
        ">" => bool_val(compare_values(&a, &b) == Ordering::Greater),
        "<=" => bool_val(compare_values(&a, &b) != Ordering::Greater),
        ">=" => bool_val(compare_values(&a, &b) != Ordering::Less),
        "==" => bool_val(compare_values(&a, &b) == Ordering::Equal),
        "!=" => bool_val(compare_values(&a, &b) != Ordering::Equal),
        "concat" => Value::Str(format!("{}{}", a.to_str(), b.to_str())),
        "&&" => bool_val(a.to_num() != 0.0 && b.to_num() != 0.0),
        "||" => bool_val(a.to_num() != 0.0 || b.to_num() != 0.0),
        _ => Value::Num(0.0),
    };
    stack.push(result);
}

/// Control flow of one executed block: `Next` skips the remaining rules for
/// the current input record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Normal,
    Next,
    /// `nextfile`: abandon the current input file (BEGINFILE: skip it).
    Nextfile,
    Return,
}

fn execute_block(tokens: &[Token], vars: &mut HashMap<String, String>) -> Flow {
    execute_block_inner(tokens, vars)
}

fn execute_block_inner(tokens: &[Token], vars: &mut HashMap<String, String>) -> Flow {
    let mut i = 0;

    while i < tokens.len() {
        match &tokens[i] {
            Token::Print => {
                let (args, next, dest) = collect_print_args(tokens, i + 1, vars);
                let rendered = if args.is_empty() {
                    vars.get("$0").cloned().unwrap_or_default()
                } else {
                    args.iter()
                        .map(Value::to_str)
                        .collect::<Vec<_>>()
                        .join(&vars["OFS"])
                };
                write_output(&rendered, true, dest.as_ref());
                i = next;
            }
            Token::Printf => {
                let (args, next, dest) = collect_print_args(tokens, i + 1, vars);
                if let Some(fmt) = args.first() {
                    let rest: Vec<String> = args[1..].iter().map(Value::to_str).collect();
                    let mut bytes = Vec::new();
                    let mut stop = false;
                    let _ = printf::run_format(&mut bytes, &fmt.to_str(), &rest, &mut stop);
                    write_output(&String::from_utf8_lossy(&bytes), false, dest.as_ref());
                }
                i = next;
            }
            Token::If => {
                let (next_i, flow) = execute_if(tokens, i, vars);
                if matches!(flow, Flow::Next | Flow::Nextfile | Flow::Return) {
                    return flow;
                }
                i = next_i;
            }
            Token::For => {
                let (next_i, flow) = execute_for(tokens, i, vars);
                if matches!(flow, Flow::Next | Flow::Nextfile | Flow::Return) {
                    return flow;
                }
                i = next_i;
            }
            Token::While => {
                let (next_i, flow) = execute_while(tokens, i, vars);
                if matches!(flow, Flow::Next | Flow::Nextfile | Flow::Return) {
                    return flow;
                }
                i = next_i;
            }
            Token::Do => {
                let (next_i, flow) = execute_do(tokens, i, vars);
                if matches!(flow, Flow::Next | Flow::Nextfile | Flow::Return) {
                    return flow;
                }
                i = next_i;
            }
            Token::Next => return Flow::Next,
            Token::Nextfile => {
                // Abandon the current input file; the shared cursor drops the
                // reader and ENDFILE still runs for it (gawk).
                MAIN_INPUT.with(|input| input.borrow_mut().nextfile_requested = true);
                return Flow::Nextfile;
            }
            Token::Return => {
                // return [expr] — the value lands in RETURN_VALUE for the
                // enclosing user-function call; a bare return yields "".
                let i2 = i + 1;
                let value = if !matches!(
                    tokens.get(i2),
                    None | Some(Token::Semicolon) | Some(Token::Action(_))
                ) {
                    let end = expr_end(tokens, i2);
                    eval_tokens(&tokens[i2..end], vars)
                } else {
                    Value::Str(String::new())
                };
                RETURN_VALUE.with(|r| *r.borrow_mut() = value);
                return Flow::Return;
            }
            Token::Getline => {
                // Bare `getline [var] [< file]` statement: evaluate it for the
                // side effects so the shared record cursor and NR/FNR advance.
                let end = expr_end(tokens, i);
                let _ = eval_tokens(&tokens[i..end], vars);
                i = end;
            }
            Token::Index(name, key_tokens) => {
                if matches!(tokens.get(i + 1), Some(Token::Assign)) {
                    let key = eval_tokens(key_tokens, vars).to_str();
                    let end = expr_end(tokens, i + 2);
                    let val = eval_tokens(&tokens[i + 2..end], vars).to_str();
                    vars.insert(format!("{}{}{}", name, ARRAY_SEP, key), val);
                    i = end;
                } else if let Some(Token::Op(op)) = tokens.get(i + 1)
                    && matches!(op.as_str(), "+=" | "-=" | "*=" | "/=")
                {
                    let key = eval_tokens(key_tokens, vars).to_str();
                    let full = format!("{}{}{}", name, ARRAY_SEP, key);
                    let end = expr_end(tokens, i + 2);
                    let rhs = eval_tokens(&tokens[i + 2..end], vars);
                    let cur = vars
                        .get(&full)
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let val = match op.as_str() {
                        "+=" => Value::Num(cur + rhs.to_num()),
                        "-=" => Value::Num(cur - rhs.to_num()),
                        "*=" => Value::Num(cur * rhs.to_num()),
                        _ => {
                            let d = rhs.to_num();
                            if d == 0.0 {
                                Value::Num(0.0)
                            } else {
                                Value::Num(cur / d)
                            }
                        }
                    };
                    vars.insert(full, val.to_str());
                    i = end;
                } else {
                    i += 1;
                }
            }
            Token::Delete => {
                // delete arr[key] or delete arr
                match tokens.get(i + 1) {
                    Some(Token::Index(name, key_tokens)) => {
                        let key = eval_tokens(key_tokens, vars).to_str();
                        vars.remove(&format!("{}{}{}", name, ARRAY_SEP, key));
                        i += 2;
                    }
                    Some(Token::Var(name)) => {
                        let prefix = format!("{}{}", name, ARRAY_SEP);
                        vars.retain(|k, _| !k.starts_with(&prefix));
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            Token::Var(v) => {
                if is_pipe_getline_statement(tokens, i) {
                    // Standalone `cmd | getline [var]` statement.
                    let end = expr_end(tokens, i);
                    let _ = eval_tokens(&tokens[i..end], vars);
                    i = end;
                } else if matches!(tokens.get(i + 1), Some(Token::Assign)) {
                    let name = v.clone();
                    let end = expr_end(tokens, i + 2);
                    let val = eval_tokens(&tokens[i + 2..end], vars).to_str();
                    vars.insert(name, val);
                    i = end;
                } else if matches!(tokens.get(i + 1), Some(Token::LParen))
                    && matches!(v.as_str(), "sub" | "gsub" | "split" | "close")
                {
                    // A bare sub/gsub/split statement runs for its side effect.
                    let end = args_extent(tokens, i + 1, true);
                    let _ = eval_tokens(&tokens[i..end], vars);
                    i = end;
                } else if let Some(Token::Op(op)) = tokens.get(i + 1)
                    && matches!(op.as_str(), "+=" | "-=" | "*=" | "/=")
                {
                    // Compound assignment: s += expr and friends.
                    let end = expr_end(tokens, i + 2);
                    let rhs = eval_tokens(&tokens[i + 2..end], vars);
                    let cur = vars
                        .get(v)
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let val = match op.as_str() {
                        "+=" => Value::Num(cur + rhs.to_num()),
                        "-=" => Value::Num(cur - rhs.to_num()),
                        "*=" => Value::Num(cur * rhs.to_num()),
                        _ => {
                            let d = rhs.to_num();
                            if d == 0.0 {
                                Value::Num(0.0)
                            } else {
                                Value::Num(cur / d)
                            }
                        }
                    };
                    vars.insert(v.clone(), val.to_str());
                    i = end;
                } else if let Some(Token::Op(op)) = tokens.get(i + 1) {
                    // i++ / i-- statements (and prefixes within expressions).
                    match op.as_str() {
                        "++" => {
                            let n = vars
                                .get(v)
                                .and_then(|s| s.trim().parse::<f64>().ok())
                                .unwrap_or(0.0);
                            vars.insert(v.clone(), fmt_num(n + 1.0));
                            i += 2;
                        }
                        "--" => {
                            let n = vars
                                .get(v)
                                .and_then(|s| s.trim().parse::<f64>().ok())
                                .unwrap_or(0.0);
                            vars.insert(v.clone(), fmt_num(n - 1.0));
                            i += 2;
                        }
                        _ => i += 1,
                    }
                } else {
                    i += 1;
                }
            }
            Token::Action(inner) => {
                let flow = execute_block(inner, vars);
                if matches!(flow, Flow::Next | Flow::Nextfile) {
                    return flow;
                }
                i += 1;
            }
            _ => {
                if is_value_start(&tokens[i]) && is_pipe_getline_statement(tokens, i) {
                    let end = expr_end(tokens, i);
                    let _ = eval_tokens(&tokens[i..end], vars);
                    i = end;
                } else {
                    i += 1;
                }
            }
        }
    }

    Flow::Normal
}

/// Executes the `if` statement starting at `start`. Returns the index after
/// the whole if/else chain plus the control flow of the branch taken.
fn execute_if(tokens: &[Token], start: usize, vars: &mut HashMap<String, String>) -> (usize, Flow) {
    let Some(close) = find_matching_paren(tokens, start + 1) else {
        return (start + 1, Flow::Normal);
    };
    let cond = &tokens[start + 2..close];

    let mut j = close + 1;
    let then_end = statement_end(tokens, j);
    let then_stmt = &tokens[j..then_end];
    j = then_end;
    while matches!(tokens.get(j), Some(Token::Semicolon)) {
        j += 1;
    }
    let else_stmt: &[Token] = if matches!(tokens.get(j), Some(Token::Else)) {
        let end = statement_end(tokens, j + 1);
        let stmt = &tokens[j + 1..end];
        j = end;
        stmt
    } else {
        &[]
    };

    let taken: &[Token] = if is_truthy(&eval_tokens(cond, vars)) {
        then_stmt
    } else {
        else_stmt
    };
    let flow = if taken.is_empty() {
        Flow::Normal
    } else {
        execute_block(taken, vars)
    };
    (j, flow)
}

/// Executes the three-part `for (init; cond; step) body` statement.
/// Arrays and `for (k in arr)` remain unsupported.
fn execute_for(
    tokens: &[Token],
    start: usize,
    vars: &mut HashMap<String, String>,
) -> (usize, Flow) {
    let Some(open) = tokens
        .get(start + 1)
        .filter(|t| matches!(t, Token::LParen))
        .map(|_| start + 1)
    else {
        return (start + 1, Flow::Normal);
    };
    // Top-level semicolons inside the header.
    let mut depth = 0usize;
    let mut seps: Vec<usize> = Vec::new();
    let mut close = None;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        match t {
            Token::LParen => depth += 1,
            Token::RParen => {
                if depth == 1 {
                    close = Some(j);
                    break;
                }
                depth -= 1;
            }
            Token::Semicolon if depth == 1 => seps.push(j),
            _ => {}
        }
    }
    let (Some(close_paren), _) = (close, ()) else {
        return (start + 1, Flow::Normal);
    };
    // `for (k in arr)` form: no semicolons, Var In Var header.
    if seps.len() < 2 {
        if matches!(tokens.get(open + 1), Some(Token::Var(_)))
            && matches!(tokens.get(open + 2), Some(Token::In))
            && matches!(tokens.get(open + 3), Some(Token::Var(_arr)))
        {
            let Some(Token::Var(key_var)) = tokens.get(open + 1) else {
                return (close_paren + 1, Flow::Normal);
            };
            let Some(Token::Var(arr)) = tokens.get(open + 3) else {
                return (close_paren + 1, Flow::Normal);
            };
            let prefix = format!("{}{}", arr, ARRAY_SEP);
            let mut keys: Vec<String> = vars
                .keys()
                .filter(|k| k.starts_with(&prefix))
                .map(|k| k[prefix.len()..].to_string())
                .collect();
            keys.sort();
            let body_start = close_paren + 1;
            let body_end = statement_end(tokens, body_start);
            let body = &tokens[body_start..body_end];
            for key in keys {
                vars.insert(key_var.clone(), key);
                let flow = execute_block(body, vars);
                if matches!(flow, Flow::Next | Flow::Nextfile) {
                    return (body_end, flow);
                }
            }
            return (body_end, Flow::Normal);
        }
        return (close_paren + 1, Flow::Normal);
    }
    let init = &tokens[open + 1..seps[0]];
    let cond = &tokens[seps[0] + 1..seps[1]];
    let step = &tokens[seps[1] + 1..close_paren];

    let body_start = close_paren + 1;
    let body_end = statement_end(tokens, body_start);
    let body = &tokens[body_start..body_end];

    if !init.is_empty() {
        execute_block(init, vars);
    }
    while is_truthy(&eval_tokens(cond, vars)) {
        let flow = execute_block(body, vars);
        if matches!(flow, Flow::Next | Flow::Nextfile) {
            // `next` abandons the whole rule set for this record; nextfile
            // abandons the whole current input file via the shared cursor.
            return (body_end, flow);
        }
        if !step.is_empty() {
            execute_block(step, vars);
        }
    }
    (body_end, Flow::Normal)
}

/// Executes `while (cond) body`.
fn execute_while(
    tokens: &[Token],
    start: usize,
    vars: &mut HashMap<String, String>,
) -> (usize, Flow) {
    let Some(open) = tokens
        .get(start + 1)
        .filter(|t| matches!(t, Token::LParen))
        .map(|_| start + 1)
    else {
        return (start + 1, Flow::Normal);
    };
    let Some(close) = find_matching_paren(tokens, open) else {
        return (start + 1, Flow::Normal);
    };
    let cond = &tokens[open + 1..close];
    let body_start = close + 1;
    let body_end = statement_end(tokens, body_start);
    let body = &tokens[body_start..body_end];

    while is_truthy(&eval_tokens(cond, vars)) {
        let flow = execute_block(body, vars);
        if matches!(flow, Flow::Next | Flow::Nextfile | Flow::Return) {
            return (body_end, flow);
        }
    }
    (body_end, Flow::Normal)
}

/// Executes `do body while (cond)`.
fn execute_do(tokens: &[Token], start: usize, vars: &mut HashMap<String, String>) -> (usize, Flow) {
    // tokens: Do, Action(body), While, LParen, cond, RParen
    let Some(Token::Action(body)) = tokens.get(start + 1) else {
        return (start + 2, Flow::Normal);
    };
    let body = body.to_vec();
    // Find the while condition
    let mut while_idx = start + 2;
    while while_idx < tokens.len() && !matches!(tokens[while_idx], Token::While) {
        while_idx += 1;
    }
    let Some(open) = tokens
        .get(while_idx + 1)
        .filter(|t| matches!(t, Token::LParen))
        .map(|_| while_idx + 1)
    else {
        return (while_idx + 1, Flow::Normal);
    };
    let Some(close) = find_matching_paren(tokens, open) else {
        return (while_idx + 1, Flow::Normal);
    };
    let cond = &tokens[open + 1..close];
    let end = close + 1;

    loop {
        let flow = execute_block(&body, vars);
        if matches!(flow, Flow::Next | Flow::Nextfile | Flow::Return) {
            return (end, flow);
        }
        if !is_truthy(&eval_tokens(cond, vars)) {
            break;
        }
    }
    (end, Flow::Normal)
}

/// End (exclusive) of the while/do statement starting at `start`.
fn while_end(tokens: &[Token], start: usize) -> usize {
    let Some(open) = tokens
        .get(start + 1)
        .filter(|t| matches!(t, Token::LParen))
        .map(|_| start + 1)
    else {
        return start + 1;
    };
    let Some(close) = find_matching_paren(tokens, open) else {
        return start + 1;
    };
    if matches!(tokens[start], Token::Do) {
        // do body while (cond) — find the RParen after while
        let mut j = close + 1;
        while j < tokens.len() && !matches!(tokens[j], Token::LParen) {
            j += 1;
        }
        return find_matching_paren(tokens, j)
            .map(|c| c + 1)
            .unwrap_or(j + 1);
    }
    // while: body starts at close+1
    statement_end(tokens, close + 1)
}

/// End (exclusive) of the statement starting at `i`.
fn statement_end(tokens: &[Token], i: usize) -> usize {
    match tokens.get(i) {
        None => i,
        Some(Token::Print) | Some(Token::Printf) => {
            let paren = matches!(tokens.get(i + 1), Some(Token::LParen));
            args_extent(tokens, i + 1, paren)
        }
        Some(Token::If) => if_chain_end(tokens, i),
        Some(Token::For) => for_end(tokens, i),
        Some(Token::While) | Some(Token::Do) => while_end(tokens, i),
        Some(Token::Next) | Some(Token::Action(_)) => i + 1,
        Some(Token::Return) => expr_end(tokens, i + 1),
        Some(Token::Index(_, _)) => {
            if matches!(tokens.get(i + 1), Some(Token::Assign)) {
                expr_end(tokens, i + 2)
            } else {
                i + 1
            }
        }
        Some(Token::Delete) => match tokens.get(i + 1) {
            Some(Token::Index(_, _)) => i + 2,
            Some(Token::Var(_)) => i + 2,
            _ => i + 1,
        },
        Some(Token::Var(_)) => {
            if matches!(tokens.get(i + 1), Some(Token::Assign)) {
                expr_end(tokens, i + 2)
            } else if let Some(Token::Op(op)) = tokens.get(i + 1)
                && matches!(op.as_str(), "++" | "--" | "+=" | "-=" | "*=" | "/=")
            {
                if op == "++" || op == "--" {
                    i + 2
                } else {
                    expr_end(tokens, i + 2)
                }
            } else {
                i + 1
            }
        }
        Some(_) => i + 1,
    }
}

/// End (exclusive) of the whole if/else chain starting at `start`.
fn if_chain_end(tokens: &[Token], start: usize) -> usize {
    let Some(close) = find_matching_paren(tokens, start + 1) else {
        return start + 1;
    };
    let mut j = statement_end(tokens, close + 1);
    while matches!(tokens.get(j), Some(Token::Semicolon)) {
        j += 1;
    }
    if matches!(tokens.get(j), Some(Token::Else)) {
        j = statement_end(tokens, j + 1);
    }
    j
}

/// End (exclusive) of the whole for statement starting at `start`.
fn for_end(tokens: &[Token], start: usize) -> usize {
    let Some(open) = tokens
        .get(start + 1)
        .filter(|t| matches!(t, Token::LParen))
        .map(|_| start + 1)
    else {
        return start + 1;
    };
    let mut depth = 0usize;
    let mut close = None;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        match t {
            Token::LParen => depth += 1,
            Token::RParen => {
                if depth == 1 {
                    close = Some(j);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let Some(close_paren) = close else {
        return start + 1;
    };
    statement_end(tokens, close_paren + 1)
}

/// End (exclusive) of the comma-separated argument list starting at
/// `start`. Depth counts from zero: commas at depth zero split arguments,
/// and a closing parenthesis at depth zero ends the list unless a comma
/// follows it (`print (1), (2)` keeps going).
fn args_extent(tokens: &[Token], start: usize, paren: bool) -> usize {
    let mut i = start;
    let mut depth = 0usize;
    while i < tokens.len() {
        match tokens.get(i) {
            Some(Token::LParen) => depth += 1,
            Some(Token::RParen) => {
                depth = depth.saturating_sub(1);
                // With paren=false a depth-0 RParen closes a nested call such
                // as `print f(x)` or `print "[" v "] " length(v)` — the call
                // belongs to the list, so keep scanning (returning `i` here
                // truncated the list and cut the call's closing paren off).
                // With paren=true this is the list's own closing paren.
                if depth == 0 && paren && !matches!(tokens.get(i + 1), Some(Token::Comma)) {
                    return i + 1;
                }
            }
            Some(t)
                if depth == 0
                    && matches!(
                        t,
                        Token::Semicolon
                            | Token::If
                            | Token::Else
                            | Token::Print
                            | Token::Printf
                            | Token::Next
                            | Token::Begin
                            | Token::End
                            | Token::Action(_)
                    ) =>
            {
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    i
}

/// Collects and evaluates the comma-separated argument list starting at
/// `start`. Returns the values plus the index after the whole list.
fn collect_args(
    tokens: &[Token],
    start: usize,
    paren: bool,
    vars: &mut HashMap<String, String>,
) -> (Vec<Value>, usize) {
    let mut i = start;
    let mut depth = 0usize;
    let mut args: Vec<Value> = Vec::new();
    let mut seg = i;
    while i < tokens.len() {
        match tokens.get(i) {
            Some(Token::LParen) => depth += 1,
            Some(Token::RParen) => {
                depth = depth.saturating_sub(1);
                // Call-style list: this RParen closes the call. Wrapper-less
                // print lists keep the RParen inside the current segment.
                if depth == 0 && paren {
                    if seg < i {
                        args.push(eval_tokens(&tokens[seg..i], vars));
                    }
                    return (args, i + 1);
                }
            }
            Some(Token::Comma) if depth == usize::from(paren) => {
                if seg < i {
                    args.push(eval_tokens(&tokens[seg..i], vars));
                }
                seg = i + 1;
            }
            Some(t)
                if depth == usize::from(paren)
                    && matches!(
                        t,
                        Token::Semicolon
                            | Token::If
                            | Token::Else
                            | Token::Print
                            | Token::Printf
                            | Token::Next
                            | Token::Begin
                            | Token::End
                            | Token::Action(_)
                    ) =>
            {
                if seg < i {
                    args.push(eval_tokens(&tokens[seg..i], vars));
                }
                return (args, i);
            }
            _ => {}
        }
        i += 1;
    }
    if seg < i {
        args.push(eval_tokens(&tokens[seg..i], vars));
    }
    (args, i)
}

/// End (exclusive) of a single expression starting at `start`.
fn expr_end(tokens: &[Token], start: usize) -> usize {
    let mut i = start;
    while i < tokens.len() {
        let t = &tokens[i];
        if i == start && matches!(t, Token::Op(_) | Token::Assign) {
            // An expression cannot start with a bare operator (e.g. the `>`
            // of an unsupported redirection): treat the list as empty.
            break;
        }
        // A `name (` sequence is a function call, not concatenation: the
        // LParen must be consumed with its matching close below.
        if i > start
            && is_value_end(&tokens[i - 1])
            && is_value_start(t)
            && !matches!(t, Token::LParen)
        {
            break;
        }
        match t {
            Token::Semicolon
            | Token::Comma
            | Token::RParen
            | Token::If
            | Token::Else
            | Token::Print
            | Token::Printf
            | Token::Next
            | Token::Begin
            | Token::End
            | Token::Action(_) => break,
            Token::LParen => match find_matching_paren(tokens, i) {
                Some(close) => i = close + 1,
                None => return tokens.len(),
            },
            Token::In => i += 1,
            _ => i += 1,
        }
    }
    i
}

fn is_value_start(t: &Token) -> bool {
    matches!(
        t,
        Token::Var(_) | Token::Number(_) | Token::String(_) | Token::LParen
    )
}

/// Does the statement starting at `start` contain a top-level `| getline`?
fn is_pipe_getline_statement(tokens: &[Token], start: usize) -> bool {
    let mut begin = start;
    if matches!(tokens.get(start), Some(Token::LParen))
        && let Some(close) = find_matching_paren(tokens, start)
        && matches!(
            tokens.get(close + 1),
            None | Some(Token::Semicolon) | Some(Token::Action(_))
        )
    {
        begin = start + 1;
    }
    let mut depth = 0usize;
    let mut i = begin;
    while i < tokens.len() {
        match &tokens[i] {
            Token::LParen => depth += 1,
            Token::RParen => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            Token::Semicolon
            | Token::Action(_)
            | Token::Print
            | Token::Printf
            | Token::If
            | Token::Else
            | Token::Next
            | Token::Begin
            | Token::End
                if depth == 0 =>
            {
                break;
            }
            Token::Op(op)
                if depth == 0
                    && (op == "|" || op == "|&")
                    && matches!(tokens.get(i + 1), Some(Token::Getline)) =>
            {
                return true;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn is_value_end(t: &Token) -> bool {
    matches!(
        t,
        Token::Var(_) | Token::Number(_) | Token::String(_) | Token::RParen
    )
}

fn find_matching_paren(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        match t {
            Token::LParen => depth += 1,
            Token::RParen => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}
