//! Differential-scan regressions: match GNU join's sorted-merge behavior
//! (no extra output for a repeated out-of-order key), plus -a/-v/-o.
//! Each fixture mirrors the scan case: a 1 / b 2 / a 3 / c 4 against
//! a X / b Y / e Z.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Distinguishes fixtures within one test process. Tests run in parallel, so
/// every fixture needs its own file: a shared path lets one test truncate it
/// while another test's `join` is reading (observed as empty output in CI).
static FIXTURE_SEQ: AtomicUsize = AtomicUsize::new(0);

fn run(args: &[&str]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_join"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn join");
    child
        .stdin
        .take()
        .expect("stdin pipe")
        .write_all(b"")
        .expect("failed to close stdin");
    child.wait_with_output().expect("failed to wait for join")
}

fn fixture(tag: &str, contents: &str) -> PathBuf {
    let seq = FIXTURE_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "ruxcmd-join-{tag}-{}-{seq}.txt",
        std::process::id()
    ));
    std::fs::write(&path, contents).expect("failed to write fixture");
    path
}

fn pair() -> (PathBuf, PathBuf) {
    (
        fixture("gnu1", "a 1\nb 2\na 3\nc 4\n"),
        fixture("gnu2", "a X\nb Y\ne Z\n"),
    )
}

#[test]
fn basic_join_stops_at_file2_exhaustion() {
    let (f1, f2) = pair();
    let out = run(&[f1.to_string_lossy().as_ref(), f2.to_string_lossy().as_ref()]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a 1 X\nb 2 Y\n");
}

#[test]
fn explicit_join_fields_match_default() {
    let (f1, f2) = pair();
    let out = run(&[
        "-1",
        "1",
        "-2",
        "1",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a 1 X\nb 2 Y\n");
}

#[test]
fn unpaired_file1_lines_are_appended() {
    let (f1, f2) = pair();
    let out = run(&[
        "-a1",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a 1 X\nb 2 Y\na 3\nc 4\n");
}

#[test]
fn output_format_selects_fields() {
    let (f1, f2) = pair();
    let out = run(&[
        "-o",
        "1.1,2.2",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a X\nb Y\n");
}

#[test]
fn unpaired_file2_lines_are_appended() {
    let (f1, f2) = pair();
    let out = run(&[
        "-a2",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a 1 X\nb 2 Y\ne Z\n");
}

#[test]
fn only_unpaired_file1_suppresses_matches() {
    let (f1, f2) = pair();
    let out = run(&[
        "-v1",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a 3\nc 4\n");
}

#[test]
fn only_unpaired_file2_suppresses_matches() {
    let (f1, f2) = pair();
    let out = run(&[
        "-v2",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"e Z\n");
}

#[test]
fn output_format_empty_for_missing_fields_on_unpaired_lines() {
    let (f1, f2) = pair();
    let out = run(&[
        "-a1",
        "-o",
        "1.1,2.2",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a X\nb Y\na \nc \n");
}

#[test]
fn zero_selects_join_key_in_output_format() {
    let (f1, f2) = pair();
    let out = run(&[
        "-o",
        "0,1.2,2.2",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a 1 X\nb 2 Y\n");
}

#[test]
fn output_format_missing_field_is_empty_not_key() {
    // GNU -o 1.2,2.2 on `a` / `a X`: field 2 of file1 is absent (empty),
    // field 2 of file2 is X. Bytes: space, X, newline.
    let f1 = fixture("missing1", "a\n");
    let f2 = fixture("missing2", "a X\n");
    let out = run(&[
        "-o",
        "1.2,2.2",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b" X\n");
}

#[test]
fn output_format_key_field_still_selects_key() {
    let f1 = fixture("key1", "a\n");
    let f2 = fixture("key2", "a X\n");
    let out = run(&[
        "-o",
        "1.1,2.1",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a a\n");
    let out = run(&[
        "-o",
        "1.2,2.2,2.3",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b" X \n");
}

#[test]
fn invalid_field_specifier_and_field_number_are_rejected() {
    // GNU accepts only -a1/-a2; -a3/-a5 are invalid.
    let (f1, f2) = pair();
    let out = run(&[
        "-o",
        "0.1",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        out.stderr,
        // GNU quotes with the locale's marks; no LC_* is set here, so straight.
        "join: invalid field specifier: '0.1'\n".as_bytes()
    );
    for bad in ["3", "5"] {
        let flag = format!("-a{}", bad);
        let out = run(&[
            &flag,
            f1.to_string_lossy().as_ref(),
            f2.to_string_lossy().as_ref(),
        ]);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(
            out.stderr,
            format!("join: invalid field number: '{}'\n", bad).into_bytes()
        );
    }
}

#[test]
fn nocheck_order_is_accepted_and_matches_default() {
    let (f1, f2) = pair();
    let p1 = f1.to_string_lossy();
    let p2 = f2.to_string_lossy();
    let baseline = run(&[p1.as_ref(), p2.as_ref()]);
    let with_flag = run(&["--nocheck-order", p1.as_ref(), p2.as_ref()]);
    assert_eq!(baseline.status.code(), Some(0));
    assert_eq!(with_flag.status.code(), Some(0));
    assert_eq!(with_flag.stdout, baseline.stdout);
    assert_eq!(with_flag.stderr, baseline.stderr);
}

#[test]
fn matching_groups_form_a_cross_product() {
    let f1 = fixture("cross1", "a A1\na A2\na A3\n");
    let f2 = fixture("cross2", "a B1\na B2\n");
    let out = run(&[f1.to_string_lossy().as_ref(), f2.to_string_lossy().as_ref()]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout,
        b"a A1 B1\na A1 B2\na A2 B1\na A2 B2\na A3 B1\na A3 B2\n"
    );
}

#[test]
fn custom_delimiter_joins_and_formats_output() {
    let f1 = fixture("delim1", "a:1\nb:2\n");
    let f2 = fixture("delim2", "a:X\nb:Y\n");
    let out = run(&[
        "-t",
        ":",
        f1.to_string_lossy().as_ref(),
        f2.to_string_lossy().as_ref(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a:1:X\nb:2:Y\n");
}
