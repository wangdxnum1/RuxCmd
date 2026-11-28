//! `dd conv=swab/block/unblock`（含 cbs）与 lcase/ucase 冲突的回归测试。
//! 数据期望全部取自 MSYS2 GNU coreutils 8.32 的 `dd` 实测。

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// 在临时目录里以 `if=src` 跑 dd，返回 stdout 字节。
fn dd_conv(dir: &TempDir, args: &[&str], source: &[u8]) -> Vec<u8> {
    fs::write(dir.path().join("src"), source).unwrap();
    let out = cargo_bin_cmd!("dd")
        .args(args)
        .arg("if=src")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "dd failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

// --- conv=swab -------------------------------------------------------------

/// 偶数长度：逐对交换。
#[test]
fn swab_swaps_byte_pairs() {
    let dir = TempDir::new().unwrap();
    assert_eq!(dd_conv(&dir, &["conv=swab"], b"abcd"), b"badc");
}

/// 奇数长度：末字节结转，复制结束时冲刷输出。
#[test]
fn swab_keeps_odd_trailing_byte() {
    let dir = TempDir::new().unwrap();
    assert_eq!(dd_conv(&dir, &["conv=swab"], b"abc"), b"bac");
}

/// 奇数尾字节结转到下一块再成对（跨 ibs 边界，GNU 实测）。
#[test]
fn swab_carries_odd_byte_across_blocks() {
    let dir = TempDir::new().unwrap();
    assert_eq!(dd_conv(&dir, &["ibs=3", "conv=swab"], b"abcdef"), b"badcfe");
    assert_eq!(dd_conv(&dir, &["ibs=3", "conv=swab"], b"abcde"), b"badce");
}

/// count 提前停止时同样冲刷结转字节（GNU 实测 'bac'）。
#[test]
fn swab_flushes_carry_at_count_limit() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["count=1", "ibs=3", "conv=swab"], b"abcdef"),
        b"bac"
    );
}

/// conv=sync 先补齐输入块再交换（GNU 实测 'ba\0c'）。
#[test]
fn swab_sync_pads_before_swap() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["ibs=2", "conv=swab,sync"], b"abc"),
        b"ba\0c"
    );
}

// --- conv=block ------------------------------------------------------------

/// 每行去掉换行、用空格补齐到 cbs。
#[test]
fn block_pads_lines_to_cbs() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=block", "cbs=4"], b"ab\ncd\n"),
        b"ab  cd  "
    );
}

/// 超过 cbs 的行截断，余量丢弃。
#[test]
fn block_truncates_overlong_lines() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=block", "cbs=4"], b"abcdef\nxy\n"),
        b"abcdxy  "
    );
}

/// 恰好 cbs 的行后跟换行：截断态在换行处复位。
#[test]
fn block_resets_after_exact_cbs_line() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=block", "cbs=4"], b"abcd\nxy\n"),
        b"abcdxy  "
    );
}

/// 空行产生整条空格记录。
#[test]
fn block_empty_line_is_all_spaces() {
    let dir = TempDir::new().unwrap();
    assert_eq!(dd_conv(&dir, &["conv=block", "cbs=2"], b"\nab\n"), b"  ab");
}

/// 记录跨 ibs 块边界（流语义，GNU 实测）。
#[test]
fn block_records_span_ibs_blocks() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["ibs=2", "conv=block", "cbs=4"], b"ab\ncd\n"),
        b"ab  cd  "
    );
}

/// 未给 cbs 时 block/unblock 是无操作直通。
#[test]
fn block_without_cbs_is_a_noop() {
    let dir = TempDir::new().unwrap();
    assert_eq!(dd_conv(&dir, &["conv=block"], b"ab\n"), b"ab\n");
    assert_eq!(dd_conv(&dir, &["conv=unblock"], b"ab  cd"), b"ab  cd");
}

// --- conv=unblock ----------------------------------------------------------

/// 每 cbs 字节一条记录：去尾空格、补换行。
#[test]
fn unblock_strips_trailing_spaces() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=unblock", "cbs=4"], b"ab  cd  "),
        b"ab\ncd\n"
    );
}

/// 无尾空格的记录同样以换行结尾。
#[test]
fn unblock_appends_newline_without_trailing_spaces() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=unblock", "cbs=4"], b"abcd"),
        b"abcd\n"
    );
}

/// 全空格记录变成单个换行；内部空格保留。'a  b ' 为两条记录：
/// 'a  b' + 尾部独立空格（cbs=4），GNU 实测 'a  b\n\n'。
#[test]
fn unblock_all_space_record_is_a_lone_newline() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=unblock", "cbs=4"], b"    x   "),
        b"\nx\n"
    );
    assert_eq!(
        dd_conv(&dir, &["conv=unblock", "cbs=4"], b"a  b "),
        b"a  b\n\n"
    );
}

/// 末尾不满 cbs 的部分记录同样处理。
#[test]
fn unblock_handles_partial_final_record() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=unblock", "cbs=4"], b"ab  cd"),
        b"ab\ncd\n"
    );
}

// --- 组合与冲突 ------------------------------------------------------------

/// swab 先于 block（GNU 实测 'ba  ced f   '）。
#[test]
fn swab_runs_before_block() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        dd_conv(&dir, &["conv=swab,block", "cbs=4"], b"abc\ndef\n"),
        b"ba  ced f   "
    );
}

/// lcase/ucase 与 ebcdic 表作用于 block/unblock 之后。
#[test]
fn table_applies_after_block() {
    let dir = TempDir::new().unwrap();
    // 'ab\ncd\n' block cbs=4 -> 'ab  cd  '，再过 EBCDIC 表。
    let mut expected = b"ab  cd  ".to_vec();
    for byte in expected.iter_mut() {
        *byte = conv_tables::ASCII_TO_EBCDIC[*byte as usize];
    }
    assert_eq!(
        dd_conv(&dir, &["conv=block,ebcdic", "cbs=4"], b"ab\ncd\n"),
        expected
    );
}

// --- 冲突（GNU dd 8.32 实测报错文本）--------------------------------------

fn dd_fails(args: &[&str], expected_stderr: &str) {
    let out = cargo_bin_cmd!("dd").args(args).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stderr), expected_stderr);
}

/// block 与 unblock 不能同时给出（两种顺序同一报错）。
#[test]
fn block_and_unblock_conflict() {
    dd_fails(
        &["conv=block,unblock", "cbs=4"],
        "dd: cannot combine block and unblock\n",
    );
    dd_fails(
        &["conv=unblock,block", "cbs=4"],
        "dd: cannot combine block and unblock\n",
    );
}

/// lcase 与 ucase 不能同时给出（两种顺序同一报错）。
#[test]
fn lcase_and_ucase_conflict() {
    dd_fails(
        &["conv=ucase,lcase"],
        "dd: cannot combine lcase and ucase\n",
    );
    dd_fails(
        &["conv=lcase,ucase"],
        "dd: cannot combine lcase and ucase\n",
    );
}

// 与 src/conv_tables.rs 共享同一张实测表。
#[path = "../src/conv_tables.rs"]
mod conv_tables;
