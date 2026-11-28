//! Convert and copy a file block by block - a Windows port of GNU dd's core
//! subset: if/of/bs/ibs/obs/count/skip/seek/status, conv=notrunc/sync/
//! fullblock/nocreat and iflag=fullblock.

mod conv_tables;

use std::io::{Read, Seek, SeekFrom, Write};

/// Byte-level conversions selected by `conv=`.
#[derive(Clone, Copy, PartialEq)]
enum Conversion {
    Ascii,
    Ebcdic,
    Ibm,
}

const HELP: &str = "Usage: dd [OPERAND]...\n  \
or:    dd OPTION\n\
Copy a file, converting and formatting according to the operands.\n\n\
  bs=N        read and write up to N bytes at a time (default: 512)\n\
  count=N     copy only N input blocks\n\
  ibs=N       read up to N bytes at a time\n\
  if=FILE     read from FILE instead of standard input\n\
  obs=N       write N bytes at a time\n\
  of=FILE     write to FILE instead of standard output\n\
  seek=N      skip N obs-sized blocks in the output\n\
  skip=N      skip N ibs-sized blocks in the input\n\
  status=LEVEL  none | noxfer\n\
  cbs=BYTES   conversion record size for conv=block/unblock\n\
  conv=LIST   notrunc, sync, fullblock, nocreat, noerror, swab, block,\n\
              unblock, ucase, lcase\n\
  iflag=LIST  fullblock (accumulate full input blocks, as conv=fullblock)\n\n\
N may be followed by c (1), w (2), b (512), kB (1000), K (1024), MB, M, GB, G.";

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();

    if argv.iter().any(|a| a == "--help") {
        println!("{HELP}");
        return;
    }
    if argv.iter().any(|a| a == "--version") {
        println!("dd {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let mut opts = Opts::default();
    for arg in &argv {
        apply_operand(&mut opts, arg);
    }

    let started = std::time::Instant::now();
    let stats = run_copy(&opts).unwrap_or_else(|e| {
        eprintln!("dd: {}", e);
        std::process::exit(1);
    });
    let elapsed = started.elapsed().as_secs_f64().max(0.0000001);

    if opts.status != Status::None {
        if opts.status != Status::Noxfer {
            eprintln!("{}+{} records in", stats.full_in, stats.partial_in);
        }
        eprintln!("{}+{} records out", stats.full_out, stats.partial_out);
        eprintln!(
            "{} bytes copied, {:.7} s, {:.1} kB/s",
            stats.bytes,
            elapsed,
            stats.bytes as f64 / 1024.0 / elapsed
        );
    }
}

#[derive(Default)]
struct Opts {
    input: Option<String>,
    output: Option<String>,
    bs: u64,
    ibs: u64,
    obs: u64,
    count: Option<u64>,
    skip: u64,
    seek: u64,
    status: Status,
    no_trunc: bool,
    sync_pad: bool,
    no_error: bool,
    swab: bool,
    /// conv=block: newline-delimited records become cbs-sized space-padded
    /// records; overlong lines are truncated.
    block: bool,
    /// conv=unblock: cbs-sized records lose their trailing spaces and gain a
    /// newline.
    unblock: bool,
    cbs: u64,
    ucase: bool,
    lcase: bool,
    /// conv=ascii/ebcdic/ibm; mutually exclusive like GNU dd.
    conversion: Option<Conversion>,
    full_block: bool,
    no_creat: bool,
}

#[derive(Default, PartialEq, Eq)]
enum Status {
    #[default]
    Default,
    None,
    Noxfer,
}

struct Stats {
    full_in: u64,
    partial_in: u64,
    full_out: u64,
    partial_out: u64,
    bytes: u64,
}

fn apply_operand(opts: &mut Opts, arg: &str) {
    let Some((key, value)) = arg.split_once('=') else {
        eprintln!("dd: invalid operand '{}'", arg);
        eprintln!("Try 'dd --help' for more information.");
        std::process::exit(1);
    };
    match key {
        "if" => opts.input = Some(value.to_string()),
        "of" => opts.output = Some(value.to_string()),
        "bs" => {
            let n = parse_size(value);
            opts.bs = n;
            opts.ibs = n;
            opts.obs = n;
        }
        "ibs" => opts.ibs = parse_size(value),
        "obs" => opts.obs = parse_size(value),
        "count" => opts.count = Some(parse_size(value)),
        "skip" => opts.skip = parse_size(value),
        "seek" => opts.seek = parse_size(value),
        "status" => match value {
            "none" => opts.status = Status::None,
            "noxfer" => opts.status = Status::Noxfer,
            _ => {
                eprintln!("dd: invalid status level '{}'", value);
                std::process::exit(1);
            }
        },
        "conv" => {
            for conversion in value.split(',') {
                match conversion {
                    "notrunc" => opts.no_trunc = true,
                    "sync" => opts.sync_pad = true,
                    "fullblock" => opts.full_block = true,
                    "nocreat" => opts.no_creat = true,
                    "noerror" => opts.no_error = true,
                    "swab" => opts.swab = true,
                    "block" => {
                        if opts.unblock {
                            eprintln!("dd: cannot combine block and unblock");
                            std::process::exit(1);
                        }
                        opts.block = true;
                    }
                    "unblock" => {
                        if opts.block {
                            eprintln!("dd: cannot combine block and unblock");
                            std::process::exit(1);
                        }
                        opts.unblock = true;
                    }
                    "ucase" => {
                        if opts.lcase {
                            eprintln!("dd: cannot combine lcase and ucase");
                            std::process::exit(1);
                        }
                        opts.ucase = true;
                    }
                    "lcase" => {
                        if opts.ucase {
                            eprintln!("dd: cannot combine lcase and ucase");
                            std::process::exit(1);
                        }
                        opts.lcase = true;
                    }
                    "ascii" => set_conversion(opts, Conversion::Ascii),
                    "ebcdic" => set_conversion(opts, Conversion::Ebcdic),
                    "ibm" => set_conversion(opts, Conversion::Ibm),
                    other => {
                        eprintln!("dd: invalid conversion: '{}'", other);
                        eprintln!("Try 'dd --help' for more information.");
                        std::process::exit(1);
                    }
                }
            }
        }
        "cbs" => opts.cbs = parse_size(value),
        "iflag" => {
            for flag in value.split(',') {
                match flag {
                    "fullblock" => opts.full_block = true,
                    other => {
                        eprintln!("dd: invalid input flag: '{}'", other);
                        eprintln!("Try 'dd --help' for more information.");
                        std::process::exit(1);
                    }
                }
            }
        }
        _ => {
            eprintln!("dd: unrecognized operand '{}'", arg);
            eprintln!("Try 'dd --help' for more information.");
            std::process::exit(1);
        }
    }
}

/// Parse a GNU dd block size: digits plus an optional multiplier suffix
/// (c=1, w=2, b=512, K/KiB=1024, KB=1000, M/G with their kB variants).
fn parse_size(raw: &str) -> u64 {
    let lower = raw.to_ascii_lowercase();
    let (digits, multiplier) = if let Some(rest) = lower.strip_prefix("0x") {
        let n = u64::from_str_radix(rest, 16).unwrap_or_else(|_| bad_size(raw));
        return n;
    } else {
        let split = lower.find(|c: char| c.is_ascii_alphabetic());
        match split {
            Some(idx) => (&lower[..idx], lower[idx..].to_string()),
            None => (lower.as_str(), String::new()),
        }
    };
    let num: u64 = digits.parse().unwrap_or_else(|_| bad_size(raw));
    let mult = ruxcmd_core::sizeword::multiplier_dd(&multiplier).unwrap_or_else(|| bad_size(raw));
    num.checked_mul(mult).unwrap_or_else(|| bad_size(raw))
}

fn bad_size(raw: &str) -> ! {
    eprintln!("dd: invalid number: '{}'", raw);
    std::process::exit(1);
}

/// Records conv=ascii/ebcdic/ibm, rejecting a second one like GNU dd
/// ("conflicting conversion").
/// Records conv=ascii/ebcdic/ibm, exiting on a second one like GNU dd
/// ("cannot combine any two of {ascii,ebcdic,ibm}").
fn set_conversion(opts: &mut Opts, conversion: Conversion) {
    if opts.conversion.replace(conversion).is_some() {
        eprintln!("dd: cannot combine any two of {{ascii,ebcdic,ibm}}");
        eprintln!("Try 'dd --help' for more information.");
        std::process::exit(1);
    }
}

fn run_copy(opts: &Opts) -> Result<Stats, String> {
    let ibs = if opts.ibs > 0 { opts.ibs } else { 512 };
    let obs = if opts.obs > 0 { opts.obs } else { 512 };

    let mut input: Box<dyn Read> = match &opts.input {
        Some(name) if name != "-" => Box::new(
            std::fs::File::open(name).map_err(|e| format!("failed to open '{name}': {e}"))?,
        ),
        _ => Box::new(std::io::stdin()),
    };

    // skip: discard whole ibs-sized blocks from the input.
    let mut skipped: u64 = 0;
    let mut sink = [0u8; 65536];
    while skipped < opts.skip {
        let want = (ibs.min(sink.len() as u64)) as usize;
        let got = read_some(&mut input, &mut sink[..want])?;
        if got == 0 {
            break; // input shorter than the skip region
        }
        skipped += 1;
    }

    let mut output = build_output(opts)?;
    if opts.seek > 0 {
        let offset = opts
            .seek
            .checked_mul(obs)
            .ok_or_else(|| "seek offset too large".to_string())?;
        output.seek_to(offset)?;
    }

    let mut stats = Stats {
        full_in: 0,
        partial_in: 0,
        full_out: 0,
        partial_out: 0,
        bytes: 0,
    };
    let mut written_this_block = 0u64;
    let mut block = vec![0u8; ibs as usize];
    let mut blocks_copied: u64 = 0;
    let mut swab_carry: Option<u8> = None;
    let mut converter = if (opts.block || opts.unblock) && opts.cbs > 0 {
        Some(RecordConverter::new(opts.block, opts.cbs as usize))
    } else {
        None
    };
    let mut converted: Vec<u8> = Vec::new();

    loop {
        if let Some(limit) = opts.count
            && blocks_copied >= limit
        {
            break;
        }
        let mut got = match read_block_opt(&mut input, &mut block, opts.no_error, opts.full_block) {
            Ok(n) => n,
            Err(_) => break,
        };
        if got == 0 {
            break;
        }
        blocks_copied += 1;
        // Count input records on the raw read, before conv=sync pads the
        // block: GNU dd 8.32 reports a short read padded up to ibs as a
        // partial input record.
        if got == block.len() {
            stats.full_in += 1;
        } else {
            stats.partial_in += 1;
        }
        // Conversion order probe-verified against GNU dd 8.32: conv=sync
        // pads the input block first, then conv=swab (its odd trailing byte
        // is carried into the next block), then conv=block/unblock, then the
        // case and table conversions.
        if opts.sync_pad && got < block.len() {
            for b in &mut block[got..] {
                *b = 0;
            }
            got = block.len();
        }
        converted.clear();
        if opts.swab {
            let mut payload = Vec::with_capacity(got as usize + 1);
            if let Some(carry) = swab_carry.take() {
                payload.push(carry);
            }
            payload.extend_from_slice(&block[..got]);
            let len = payload.len();
            for i in 0..len / 2 {
                payload.swap(2 * i, 2 * i + 1);
            }
            if len % 2 == 1 {
                swab_carry = payload.pop();
            }
            if let Some(recorder) = converter.as_mut() {
                recorder.feed(&payload, &mut converted);
            } else {
                converted.extend_from_slice(&payload);
            }
        } else if let Some(recorder) = converter.as_mut() {
            recorder.feed(&block[..got], &mut converted);
        } else {
            converted.extend_from_slice(&block[..got]);
        }
        apply_byte_conversions(opts, &mut converted);
        write_window(
            &mut output,
            &mut written_this_block,
            &mut stats,
            obs,
            &converted,
        )?;
    }
    // GNU flushes the pending swab byte and any pending conversion record
    // when copying ends, including at a count limit.
    converted.clear();
    if let Some(carry) = swab_carry.take() {
        if let Some(recorder) = converter.as_mut() {
            recorder.feed(&[carry], &mut converted);
            recorder.finish(&mut converted);
        } else {
            converted.push(carry);
        }
    } else if let Some(recorder) = converter.as_mut() {
        recorder.finish(&mut converted);
    }
    if !converted.is_empty() {
        apply_byte_conversions(opts, &mut converted);
        write_window(
            &mut output,
            &mut written_this_block,
            &mut stats,
            obs,
            &converted,
        )?;
    }
    if written_this_block > 0 {
        stats.partial_out += 1;
    }
    output.flush().map_err(|e| format!("write error: {e}"))?;
    Ok(stats)
}

/// conv=block/unblock reshape the byte stream into fixed cbs-sized records;
/// records span ibs block boundaries, like GNU dd.
struct RecordConverter {
    block: bool,
    cbs: usize,
    record: Vec<u8>,
    /// conv=block: set while discarding the remainder of an overlong line.
    skipping: bool,
}

impl RecordConverter {
    fn new(block: bool, cbs: usize) -> Self {
        Self {
            block,
            cbs,
            record: Vec::new(),
            skipping: false,
        }
    }

    fn feed(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        for &byte in bytes {
            if self.block {
                if byte == b'\n' {
                    if !self.skipping {
                        self.flush_record(out);
                    }
                    self.skipping = false;
                } else if !self.skipping {
                    self.record.push(byte);
                    if self.record.len() == self.cbs {
                        out.append(&mut self.record);
                        self.skipping = true;
                    }
                }
            } else {
                self.record.push(byte);
                if self.record.len() == self.cbs {
                    self.emit_unblocked(out);
                }
            }
        }
    }

    /// Flushes whatever the final input block left pending.
    fn finish(&mut self, out: &mut Vec<u8>) {
        if self.block {
            if !self.skipping && !self.record.is_empty() {
                self.flush_record(out);
            }
        } else if !self.record.is_empty() {
            self.emit_unblocked(out);
        }
        self.record.clear();
        self.skipping = false;
    }

    /// conv=block: pad the record with spaces to cbs.
    fn flush_record(&mut self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.record);
        out.resize(out.len() + (self.cbs - self.record.len()), b' ');
        self.record.clear();
    }

    /// conv=unblock: strip trailing spaces, append a newline.
    fn emit_unblocked(&mut self, out: &mut Vec<u8>) {
        let mut end = self.record.len();
        while end > 0 && self.record[end - 1] == b' ' {
            end -= 1;
        }
        out.extend_from_slice(&self.record[..end]);
        out.push(b'\n');
        self.record.clear();
    }
}

