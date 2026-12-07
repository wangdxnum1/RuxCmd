//! GNU-verified diagnostics for unreadable input files: the exit status,
//! the OS error text and the quoting of the file name.
//!
//! Every message below is the output of GNU join (coreutils 8.32, Git for
//! Windows) for the same invocation. The names were passed through MSYS
//! bash so that they reach the program unchanged; compare against GNU
//! instead of editing an expected value by hand.

use std::process::Command;

/// Run join with `name` as the second file and assert GNU's diagnostic.
fn assert_gnu(name: &str, stderr: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_join"))
        .args(["--", env!("CARGO_BIN_EXE_join"), name])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "exit code for {name:?}");
    assert!(output.stdout.is_empty(), "stdout for {name:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("join: {stderr}: No such file or directory\n"),
        "stderr for {name:?}"
    );
}

#[test]
fn ordinary_names_are_printed_as_given() {
    assert_gnu("plain", "plain");
    assert_gnu("a-b_c.d/e,]+%@{}", "a-b_c.d/e,]+%@{}");
    assert_gnu("ab~", "ab~");
}

#[test]
fn shell_special_names_are_quoted() {
    assert_gnu("a b", "'a b'");
    assert_gnu("~ab", "'~ab'");
    assert_gnu("a\"b", "'a\"b'");
    // GNU 8.32 (CI, real coreutils) prints a drive path plain: `:` is not
    // shell-special. (WinuxCmd had quoted it; that was the reference lagging.) A backslash
    // stays quoted: it is shell-special in GNU's list too.
    assert_gnu("C:/nope.txt", "C:/nope.txt");
    assert_gnu("a'b", "\"a'b\"");
    assert_gnu("a'\"b", r#"'a'\''"b'"#);
}

#[test]
fn unprintable_characters_appear_as_escapes() {
    assert_gnu("a\tb", r"'a'$'\t''b'");
    assert_gnu("\tab", r"''$'\t''ab'");
    assert_gnu("a'\tb", r"'a'\'''$'\t''b'");
    assert_gnu("a\t'b", r"'a'$'\t'\''b'");
    assert_gnu("a\t'\tb", r"'a'$'\t'\'''$'\t''b'");
    assert_gnu("a\u{1}b", r"'a'$'\001''b'");
}

#[test]
fn a_component_beyond_the_file_system_limit_is_too_long() {
    // GNU: ENAMETOOLONG. Windows itself reports such a name as missing.
    let name = "l".repeat(300);
    let output = Command::new(env!("CARGO_BIN_EXE_join"))
        .args(["--", env!("CARGO_BIN_EXE_join"), &name])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("join: {name}: File name too long\n")
    );
}

#[test]
fn a_missing_first_file_is_reported_the_same_way() {
    // GNU opens the first file before the second, so only it is named.
    let output = Command::new(env!("CARGO_BIN_EXE_join"))
        .args(["--", "no pe", env!("CARGO_BIN_EXE_join")])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "join: 'no pe': No such file or directory\n"
    );
}
