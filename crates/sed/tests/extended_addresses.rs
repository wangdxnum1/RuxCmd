//! RED→GREEN integration tests for `sed` a/i/c commands and extended
//! addresses (`N~M`, `N,+K`, `!`). Expected values were probed against the
//! GNU reference `/usr/bin/sed` with input `a\nb\nc\nd\ne\nf\n`.

use std::io::Write;
use std::process::{Command, Output, Stdio};

const SIX: &[u8] = b"a\nb\nc\nd\ne\nf\n";

fn sed(script: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sed"))
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.as_mut().unwrap().write_all(SIX);
    drop(child.stdin.take());
    child.wait_with_output().unwrap()
}

#[test]
fn append_after_line_2() {
    let out = sed("2a appended");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a\nb\nappended\nc\nd\ne\nf\n");
}

#[test]
fn insert_before_line_2() {
    let out = sed("2i inserted");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a\ninserted\nb\nc\nd\ne\nf\n");
}

#[test]
fn change_line_2() {
    let out = sed("2c changed");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a\nchanged\nc\nd\ne\nf\n");
}

#[test]
fn step_address_every_other_line() {
    let out = sed("1~2d");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"b\nd\nf\n");
}

#[test]
fn relative_range_address() {
    let out = sed("2,+1d");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a\nd\ne\nf\n");
}

#[test]
fn negated_address() {
    let out = sed("2!d");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"b\n");
}