/// The byte-level conversions that run after swab/block/unblock: case first,
/// then the ebcdic table, matching GNU dd's fixed conversion order.
fn apply_byte_conversions(opts: &Opts, data: &mut [u8]) {
    if opts.ucase {
        data.make_ascii_uppercase();
    } else if opts.lcase {
        data.make_ascii_lowercase();
    }
    if let Some(conversion) = opts.conversion {
        let table = match conversion {
            Conversion::Ascii => conv_tables::EBCDIC_TO_ASCII,
            Conversion::Ebcdic => conv_tables::ASCII_TO_EBCDIC,
            Conversion::Ibm => conv_tables::ASCII_TO_IBM,
        };
        for b in data.iter_mut() {
            *b = table[*b as usize];
        }
    }
}

fn write_window(
    output: &mut OutTarget,
    written_this_block: &mut u64,
    stats: &mut Stats,
    obs: u64,
    data: &[u8],
) -> Result<(), String> {
    let mut offset = 0usize;
    while offset < data.len() {
        let take = (obs as usize - *written_this_block as usize).min(data.len() - offset);
        output
            .write_all(&data[offset..offset + take])
            .map_err(|e| format!("write error: {e}"))?;
        offset += take;
        *written_this_block += take as u64;
        stats.bytes += take as u64;
        if *written_this_block == obs {
            stats.full_out += 1;
            *written_this_block = 0;
        }
    }
    Ok(())
}

