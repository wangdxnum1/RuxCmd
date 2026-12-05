//! GNU-verified diagnostics for input files that cannot be opened.
//!
//! Every exit code and message below is the output of GNU sed 4.9 (Git for
//! Windows) for the same invocation; compare against GNU instead of
//! editing an expected value by hand.

use std::process::{Command, Output};

fn sed_with(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sed"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn names_no_windows_file_can_have_are_missing() {
    // GNU reports ENOENT for a control character in a name; Windows
    // rejects the name itself.
    for name in ["a\tb", "a b", "no pe"] {
        let output = sed_with(&["-n", "1p", name]);
        assert_eq!(output.status.code(), Some(2), "exit code for {name:?}");
        assert!(output.stdout.is_empty(), "stdout for {name:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("sed: can't read {name}: No such file or directory\n"),
            "stderr for {name:?}"
        );
    }
}

#[test]
fn a_component_beyond_the_file_system_limit_is_too_long() {
    // GNU: ENAMETOOLONG. Windows itself reports such a name as missing.
    let name = "l".repeat(300);
    let output = sed_with(&["-n", "1p", &name]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("sed: can't read {name}: File name too long\n")
    );

    // A script file is reported the same way, with GNU's own exit status.
    let output = sed_with(&["-n", "-f", &name]);
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("sed: couldn't open file {name}: File name too long\n")
    );
}
