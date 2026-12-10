use assert_cmd::cargo::cargo_bin_cmd;

#[test]
fn explicit_delimiter_is_kept_in_output() {
    cargo_bin_cmd!("numfmt")
        .args(["-d", ",", "--to=si", "--field=2"])
        .write_stdin("a,4096\n")
        .assert()
        .success()
        .stdout("a,4.1K\n");
}

#[test]
fn explicit_delimiter_does_not_fold_consecutive_separators() {
    cargo_bin_cmd!("numfmt")
        .args(["-d", ",", "--to=si", "--field=3"])
        .write_stdin(",,1000\n")
        .assert()
        .success()
        .stdout(",,1.0K\n");
    cargo_bin_cmd!("numfmt")
        .args(["-d", ",", "--to=si"])
        .write_stdin("1,,2\n")
        .assert()
        .success()
        .stdout("1,,2\n");
}

#[test]
fn from_auto_uses_1000_for_k_and_1024_for_ki() {
    cargo_bin_cmd!("numfmt")
        .args(["--from=auto"])
        .write_stdin("1K\n")
        .assert()
        .success()
        .stdout("1000\n");
    cargo_bin_cmd!("numfmt")
        .args(["--from=auto"])
        .write_stdin("1Ki\n")
        .assert()
        .success()
        .stdout("1024\n");
    cargo_bin_cmd!("numfmt")
        .args(["--from=auto"])
        .write_stdin("1M\n")
        .assert()
        .success()
        .stdout("1000000\n");
    cargo_bin_cmd!("numfmt")
        .args(["--from=auto"])
        .write_stdin("1Mi\n")
        .assert()
        .success()
        .stdout("1048576\n");
}

#[test]
fn default_whitespace_mode_still_folds_and_joins_with_space() {
    cargo_bin_cmd!("numfmt")
        .args(["--to=si"])
        .write_stdin("  1000   2\n")
        .assert()
        .success()
        .stdout("1.0K 2\n");
}

#[test]
fn invalid_csv_keeps_header_and_prefix_then_aborts() {
    cargo_bin_cmd!("numfmt")
        .args(["-d,", "--field=2", "--header=1", "--from=auto", "--to=si"])
        .write_stdin("h1,h2,h3\n1,,1024\n2,,2048\n")
        .assert()
        .code(2)
        .stdout("h1,h2,h3\n1,")
        .stderr("numfmt: invalid number: ''\n");
}

#[test]
fn invalid_row_keeps_completed_output() {
    cargo_bin_cmd!("numfmt")
        .args(["-d,", "--field=2"])
        .write_stdin("ok,10,end\nbad,no,end\nlater,20,end\n")
        .assert()
        .code(2)
        .stdout("ok,10,end\nbad,")
        .stderr("numfmt: invalid number: 'no'\n");
}

#[test]
fn invalid_conversion_stops_positional_arguments() {
    cargo_bin_cmd!("numfmt")
        .args(["10", "no", "20"])
        .assert()
        .code(2)
        .stdout("10\n")
        .stderr("numfmt: invalid number: 'no'\n");
}

#[test]
fn invalid_conversion_stops_file_input() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.txt");
    std::fs::write(&input, "10\nno\n20\n").unwrap();
    cargo_bin_cmd!("numfmt")
        .arg(input)
        .assert()
        .code(2)
        .stdout("10\n")
        .stderr("numfmt: invalid number: 'no'\n");
}

#[test]
fn round_up_with_units_preserves_input_precision() {
    cargo_bin_cmd!("numfmt")
        .args(["--round=up", "--to-unit=1000", "--suffix=B"])
        .write_stdin("1025\n-1025\n1024.5\n-1024.5\n")
        .assert()
        .success()
        .stdout("2B\n-1B\n1.1B\n-1.0B\n")
        .stderr("");
}

#[test]
fn round_down_with_units_preserves_input_precision() {
    cargo_bin_cmd!("numfmt")
        .args(["--round=down", "--to-unit=1000", "--suffix=B"])
        .write_stdin("1025\n-1025\n1024.5\n-1024.5\n")
        .assert()
        .success()
        .stdout("1B\n-2B\n1.0B\n-1.1B\n")
        .stderr("");
}

#[test]
fn plain_precision_preserves_input_suffix_but_not_scale_suffix() {
    cargo_bin_cmd!("numfmt")
        .args(["--from=auto", "--suffix=B", "--round=down"])
        .write_stdin("1.20B\n0.58B\n1.2KB\n")
        .assert()
        .success()
        .stdout("1.20B\n0.58B\n1200B\n")
        .stderr("");
}

#[test]
fn plain_precision_does_not_overflow_rounding_factor() {
    let decimal = format!("1.{}\n", "0".repeat(320));
    cargo_bin_cmd!("numfmt")
        .write_stdin(decimal.clone())
        .assert()
        .success()
        .stdout(decimal)
        .stderr("");
}

#[test]
fn positive_padding_right_aligns() {
    cargo_bin_cmd!("numfmt")
        .arg("--padding=8")
        .write_stdin("10\n2\n33\n1\n")
        .assert()
        .success()
        .stdout("      10\n       2\n      33\n       1\n")
        .stderr("");
}

#[test]
fn negative_padding_left_aligns() {
    cargo_bin_cmd!("numfmt")
        .arg("--padding=-8")
        .write_stdin("10\n2\n33\n1\n")
        .assert()
        .success()
        .stdout("10      \n2       \n33      \n1       \n")
        .stderr("");
}

#[test]
fn padding_counts_only_the_formatted_field_and_is_a_minimum() {
    cargo_bin_cmd!("numfmt")
        .args([
            "-d,",
            "--field=2",
            "--header=1",
            "--suffix=B",
            "--padding=-4",
        ])
        .write_stdin("a,b,c\nleft,2,right\nleft,12345,right\n")
        .assert()
        .success()
        .stdout("a,b,c\nleft,2B  ,right\nleft,12345B,right\n")
        .stderr("");
}
