mod cli;

use clap::Parser;
use ruxcmd_core::lines::ByteLines;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};

fn main() {
    let args = cli::Cli::parse();
    if args.version {
        println!("comm 0.1.0");
        return;
    }
    let mode = cli::resolve_check_order(&args);
    if let Err(error) = run(&args, mode) {
        eprintln!("comm: {error}");
        std::process::exit(1);
    }
}

/// Opens an operand: `-` reads standard input, anything else is a file.
fn open_input(operand: &str, separator: u8) -> io::Result<ByteLines<Box<dyn BufRead>>> {
    let reader: Box<dyn BufRead> = if operand == "-" {
        Box::new(BufReader::new(io::stdin().lock()))
    } else {
        Box::new(BufReader::new(File::open(operand)?))
    };
    Ok(ByteLines::with_separator(reader, separator))
}

/// One order-check result: GNU prints the diagnostic with unbuffered stderr
/// after everything written so far, then either keeps going (default) or
/// exits (--check-order).
enum OrderFlag {
    InOrder,
    Warned(usize),
    Fatal(usize),
}

/// Emits the diagnostic with the reference interleaving (flush stdout first,
/// stderr right after). Returns true when the run must stop with exit 1.
fn emit_flag<W: Write>(out: &mut impl Write, err: &mut W, flag: OrderFlag) -> io::Result<bool> {
    match flag {
        OrderFlag::InOrder => Ok(false),
        OrderFlag::Warned(file_no) | OrderFlag::Fatal(file_no) => {
            out.flush()?;
            writeln!(err, "comm: file {file_no} is not in sorted order")?;
            err.flush()?;
            Ok(matches!(flag, OrderFlag::Fatal(_)))
        }
    }
}

fn run(args: &cli::Cli, mode: cli::CheckOrderMode) -> io::Result<()> {
    // Sortedness tracking mirrors GNU comm: the per-file order check only
    // runs once an unpairable line has been seen (default), runs always and
    // turns fatal (--check-order), or never runs (--nocheck-order).
    let mut prev: [Option<Vec<u8>>; 2] = [None, None];
    let mut prev_prev: [Option<Vec<u8>>; 2] = [None, None];
    let mut unsorted: [bool; 2] = [false, false];
    let mut seen_unpairable = false;
    let first = args
        .file1
        .as_deref()
        .ok_or_else(|| io::Error::other("missing FILE1 and FILE2 operands"))?;
    let second = args
        .file2
        .as_deref()
        .ok_or_else(|| io::Error::other("missing FILE2 operand"))?;
    if first == "-" && second == "-" {
        return Err(io::Error::other("both operands are standard input"));
    }
    let separator = if args.zero_terminated { 0 } else { b'\n' };
    let mut reader1 = open_input(first, separator)?;
    let mut reader2 = open_input(second, separator)?;
    let mut a = reader1.next().transpose()?;
    let mut b = reader2.next().transpose()?;
    let hidden = [args.hide_col1, args.hide_col2, args.hide_col3];
    let mut total = [0u64; 3];
    let mut err = io::BufWriter::new(io::stderr().lock());
    let mut out = io::BufWriter::new(io::stdout().lock());
    loop {
        match (a.as_ref(), b.as_ref()) {
            (Some(first), Some(second)) => {
                // Comparison lines are held one step back, like GNU's
                // linebuffer history, so the EOF re-check can see both.
                prev_prev[0].clone_from(&prev[0]);
                prev_prev[1].clone_from(&prev[1]);
                let flag = check_order(
                    1,
                    first,
                    &mut prev[0],
                    &mut unsorted[0],
                    mode,
                    seen_unpairable,
                );
                if emit_flag(&mut out, &mut err, flag)? {
                    std::process::exit(1);
                }
                let flag = check_order(
                    2,
                    second,
                    &mut prev[1],
                    &mut unsorted[1],
                    mode,
                    seen_unpairable,
                );
                if emit_flag(&mut out, &mut err, flag)? {
                    std::process::exit(1);
                }
                match first.cmp(second) {
                    std::cmp::Ordering::Less => {
                        seen_unpairable = true;
                        print_record(&mut out, first, 0, hidden, separator, &mut total)?;
                        a = reader1.next().transpose()?;
                        if a.is_none() {
                            let flag = recheck_at_eof(
                                1,
                                &prev_prev[0],
                                &mut prev[0],
                                &mut unsorted[0],
                                mode,
                                seen_unpairable,
                            );
                            if emit_flag(&mut out, &mut err, flag)? {
                                std::process::exit(1);
                            }
                        }
                    }
                    std::cmp::Ordering::Greater => {
                        seen_unpairable = true;
                        print_record(&mut out, second, 1, hidden, separator, &mut total)?;
                        b = reader2.next().transpose()?;
                        if b.is_none() {
                            let flag = recheck_at_eof(
                                2,
                                &prev_prev[1],
                                &mut prev[1],
                                &mut unsorted[1],
                                mode,
                                seen_unpairable,
                            );
                            if emit_flag(&mut out, &mut err, flag)? {
                                std::process::exit(1);
                            }
                        }
                    }
                    std::cmp::Ordering::Equal => {
                        print_record(&mut out, first, 2, hidden, separator, &mut total)?;
                        a = reader1.next().transpose()?;
                        b = reader2.next().transpose()?;
                        if a.is_none() {
                            let flag = recheck_at_eof(
                                1,
                                &prev_prev[0],
                                &mut prev[0],
                                &mut unsorted[0],
                                mode,
                                seen_unpairable,
                            );
                            if emit_flag(&mut out, &mut err, flag)? {
                                std::process::exit(1);
                            }
                        }
                        if b.is_none() {
                            let flag = recheck_at_eof(
                                2,
                                &prev_prev[1],
                                &mut prev[1],
                                &mut unsorted[1],
                                mode,
                                seen_unpairable,
                            );
                            if emit_flag(&mut out, &mut err, flag)? {
                                std::process::exit(1);
                            }
                        }
                    }
                }
            }
            (Some(first), None) => {
                prev_prev[0].clone_from(&prev[0]);
                let flag = check_order(
                    1,
                    first,
                    &mut prev[0],
                    &mut unsorted[0],
                    mode,
                    seen_unpairable,
                );
                if emit_flag(&mut out, &mut err, flag)? {
                    std::process::exit(1);
                }
                seen_unpairable = true;
                print_record(&mut out, first, 0, hidden, separator, &mut total)?;
                a = reader1.next().transpose()?;
                if a.is_none() {
                    let flag = recheck_at_eof(
                        1,
                        &prev_prev[0],
                        &mut prev[0],
                        &mut unsorted[0],
                        mode,
                        seen_unpairable,
                    );
                    if emit_flag(&mut out, &mut err, flag)? {
                        std::process::exit(1);
                    }
                }
            }
            (None, Some(second)) => {
                prev_prev[1].clone_from(&prev[1]);
                let flag = check_order(
                    2,
                    second,
                    &mut prev[1],
                    &mut unsorted[1],
                    mode,
                    seen_unpairable,
                );
                if emit_flag(&mut out, &mut err, flag)? {
                    std::process::exit(1);
                }
                seen_unpairable = true;
                print_record(&mut out, second, 1, hidden, separator, &mut total)?;
                b = reader2.next().transpose()?;
                if b.is_none() {
                    let flag = recheck_at_eof(
                        2,
                        &prev_prev[1],
                        &mut prev[1],
                        &mut unsorted[1],
                        mode,
                        seen_unpairable,
                    );
                    if emit_flag(&mut out, &mut err, flag)? {
                        std::process::exit(1);
                    }
                }
            }
            (None, None) => break,
        }
    }
    err.flush()?;

    // GNU prints the --total summary before the final sortedness verdict.
    if args.total {
        write!(out, "{}\t{}\t{}\ttotal", total[0], total[1], total[2])?;
        out.write_all(&[separator])?;
    }
    out.flush()?;

    // GNU: after processing, if either input was flagged unsorted, print the
    // general diagnostic (via main's error handler) and exit 1.
    if unsorted[0] || unsorted[1] {
        return Err(io::Error::other("input is not in sorted order"));
    }
    Ok(())
}

