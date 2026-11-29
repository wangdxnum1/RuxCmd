mod cli;

use clap::Parser;
use ruxcmd_core::lines::ByteLines;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};

fn main() {
    let args = cli::Cli::parse();
    if args.version {
        println!("uniq 0.1.0");
        return;
    }
    let resolved = cli::resolve(&args);
    if let Err(error) = run(&args, &resolved) {
        eprintln!("uniq: {error}");
        std::process::exit(1);
    }
}

fn run(args: &cli::Cli, resolved: &cli::Resolved) -> io::Result<()> {
    let reader: Box<dyn BufRead> = match args.input.as_deref() {
        Some(path) if path != "-" => Box::new(BufReader::new(File::open(path)?)),
        _ => Box::new(BufReader::new(io::stdin())),
    };
    let separator = if args.zero_terminated { 0 } else { b'\n' };
    // With a second operand the output goes to that file, which is
    // created or truncated (GNU uniq INPUT OUTPUT).
    let mut out: Box<dyn Write> = match args.output.as_deref() {
        Some(path) if path != "-" => Box::new(io::BufWriter::new(File::create(path)?)),
        _ => Box::new(io::BufWriter::new(io::stdout().lock())),
    };
    if let Some(grouping) = resolved.grouping {
        return run_grouped(args, reader, out, separator, grouping);
    }

    // GNU writeline gates: every line is unique, the first of a repeated
    // group, or a later repeat; each class has its own output switch.
    let output_unique = !args.duplicate_only && !resolved.all_repeated;
    let output_first_repeated = !args.unique_only;
    let output_later_repeated = resolved.all_repeated;

    let mut prev: Option<(Vec<u8>, Vec<u8>, usize)> = None; // record, key, seen
                                                            // --all-repeated=separate puts delimiters between duplicate groups only,
                                                            // so the first group start emits nothing.
    let mut groups_seen = false;
    for record in ByteLines::with_separator(reader, separator) {
        let record = record?;
        let key = make_key(&record, args);
        let same = matches!(&prev, Some((_, old_key, _)) if *old_key == key);
        if same {
            let (prev_record, _, seen) = prev.as_mut().unwrap();
            if *seen == 1 {
                // This line turns the group into a repeated one: put the -D
                // delimiter first, then decide the group's first member.
                if output_later_repeated {
                    emit_delimiter(
                        &mut out,
                        resolved.delimit_groups,
                        &mut groups_seen,
                        separator,
                    )?;
                }
                if output_first_repeated && !args.count {
                    write_record(&mut out, prev_record, separator)?;
                }
            }
            *seen += 1;
            if output_later_repeated {
                write_record(&mut out, &record, separator)?;
            }
        } else {
            flush_group(&mut out, prev.as_ref(), args, separator, output_unique)?;
            prev = Some((record, key, 1));
        }
    }
    flush_group(&mut out, prev.as_ref(), args, separator, output_unique)?;
    out.flush()
}

/// Emits the previous group when a new group starts (or at EOF): with -c the
/// count is only known here, so the single decision line prints at group end.
fn flush_group<W: Write>(
    out: &mut W,
    prev: Option<&(Vec<u8>, Vec<u8>, usize)>,
    args: &cli::Cli,
    separator: u8,
    output_unique: bool,
) -> io::Result<()> {
    let Some((record, _, seen)) = prev else {
        return Ok(());
    };
    if args.count {
        if (args.duplicate_only && *seen == 1) || (args.unique_only && *seen > 1) {
            return Ok(());
        }
        write!(out, "{:>7} ", seen)?;
        return write_record(out, record, separator);
    }
    if *seen == 1 && output_unique {
        return write_record(out, record, separator);
    }
    // Repeated groups had their first member decided when the second line
    // arrived; nothing is left to print here.
    Ok(())
}

/// `-D` group delimiters: prepend fires before every duplicate group,
/// separate between groups (the first is suppressed), none never.
fn emit_delimiter<W: Write>(
    out: &mut W,
    method: cli::DelimitGroups,
    groups_seen: &mut bool,
    separator: u8,
) -> io::Result<()> {
    let emit = match method {
        cli::DelimitGroups::None => false,
        cli::DelimitGroups::Prepend => true,
        cli::DelimitGroups::Separate => *groups_seen,
    };
    if emit {
        out.write_all(&[separator])?;
    }
    *groups_seen = true;
    Ok(())
}

/// `--group` prints every line and delimits whole groups of equal lines.
fn run_grouped<W: Write>(
    args: &cli::Cli,
    reader: Box<dyn BufRead>,
    mut out: W,
    separator: u8,
    grouping: cli::Grouping,
) -> io::Result<()> {
    let mut prev_key: Option<Vec<u8>> = None;
    let mut first_group_printed = false;
    for record in ByteLines::with_separator(reader, separator) {
        let record = record?;
        let key = make_key(&record, args);
        let new_group = !matches!(&prev_key, Some(old_key) if *old_key == key);
        if new_group {
            let emit = match grouping {
                cli::Grouping::Prepend | cli::Grouping::Both => true,
                cli::Grouping::Append | cli::Grouping::Separate => first_group_printed,
            };
            if emit {
                out.write_all(&[separator])?;
            }
        }
        out.write_all(&record)?;
        out.write_all(&[separator])?;
        prev_key = Some(key);
        first_group_printed = true;
    }
    if first_group_printed && matches!(grouping, cli::Grouping::Append | cli::Grouping::Both) {
        out.write_all(&[separator])?;
    }
    out.flush()
}

fn make_key(record: &[u8], args: &cli::Cli) -> Vec<u8> {
    let mut position = 0;
    for _ in 0..args.skip_fields.unwrap_or(0) {
        while position < record.len() && matches!(record[position], b' ' | b'\t' | b'\n') {
            position += 1;
        }
        while position < record.len() && !matches!(record[position], b' ' | b'\t' | b'\n') {
            position += 1;
        }
    }
    // -s/--skip-chars skips bytes on top of any skipped fields (GNU).
    position = position.saturating_add(args.skip_chars.unwrap_or(0));
    let key = &record[position.min(record.len())..];
    // -w/--check-chars limits the comparison key to its first N bytes (GNU).
    let key = &key[..key.len().min(args.check_chars.unwrap_or(usize::MAX))];
    if args.ignore_case {
        match std::str::from_utf8(key) {
            Ok(text) => text.to_lowercase().into_bytes(),
            Err(_) => key.iter().map(u8::to_ascii_lowercase).collect(),
        }
    } else {
        key.to_vec()
    }
}

fn write_record<W: Write>(out: &mut W, record: &[u8], separator: u8) -> io::Result<()> {
    out.write_all(record)?;
    out.write_all(&[separator])
}
