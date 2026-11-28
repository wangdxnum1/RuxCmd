//! `--strict` 校验模式与逐文件告警顺序的回归测试。
//! 期望输出全部取自 MSYS2 GNU coreutils 8.32 的 `sha512sum` 实测：
//! 非法行（含空行）计一条 "improperly formatted" 告警，--strict 使其退出 1；
//! 告警在处理完每个清单文件后立即按 improper → mismatch → unreadable 顺序发出。

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// 用 sha512sum 自身生成 f1 的清单行（"hash  f1"），保证算法无关。
fn manifest_line(dir: &TempDir) -> String {
    let out = cargo_bin_cmd!("sha512sum")
        .current_dir(dir.path())
        .arg("f1")
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn setup_f1(dir: &TempDir) {
    fs::write(dir.path().join("f1"), b"abc\n").unwrap();
}

fn write_manifest(dir: &TempDir, manifest_name: &str, manifest_body: &str) {
    fs::write(dir.path().join(manifest_name), manifest_body).unwrap();
}

/// --strict：清单含一条非法行时退出 1，告警文本逐字节一致。
#[test]
fn strict_exits_nonzero_for_improperly_formatted_lines() {
    let dir = TempDir::new().unwrap();
    setup_f1(&dir);
    let line = manifest_line(&dir);
    write_manifest(&dir, "m.man", &format!("garbage\n{line}"));
    cargo_bin_cmd!("sha512sum")
        .args(["--strict", "-c", "m.man"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout("f1: OK\n")
        .stderr("sha512sum: WARNING: 1 line is improperly formatted\n");
}

/// 不带 --strict：非法行只告警，退出 0。
#[test]
fn without_strict_improper_lines_still_exit_zero() {
    let dir = TempDir::new().unwrap();
    setup_f1(&dir);
    let line = manifest_line(&dir);
    write_manifest(&dir, "m.man", &format!("garbage\n{line}"));
    cargo_bin_cmd!("sha512sum")
        .args(["-c", "m.man"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout("f1: OK\n")
        .stderr("sha512sum: WARNING: 1 line is improperly formatted\n");
}

/// 两条非法行走复数形式（"lines are"）。
#[test]
fn warning_pluralizes_two_lines() {
    let dir = TempDir::new().unwrap();
    setup_f1(&dir);
    let line = manifest_line(&dir);
    write_manifest(&dir, "m.man", &format!("garbage\nmore junk\n{line}"));
    cargo_bin_cmd!("sha512sum")
        .args(["--strict", "-c", "m.man"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout("f1: OK\n")
        .stderr("sha512sum: WARNING: 2 lines are improperly formatted\n");
}

/// 空行与纯空白行同样计入非法行。
#[test]
fn blank_lines_count_as_improper() {
    let dir = TempDir::new().unwrap();
    setup_f1(&dir);
    let line = manifest_line(&dir);
    write_manifest(&dir, "m.man", &format!("\n{line}"));
    cargo_bin_cmd!("sha512sum")
        .args(["--strict", "-c", "m.man"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout("f1: OK\n")
        .stderr("sha512sum: WARNING: 1 line is improperly formatted\n");
}

/// 告警逐文件发出：两个清单各带一条非法行 → 各自一条告警。
#[test]
fn warnings_are_emitted_per_manifest_file() {
    let dir = TempDir::new().unwrap();
    setup_f1(&dir);
    let line = manifest_line(&dir);
    write_manifest(&dir, "m1", format!("garbage\n{line}").as_str());
    write_manifest(&dir, "m2", format!("junk\n{line}").as_str());
    cargo_bin_cmd!("sha512sum")
        .args(["-c", "m1", "m2"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout("f1: OK\nf1: OK\n")
        .stderr(concat!(
            "sha512sum: WARNING: 1 line is improperly formatted\n",
            "sha512sum: WARNING: 1 line is improperly formatted\n",
        ));
}

/// 非法行 + 校验失败同现：improper 告警在 mismatch 告警之前。
#[test]
fn improper_warning_precedes_mismatch_warning() {
    let dir = TempDir::new().unwrap();
    setup_f1(&dir);
    let zero = "0".repeat(128);
    write_manifest(&dir, "m.man", format!("garbage\n{zero}  f1\n").as_str());
    cargo_bin_cmd!("sha512sum")
        .args(["--strict", "-c", "m.man"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout("f1: FAILED\n")
        .stderr(concat!(
            "sha512sum: WARNING: 1 line is improperly formatted\n",
            "sha512sum: WARNING: 1 computed checksum did NOT match\n",
        ));
}

/// 全部非法时走 "no properly formatted" 错误，不再发告警。
#[test]
fn all_lines_invalid_reports_error_without_warning() {
    let dir = TempDir::new().unwrap();
    setup_f1(&dir);
    write_manifest(&dir, "m.man", "zzz\nyyy\n");
    cargo_bin_cmd!("sha512sum")
        .args(["--strict", "-c", "m.man"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout("")
        .stderr("sha512sum: m.man: no properly formatted SHA512 checksum lines found\n");
}
