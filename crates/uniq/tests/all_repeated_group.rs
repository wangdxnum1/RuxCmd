//! `uniq -D/--all-repeated` 与 `--group` 分组扩展的回归测试。
//! 期望输出全部取自 MSYS2 GNU coreutils 8.32 的 `uniq` 实测。

use assert_cmd::cargo::cargo_bin_cmd;

fn uniq(args: &[&str], input: &str) -> assert_cmd::assert::Assert {
    cargo_bin_cmd!("uniq")
        .args(args)
        .write_stdin(input)
        .assert()
}

// --- -D / --all-repeated ---------------------------------------------------

/// `-D` 打印重复组的全部成员，唯一行不出现。
#[test]
fn all_repeated_prints_every_duplicate_member() {
    uniq(&["-D"], "a\na\nb\nc\nc\nc\nd\n")
        .success()
        .stdout("a\na\nc\nc\nc\n");
}

/// `=separate` 只在组与组之间放分隔行（首组前、末组后都没有）。
#[test]
fn all_repeated_separate_delimits_between_groups() {
    uniq(&["--all-repeated=separate"], "a\na\nb\nc\nc\nc\nd\n")
        .success()
        .stdout("a\na\n\nc\nc\nc\n");
}

/// `=prepend` 在每个重复组（含首组）前放分隔行。
#[test]
fn all_repeated_prepend_delimits_before_every_group() {
    uniq(&["--all-repeated=prepend"], "a\na\nb\nc\nc\nc\nd\n")
        .success()
        .stdout("\na\na\n\nc\nc\nc\n");
}

/// `append` 不是 `--all-repeated` 的合法方法（GNU 8.32 实测）。
#[test]
fn all_repeated_append_is_invalid() {
    uniq(&["--all-repeated=append"], "a\n")
        .failure()
        .stdout("")
        .stderr(concat!(
            "uniq: invalid argument \u{2018}append\u{2019} for \u{2018}--all-repeated\u{2019}\n",
            "Valid arguments are:\n",
            "  - \u{2018}none\u{2019}\n",
            "  - \u{2018}prepend\u{2019}\n",
            "  - \u{2018}separate\u{2019}\n",
            "Try 'uniq --help' for more information.\n",
        ));
}

/// `-D -u`：组首成员被 -u 抑制，打印后续成员（GNU 的怪异组合）。
#[test]
fn all_repeated_with_unique_prints_later_members() {
    uniq(&["-D", "-u"], "a\na\nb\nc\nc\nc\nd\n")
        .success()
        .stdout("a\nc\nc\n");
}

/// `-D -u` + prepend：分隔行仍在每组前，首成员位置为空。
#[test]
fn all_repeated_with_unique_prepend() {
    uniq(
        &["-D", "-u", "--all-repeated=prepend"],
        "a\na\nb\nc\nc\nc\nd\n",
    )
    .success()
    .stdout("\na\n\nc\nc\n");
}

/// `-D -u` + separate：组间分隔行不受 -u 影响。
#[test]
fn all_repeated_with_unique_separate() {
    uniq(
        &["-D", "-u", "--all-repeated=separate"],
        "a\na\nb\nc\nc\nc\nd\n",
    )
    .success()
    .stdout("a\n\nc\nc\n");
}

/// 唯一组（b）不触发分隔行。
#[test]
fn all_repeated_prepend_skips_unique_groups() {
    uniq(&["-D", "--all-repeated=prepend"], "a\na\nb\nc\nc\n")
        .success()
        .stdout("\na\na\n\nc\nc\n");
}

/// `-D -c` 组合被拒绝。
#[test]
fn all_repeated_count_is_meaningless_error() {
    uniq(&["-D", "-c"], "a\n")
        .failure()
        .stdout("")
        .stderr(concat!(
            "uniq: printing all duplicated lines and repeat counts is meaningless\n",
            "Try 'uniq --help' for more information.\n",
        ));
}

/// `-D` 与 `--all-repeated=...` 同给时，命令行上最后一个生效。
#[test]
fn all_repeated_last_occurrence_wins() {
    uniq(&["-D", "--all-repeated=prepend"], "a\na\nb\n")
        .success()
        .stdout("\na\na\n");
    uniq(&["--all-repeated=prepend", "-D"], "a\na\nb\n")
        .success()
        .stdout("a\na\n");
}

/// `-z` 时分隔行字节是 NUL。
#[test]
fn all_repeated_zero_terminated_uses_nul_delimiter() {
    uniq(&["-D", "--all-repeated=prepend", "-z"], "a\0a\0b\0")
        .success()
        .stdout("\0a\0a\0");
}

// --- --group ---------------------------------------------------------------

/// `--group`（默认 separate）打印所有行，组间放分隔行。
#[test]
fn group_shows_all_lines_with_separators() {
    uniq(&["--group"], "a\na\nb\n")
        .success()
        .stdout("a\na\n\nb\n");
}

#[test]
fn group_prepend_append_both() {
    uniq(&["--group=prepend"], "a\na\nb\n")
        .success()
        .stdout("\na\na\n\nb\n");
    uniq(&["--group=append"], "a\na\nb\n")
        .success()
        .stdout("a\na\n\nb\n\n");
    uniq(&["--group=both"], "a\na\nb\n")
        .success()
        .stdout("\na\na\n\nb\n\n");
}

/// `none` 不是 `--group` 的合法方法。
#[test]
fn group_none_is_invalid() {
    uniq(&["--group=none"], "a\n")
        .failure()
        .stdout("")
        .stderr(concat!(
            "uniq: invalid argument \u{2018}none\u{2019} for \u{2018}--group\u{2019}\n",
            "Valid arguments are:\n",
            "  - \u{2018}prepend\u{2019}\n",
            "  - \u{2018}append\u{2019}\n",
            "  - \u{2018}separate\u{2019}\n",
            "  - \u{2018}both\u{2019}\n",
            "Try 'uniq --help' for more information.\n",
        ));
}

/// `--group` 与过滤选项互斥。
#[test]
fn group_excludes_filter_flags() {
    let expected = concat!(
        "uniq: --group is mutually exclusive with -c/-d/-D/-u\n",
        "Try 'uniq --help' for more information.\n",
    );
    uniq(&["--group", "-c"], "a\n")
        .failure()
        .stdout("")
        .stderr(expected);
    uniq(&["--group", "-D"], "a\n")
        .failure()
        .stdout("")
        .stderr(expected);
    uniq(&["--group", "-d"], "a\n")
        .failure()
        .stdout("")
        .stderr(expected);
    uniq(&["--group", "-u"], "a\n")
        .failure()
        .stdout("")
        .stderr(expected);
}

/// 空输入不产生任何分隔行。
#[test]
fn group_empty_input_prints_nothing() {
    uniq(&["--group=both"], "").success().stdout("");
}

/// 末行缺换行时按 GNU 补上换行再挂分隔行。
#[test]
fn group_normalizes_missing_trailing_newline() {
    uniq(&["--group=both"], "a\na\nb")
        .success()
        .stdout("\na\na\n\nb\n\n");
}

/// `-z` 下记录以 NUL 结尾、分隔行也是 NUL。
#[test]
fn group_zero_terminated_uses_nul() {
    uniq(&["--group", "-z"], "a\na\0b\0")
        .success()
        .stdout("a\na\0\0b\0");
}

/// `--group` 按比较键分组，输出保持原行（`-i` 不改写大小写）。
#[test]
fn group_ignores_case_for_boundaries_only() {
    uniq(&["--group", "-i"], "Hello\nhello\nworld\n")
        .success()
        .stdout("Hello\nhello\n\nworld\n");
}
