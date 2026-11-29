//! RED→GREEN integration tests for `sort -M` (month sort), `-k F.C`
//! (field-character key offsets), and GNU `-b` semantics (only affects
//! explicit key extraction, never the default whole-line comparison).
//! Expected values are taken from direct probes of /usr/bin/sort.

use assert_cmd::cargo::cargo_bin_cmd;

fn sort_args(args: &[&str], input: &str) -> assert_cmd::assert::Assert {
    cargo_bin_cmd!("sort")
        .args(args)
        .write_stdin(input)
        .assert()
}

// --- -M month sort ------------------------------------------------------------

#[test]
fn m_sorts_month_abbreviations() {
    sort_args(&["-M"], "Jan\nMar\nFeb\n")
        .success()
        .stdout("Jan\nFeb\nMar\n");
}

#[test]
fn m_unknown_strings_sort_before_months() {
    // GNU: unknown text (value 0) precedes Jan, then months in calendar order.
    sort_args(&["-M"], "Foo\nJan\nmar\nDec\n")
        .success()
        .stdout("Foo\nJan\nmar\nDec\n");
}

#[test]
fn m_duplicates_and_case_insensitivity() {
    sort_args(&["-M"], "Jan\nFeb\nJan\nDec\nmar\n")
        .success()
        .stdout("Jan\nJan\nFeb\nmar\nDec\n");
}

#[test]
fn m_ignores_leading_blanks_before_month_prefix() {
    // GNU -M recognizes the month after leading blanks; ties fall back to
    // whole-line byte order ("\t" < " " < no blank).
    sort_args(&["-M"], "  Mar\n Dec\nJan\n\tFeb\n")
        .success()
        .stdout("Jan\n\tFeb\n  Mar\n Dec\n");
}

#[test]
fn m_accepts_longer_words_with_month_prefix() {
    // January/Janx share month 1 with Jan; GNU ties break by whole line.
    sort_args(&["-M"], "January\nJanx\nJan\nFeb\n")
        .success()
        .stdout("Jan\nJanuary\nJanx\nFeb\n");
}

#[test]
fn m_with_u_dedups_by_month_number() {
    sort_args(&["-M", "-u"], "Jan\njan\nFeb\n")
        .success()
        .stdout("Jan\nFeb\n");
    sort_args(&["-M", "-u"], "Jan a\nJan b\nFeb x\n")
        .success()
        .stdout("Jan a\nFeb x\n");
}

// --- last-specified comparison mode (-M vs -n/-g/-h) -------------------------

const MODE_FIXTURE: &str = "Jan\nMar\nFeb\n10\n";

#[test]
fn last_mode_flag_wins_m_then_n() {
    // GNU: `-M -n` uses numeric order; non-numeric months compare as 0 and
    // tie-break by whole line (Feb < Jan < Mar), then 10 follows.
    sort_args(&["-M", "-n"], MODE_FIXTURE)
        .success()
        .stdout("Feb\nJan\nMar\n10\n");
}

#[test]
fn last_mode_flag_wins_n_then_m() {
    // GNU: `-n -M` uses month order; "10" is an unknown month (0) and sorts
    // before Jan.
    sort_args(&["-n", "-M"], MODE_FIXTURE)
        .success()
        .stdout("10\nJan\nFeb\nMar\n");
}

#[test]
fn last_mode_flag_wins_with_u() {
    // With -M -n the key mode is numeric, so all months are 0 and `-u`
    // collapses them to the first (Jan); 10 survives as a distinct key.
    sort_args(&["-M", "-n", "-u"], "Jan\nJan\nMar\n")
        .success()
        .stdout("Jan\n");
    // Probing the full fixture confirms the mode affects dedup: Feb/Jan/Mar
    // collapse to one line, but 10 remains.
    sort_args(&["-M", "-n", "-u"], MODE_FIXTURE)
        .success()
        .stdout("Jan\n10\n");
}

#[test]
fn last_mode_flag_wins_with_key() {
    // The selected field (field 2) decides: with -M last, 10 sorts first;
    // with -n last, all month names are 0 and the input order is preserved.
    sort_args(&["-M", "-n", "-k2"], "x Jan\ny Feb\nz 10\n")
        .success()
        .stdout("x Jan\ny Feb\nz 10\n");
    sort_args(&["-n", "-M", "-k2"], "x Jan\ny Feb\nz 10\n")
        .success()
        .stdout("z 10\nx Jan\ny Feb\n");
}

// --- -k F.C field-character offsets -------------------------------------------

#[test]
fn k_char_offset_from_second_field() {
    // -k2.3 on the scan fixture: char 3 of field 2 is past "a"/"b"/"c", so
    // all keys are empty and the whole-line comparison decides.
    sort_args(&["-t,", "-k2.3"], "k1,a\nk2,b\nk1,c\n")
        .success()
        .stdout("k1,a\nk1,c\nk2,b\n");
}

#[test]
fn k_char_offset_compares_from_selected_character() {
    sort_args(&["-t,", "-k2.2"], "x,abc\nx,abd\nx,aba\n")
        .success()
        .stdout("x,aba\nx,abc\nx,abd\n");
}

#[test]
fn k_char_offset_inclusive_end() {
    sort_args(&["-t,", "-k2.2,2.3"], "x,abc\nx,abd\nx,aba\nx,abb\n")
        .success()
        .stdout("x,aba\nx,abb\nx,abc\nx,abd\n");
}

#[test]
fn k_char_offset_past_field_end_is_empty_key() {
    sort_args(&["-t,", "-k2.3"], "x,a\ny,b\nz,c\n")
        .success()
        .stdout("x,a\ny,b\nz,c\n");
}

#[test]
fn k_char_offset_with_u_uses_only_key_bytes() {
    // -k2.3 yields the empty string for "x,a"/"y,a"/"z,a" -> one survivor.
    sort_args(&["-t,", "-k2.3", "-u"], "x,a\ny,a\nz,b\n")
        .success()
        .stdout("x,a\n");
}

// --- -b (GNU: only affects explicit keys) --------------------------------------

#[test]
fn b_alone_does_not_ignore_leading_blanks_on_whole_line() {
    // Fixture from the scan: plain sort and `sort -b` agree byte-for-byte.
    let input = "  lead\ntrail   \nmiddle\n\nend\n";
    let expected = "\n  lead\nend\nmiddle\ntrail   \n";
    sort_args(&[], input).success().stdout(expected);
    sort_args(&["-b"], input).success().stdout(expected);
}

#[test]
fn b_ignores_leading_blanks_only_for_explicit_keys() {
    sort_args(&["-k1", "-b"], "  b\na\n")
        .success()
        .stdout("a\n  b\n");
    // Without -k the whole line keeps its leading blanks: "  b" < "a".
    sort_args(&["-b"], "  b\na\n").success().stdout("  b\na\n");
}

#[test]
fn b_skips_blanks_at_start_of_char_offset_key() {
    // GNU: with -k2.2 the blank is part of the key (" a" vs " b"), but -b
    // skips it so "bA" precedes "aZ".
    sort_args(&["-t,", "-k2.2"], "x, aZ\nx, bA\n")
        .success()
        .stdout("x, aZ\nx, bA\n");
    sort_args(&["-t,", "-b", "-k2.2"], "x, aZ\nx, bA\n")
        .success()
        .stdout("x, bA\nx, aZ\n");
}