enum OutTarget {
    File(std::fs::File),
    Stdout(std::io::Stdout),
}

impl Write for OutTarget {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            OutTarget::File(f) => f.write(buf),
            OutTarget::Stdout(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            OutTarget::File(f) => f.flush(),
            OutTarget::Stdout(s) => s.flush(),
        }
    }
}

impl OutTarget {
    fn seek_to(&mut self, offset: u64) -> Result<(), String> {
        match self {
            OutTarget::File(f) => f
                .seek(SeekFrom::Start(offset))
                .map(|_| ())
                .map_err(|e| format!("cannot seek in output: {e}")),
            OutTarget::Stdout(_) => Err("cannot seek on standard output".to_string()),
        }
    }
}

fn build_output(opts: &Opts) -> Result<OutTarget, String> {
    if let Some(name) = &opts.output
        && name != "-"
    {
        let mut options = std::fs::OpenOptions::new();
        // conv=nocreat: the output file must already exist; fail instead of
        // creating it (GNU dd 8.32).
        options.write(true).create(!opts.no_creat);
        options.truncate(!opts.no_trunc);
        let file = options
            .open(name)
            .map_err(|e| format!("failed to open '{name}': {e}"))?;
        return Ok(OutTarget::File(file));
    }
    Ok(OutTarget::Stdout(std::io::stdout()))
}

/// Read one input block. With fullblock (conv=fullblock / iflag=fullblock),
/// keep reading until the buffer is full or the stream ends, merging the
/// short reads a pipe delivers; otherwise return after the first successful
/// read. A zero return means end of stream.
fn read_block_opt(
    reader: &mut dyn Read,
    buf: &mut [u8],
    _no_error: bool,
    full_block: bool,
) -> Result<usize, String> {
    if !full_block {
        return read_some(reader, buf);
    }
    let mut n = 0;
    while n < buf.len() {
        match reader.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read error: {e}")),
        }
    }
    Ok(n)
}

/// Read up to the buffer capacity, looping over short reads; a zero return
/// means end of stream.
fn read_some(reader: &mut dyn Read, buf: &mut [u8]) -> Result<usize, String> {
    let mut n = 0;
    while n == 0 {
        match reader.read(buf) {
            Ok(0) => return Ok(0),
            Ok(k) => n = k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read error: {e}")),
        }
    }
    Ok(n)
}