/// Runs the order check for one consumed line and advances that file's
/// previous-line history.
fn check_order(
    file_no: usize,
    line: &[u8],
    prev: &mut Option<Vec<u8>>,
    unsorted: &mut bool,
    mode: cli::CheckOrderMode,
    seen_unpairable: bool,
) -> OrderFlag {
    let active = match mode {
        cli::CheckOrderMode::Disabled => false,
        cli::CheckOrderMode::Enabled => true,
        cli::CheckOrderMode::Default => seen_unpairable,
    };
    let mut flag = OrderFlag::InOrder;
    if active {
        if let Some(previous) = prev {
            if line < previous.as_slice() && !*unsorted {
                *unsorted = true;
                flag = if mode == cli::CheckOrderMode::Enabled {
                    OrderFlag::Fatal(file_no)
                } else {
                    OrderFlag::Warned(file_no)
                };
            }
        }
    }
    *prev = Some(line.to_vec());
    flag
}

/// GNU re-runs the order check on a file's final pair once the file ends:
/// unpairability discovered only at the last line would otherwise hide an
/// inversion between the two trailing lines.
fn recheck_at_eof(
    file_no: usize,
    prev_prev: &Option<Vec<u8>>,
    prev: &mut Option<Vec<u8>>,
    unsorted: &mut bool,
    mode: cli::CheckOrderMode,
    seen_unpairable: bool,
) -> OrderFlag {
    let active = match mode {
        cli::CheckOrderMode::Disabled => false,
        cli::CheckOrderMode::Enabled => true,
        cli::CheckOrderMode::Default => seen_unpairable,
    };
    if let (Some(previous), Some(last)) = (prev_prev.as_ref(), prev.as_ref()) {
        if active && last.as_slice() < previous.as_slice() && !*unsorted {
            *unsorted = true;
            return if mode == cli::CheckOrderMode::Enabled {
                OrderFlag::Fatal(file_no)
            } else {
                OrderFlag::Warned(file_no)
            };
        }
    }
    OrderFlag::InOrder
}

#[allow(clippy::too_many_arguments)]
fn print_record<W: Write>(
    out: &mut W,
    record: &[u8],
    column: usize,
    hidden: [bool; 3],
    separator: u8,
    total: &mut [u64; 3],
) -> io::Result<()> {
    // Counted even when the column is suppressed, like GNU.
    total[column] += 1;
    if hidden[column] {
        return Ok(());
    }
    for _ in 0..hidden[..column].iter().filter(|hide| !**hide).count() {
        out.write_all(b"\t")?;
    }
    out.write_all(record)?;
    out.write_all(&[separator])
}
