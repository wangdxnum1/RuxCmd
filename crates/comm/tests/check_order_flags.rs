//! `comm --check-order/--nocheck-order` 与排序校验门控的回归测试。
//! 期望输出取自 MSYS2 GNU coreutils 8.32 的 `comm` 实测：
//! 默认模式只在出现 unpairable 行之后才检查；`--check-order` 无条件检查且
//! 检出乱序立即退出 1；`--nocheck-order` 从不检查。

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// f1 = b,a,c（乱序），f2 = a,b（有序）。
fn write_unsorted_pair(dir: &TempDir) {
    fs::write(dir.path().join("x1"), "b\na\nc\n").unwrap();
    fs::write(dir.path().join("x2"), "a\nb\n").unwrap();
}

fn comm(dir: &TempDir, args: &[&str]) -> assert_cmd::assert::Assert {
    cargo_bin_cmd!("comm")
        .args(args)
        .current_dir(dir.path())
        .assert()
}

/// 默认模式：乱序但全部可配对（无 unpairable 行）时不告警，退出 0。
#[test]
fn default_ignores_inversion_when_all_lines_pairable() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("inv"), "a\nz\nb\n").unwrap();
    comm(&dir, &["inv", "inv"])
        .success()
        .stdout("\t\ta\n\t\tz\n\t\tb\n")
        .stderr("");
}

/// 默认模式：unpairable 行出现后的乱序才告警（每文件一次 + 结尾诊断，退出 1）。
#[test]
fn default_warns_once_after_unpairable_lines() {
    let dir = TempDir::new().unwrap();
    write_unsorted_pair(&dir);
    comm(&dir, &["x1", "x2"])
        .failure()
        .stdout("\ta\n\t\tb\na\nc\n")
        .stderr("comm: file 1 is not in sorted order\ncomm: input is not in sorted order\n");
}

/// `--nocheck-order`：完全不检查。
#[test]
fn nocheck_order_silences_diagnostics() {
    let dir = TempDir::new().unwrap();
    write_unsorted_pair(&dir);
    comm(&dir, &["--nocheck-order", "x1", "x2"])
        .success()
        .stdout("\ta\n\t\tb\na\nc\n")
        .stderr("");
}

/// `--check-order`：不等 unpairable，检出乱序立即退出 1，不再继续输出。
#[test]
fn check_order_exits_at_first_inversion() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("inv"), "a\nz\nb\n").unwrap();
    comm(&dir, &["--check-order", "inv", "inv"])
        .failure()
        .stdout("\t\ta\n\t\tz\n")
        .stderr("comm: file 1 is not in sorted order\n");
}

/// 文件结束时 GNU 会对最后两行复检一次：末尾乱序也要报。
#[test]
fn eof_recheck_warns_on_trailing_inversion() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("e1"), "a\nb\nc\nb\n").unwrap();
    fs::write(dir.path().join("e2"), "a\nb\nc\n").unwrap();
    comm(&dir, &["e1", "e2"])
        .failure()
        .stdout("\t\ta\n\t\tb\n\t\tc\nb\n")
        .stderr("comm: file 1 is not in sorted order\ncomm: input is not in sorted order\n");
}

/// EOF 复检在 `--check-order` 下同样致命：末行 'b' 在读取时检出乱序即退出。
#[test]
fn eof_recheck_is_fatal_under_check_order() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("e1"), "a\nb\nc\nb\n").unwrap();
    fs::write(dir.path().join("e2"), "a\nb\n").unwrap();
    comm(&dir, &["--check-order", "e1", "e2"])
        .failure()
        .stdout("\t\ta\n\t\tb\nc\n")
        .stderr("comm: file 1 is not in sorted order\n");
}

/// 两个开关同给时，命令行上最后一个生效。
#[test]
fn order_flags_last_occurrence_wins() {
    let dir = TempDir::new().unwrap();
    write_unsorted_pair(&dir);
    comm(&dir, &["--check-order", "--nocheck-order", "x1", "x2"])
        .success()
        .stdout("\ta\n\t\tb\na\nc\n")
        .stderr("");
    comm(&dir, &["--nocheck-order", "--check-order", "x1", "x2"])
        .failure()
        // --check-order 检出即退，没有结尾的 "input is not in sorted order"。
        .stderr("comm: file 1 is not in sorted order\n");
}

/// `--total` 汇总行在结尾排序诊断之前输出。
#[test]
fn total_precedes_sortedness_verdict() {
    let dir = TempDir::new().unwrap();
    write_unsorted_pair(&dir);
    comm(&dir, &["--total", "x1", "x2"])
        .failure()
        .stdout("\ta\n\t\tb\na\nc\n2\t1\t1\ttotal\n")
        .stderr("comm: file 1 is not in sorted order\ncomm: input is not in sorted order\n");
}
