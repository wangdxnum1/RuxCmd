//! RED→GREEN integration tests for the Round 44 review findings.
//! All expected values were probed against `/usr/bin/sed` (GNU sed).

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn sed(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sed"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.as_mut().unwrap().write_all(input);
    drop(child.stdin.take());
    child.wait_with_output().unwrap()
}

// --- Bug 1: addr2 must never be tested on the line that opened the range ---

#[test]
fn regex_addr2_does_not_close_on_opening_line_delete() {
    let out = sed(&["1,/a/d"], b"a\nb\nc\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"", "GNU: printf 'a\\nb\\nc\\n' | sed '1,/a/d'");
}

#[test]
fn regex_addr2_does_not_close_on_opening_line_print() {
    let out = sed(&["-n", "2,/b/p"], b"a\nb\nc\nd\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout, b"b\nc\nd\n",
        "GNU: printf 'a\\nb\\nc\\nd\\n' | sed -n '2,/b/p'"
    );
}

// --- Bug 2: inline c text prints unconditionally, even under -n ---

#[test]
fn change_text_prints_with_quiet() {
    let out = sed(&["-n", "c foo"], b"a\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"foo\n", "GNU: printf 'a\\n' | sed -n 'c foo'");
}

#[test]
fn range_change_text_prints_once_with_quiet() {
    let out = sed(&["-n", "2,/c/c X"], b"a\nb\nc\nd\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout, b"X\n",
        "GNU: printf 'a\\nb\\nc\\nd\\n' | sed -n '2,/c/c X'"
    );
}

// --- Bug 3: inline a/i/c text must not overwrite or swallow later commands ---

#[test]
fn multiple_append_expressions_queue_in_order() {
    let out = sed(&["-e", "a one", "-e", "a two"], b"a\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout, b"a\none\ntwo\n",
        "GNU: printf 'a\\n' | sed -e 'a one' -e 'a two'"
    );
}

#[test]
fn inline_append_text_includes_semicolon_and_trailing_text() {
    let out = sed(&["a one; p"], b"a\nb\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout, b"a\none; p\nb\none; p\n",
        "GNU: printf 'a\\nb\\n' | sed 'a one; p' (inline text runs to end of expression)"
    );
}

#[test]
fn inline_change_evaluates_later_commands() {
    let out = sed(&["-e", "c C", "-e", "p"], b"a\nb\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout, b"C\nC\n",
        "GNU: printf 'a\\nb\\n' | sed -e 'c C' -e 'p'"
    );
}

// --- Bug 5 (Round 44): `N~0` was rejected. GNU accepts a zero step: the
// address degenerates into the plain line address. Only a bare line address
// 0 is an error, unless a regex follows it. Re-derived from GNU sed 4.9. ---

#[test]
fn zero_step_address_is_the_plain_line_address() {
    let out = sed(&["1~0p"], b"a\nb\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout, b"a\na\nb\n",
        "GNU: printf 'a\\nb\\n' | sed '1~0p'"
    );
    let out = sed(&["2~0d"], b"a\nb\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"a\n", "GNU: printf 'a\\nb\\n' | sed '2~0d'");
}

#[test]
fn line_address_zero_errors_unless_a_regex_follows() {
    for script in ["0d", "0c x", "0!d", "0,+1d", "0,2d", "0~0p"] {
        let out = sed(&[script], b"a\nb\n");
        assert_eq!(out.status.code(), Some(1), "script {script} must fail");
        assert_eq!(out.stdout, b"", "script {script} must not emit output");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("invalid usage of line address 0"),
            "stderr for {script} was: {stderr}"
        );
    }
}

#[test]
fn zero_address_with_regex_end_starts_at_the_first_line() {
    let out = sed(&["0,/b/d"], b"a\nb\nc\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout, b"c\n",
        "GNU: printf 'a\\nb\\nc\\n' | sed '0,/b/d'"
    );
}
