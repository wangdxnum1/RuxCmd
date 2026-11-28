//! `RS` 多形态（单字符/ERE/段落）、RT、ENDFILE/BEGINFILE、BEGIN 阶段 getline
//! 与 `nextfile` 的回归测试。期望输出取自本机 gawk 5.4.0 实测。

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

fn awk_stdin(args: &[&str], input: &str) -> assert_cmd::assert::Assert {
    cargo_bin_cmd!("awk").args(args).write_stdin(input).assert()
}

fn awk_files(dir: &TempDir, args: &[&str]) -> assert_cmd::assert::Assert {
    cargo_bin_cmd!("awk")
        .args(args)
        .current_dir(dir.path())
        .assert()
}

// --- RS 多形态 --------------------------------------------------------------

/// 单字符 RS：记录在该字符处断开，末记录保留尾部换行，RT 为分隔符。
#[test]
fn single_char_rs_splits_and_sets_rt() {
    awk_stdin(
        &["BEGIN{RS=\"c\"} {print NR\": [\"$0\"] RT=[\"RT\"]\"}"],
        "abcdecf\n",
    )
    .success()
    .stdout("1: [ab] RT=[c]\n2: [de] RT=[c]\n3: [f\n] RT=[]\n");
}

/// 多字符 RS 按 ERE 解释，RT 为匹配文本（gawk 扩展）。
#[test]
fn multi_char_rs_is_an_ere() {
    awk_stdin(
        &["BEGIN{RS=\"XX\"} {print NR\": [\"$0\"] RT=[\"RT\"]\"}"],
        "aXXbXXc\n",
    )
    .success()
    .stdout("1: [a] RT=[XX]\n2: [b] RT=[XX]\n3: [c\n] RT=[]\n");
}

/// RS 也可取正则量词形式（如段落语义的 "\n\n+"）。
#[test]
fn regex_rs_matches_quantifiers() {
    awk_stdin(
        &["BEGIN{RS=\"\\n\\n+\"} {print NR\": [\"$0\"] RT=[\"RT\"]\"}"],
        "p1\np2\n\n\np3\n\np4\n",
    )
    .success()
    .stdout("1: [p1\np2] RT=[\n\n\n]\n2: [p3] RT=[\n\n]\n3: [p4\n] RT=[]\n");
}

/// RS="" 段落模式：空行分记录、剥尾部换行、RT 为分隔换行串。
#[test]
fn paragraph_rs_strips_trailing_newline_and_sets_rt() {
    awk_stdin(
        &["BEGIN{RS=\"\"} {print NR\": [\"$0\"] RT=[\"RT\"]\"}"],
        "p1\np2\n\n\np3\n\np4\n",
    )
    .success()
    .stdout("1: [p1\np2] RT=[\n\n\n]\n2: [p3] RT=[\n\n]\n3: [p4] RT=[\n]\n");
}

/// 段落模式：EOF 末记录的 RT 只含最后内容的换行；无尾换行为空。
#[test]
fn paragraph_rs_rt_at_eof_follows_trailing_newline() {
    awk_stdin(&["BEGIN{RS=\"\"} {print \"[\"$0\"] RT=[\"RT\"]\"}"], "x\n")
        .success()
        .stdout("[x] RT=[\n]\n");
    awk_stdin(&["BEGIN{RS=\"\"} {print \"[\"$0\"] RT=[\"RT\"]\"}"], "x")
        .success()
        .stdout("[x] RT=[]\n");
}

/// 段落模式忽略前导空行；FS 按常规切分（换行不额外切字段）。
#[test]
fn paragraph_rs_ignores_leading_blanks_and_keeps_fs_rules() {
    awk_stdin(
        &["BEGIN{RS=\"\"} FS=\",\" {print NF\": [\"$0\"]\"}"],
        "\n\na,b\nc\n\nd,e\n",
    )
    .success()
    .stdout("2: [a,b\nc]\n2: [d,e]\n");
}

/// 记录保留尾部空白（此前 trim_end 会吞掉，GNU 只剥分隔符）。
#[test]
fn records_keep_trailing_spaces() {
    awk_stdin(&["{print \"[\" $0 \"] len=\" length($0)}"], "abc   \n")
        .success()
        .stdout("[abc   ] len=6\n");
}

/// CRLF 输入按 GNU 文本模式剥 `\r\n`，行内尾部空格保留。
#[test]
fn crlf_pairs_are_stripped() {
    awk_stdin(&["{print \"[\" $0 \"] len=\" length($0)}"], "a\r\nb \r\n")
        .success()
        .stdout("[a] len=1\n[b ] len=2\n");
}

/// RS 可在运行中切换（每条记录按当时的 RS 值读取；切换对下一条记录生效）。
#[test]
fn rs_can_change_midstream() {
    awk_stdin(
        &["BEGIN{RS=\",\"} {print NR\": [\"$0\"]\"; if (NR==1) RS=\"\\n\"}"],
        "a,b\nc,d\n",
    )
    .success()
    .stdout("1: [a]\n2: [b]\n3: [c,d]\n");
}

// --- FILENAME / BEGINFILE / ENDFILE ----------------------------------------

fn setup_files(dir: &TempDir) {
    fs::write(dir.path().join("g1.txt"), "f1r1\nf1r2\n").unwrap();
    fs::write(dir.path().join("empty.txt"), "").unwrap();
    fs::write(dir.path().join("g2.txt"), "g2r1\n").unwrap();
}

/// BEGINFILE/ENDFILE 逐文件触发：空文件也触发，FNR/NR 与 gawk 一致。
#[test]
fn beginfile_endfile_fire_per_file() {
    let dir = TempDir::new().unwrap();
    setup_files(&dir);
    awk_files(
        &dir,
        &[
            "BEGINFILE{print \"BF: \" FILENAME \" errno=\" (ERRNO?ERRNO:\"-\")} {print \"R: \" $0 \" FNR=\" FNR} ENDFILE{print \"EF: \" FILENAME \" FNR=\" FNR \" NR=\" NR}",
            "g1.txt",
            "empty.txt",
            "g2.txt",
        ],
    )
    .success()
    .stdout(concat!(
        "BF: g1.txt errno=-\n",
        "R: f1r1 FNR=1\n",
        "R: f1r2 FNR=2\n",
        "EF: g1.txt FNR=2 NR=2\n",
        "BF: empty.txt errno=-\n",
        "EF: empty.txt FNR=0 NR=2\n",
        "BF: g2.txt errno=-\n",
        "R: g2r1 FNR=1\n",
        "EF: g2.txt FNR=1 NR=3\n",
    ));
}

/// BEGINFILE 里用 nextfile 跳过打不开的文件：无 ENDFILE、不置退出码。
#[test]
fn beginfile_nextfile_skips_missing_files() {
    let dir = TempDir::new().unwrap();
    setup_files(&dir);
    fs::remove_file(dir.path().join("empty.txt")).unwrap();
    awk_files(
        &dir,
        &[
            "BEGINFILE{if (ERRNO) {print \"skip \" FILENAME \": \" ERRNO; nextfile}} ENDFILE{print \"EF \" FILENAME}",
            "g1.txt",
            "empty.txt",
            "g2.txt",
        ],
    )
    .success()
    .stdout("EF g1.txt\nskip empty.txt: No such file or directory\nEF g2.txt\n");
}

/// BEGINFILE 存在但不 nextfile 时，打不开的文件是致命错误（gawk exit 2）。
#[test]
fn unhandled_beginfile_error_is_fatal() {
    let dir = TempDir::new().unwrap();
    setup_files(&dir);
    fs::remove_file(dir.path().join("empty.txt")).unwrap();
    awk_files(
        &dir,
        &["BEGINFILE{if (ERRNO) print \"saw \" FILENAME}", "empty.txt"],
    )
    .failure()
    .stderr("awk: fatal: cannot open file `empty.txt' for reading: No such file or directory\n");
}

/// FILENAME 逐记录更新；stdin 为 "-"。
#[test]
fn filename_tracks_the_current_operand() {
    let dir = TempDir::new().unwrap();
    setup_files(&dir);
    awk_files(&dir, &["{print FILENAME}", "g1.txt", "g2.txt"])
        .success()
        .stdout("g1.txt\ng1.txt\ng2.txt\n");
    awk_stdin(&["{print FILENAME}"], "s\n")
        .success()
        .stdout("-\n");
}

// --- nextfile ---------------------------------------------------------------

/// nextfile 放弃当前文件但仍触发其 ENDFILE，退出码不变。
#[test]
fn nextfile_abandons_the_file_and_still_runs_endfile() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("nf1.txt"), "a\nb\nc\n").unwrap();
    fs::write(dir.path().join("nf2.txt"), "d\ne\n").unwrap();
    awk_files(
        &dir,
        &[
            "ENDFILE{print \"EF \" FILENAME \" FNR=\" FNR} {print $0; if ($0==\"a\") nextfile}",
            "nf1.txt",
            "nf2.txt",
        ],
    )
    .success()
    .stdout("a\nEF nf1.txt FNR=1\nd\ne\nEF nf2.txt FNR=2\n");
}

/// nextfile 在 BEGIN/END/ENDFILE 中是解析错误（gawk 同文案）。
#[test]
fn nextfile_is_rejected_in_pseudo_rules() {
    awk_stdin(&["BEGIN{nextfile}"], "")
        .failure()
        .stderr("awk: `nextfile' used in BEGIN action\n");
    awk_stdin(&["END{nextfile}"], "")
        .failure()
        .stderr("awk: `nextfile' used in END action\n");
    awk_stdin(&["ENDFILE{nextfile} {print}"], "x\n")
        .failure()
        .stderr("awk: `nextfile' used in ENDFILE action\n");
}

/// `next` 在 BEGINFILE 中同样是解析错误（nextfile 才合法）。
#[test]
fn next_is_rejected_in_beginfile() {
    awk_stdin(&["BEGINFILE{next}"], "")
        .failure()
        .stderr("awk: `next' used in BEGINFILE action\n");
}

// --- BEGIN 阶段 getline -----------------------------------------------------

/// BEGIN 里的 getline 读取首条主输入记录，主循环从下一条继续。
#[test]
fn begin_getline_reads_the_first_record() {
    awk_stdin(
        &[
            "BEGIN{r = getline; print \"BEGIN got: [\" $0 \"] ret=\" r \" FNR=\" FNR \" NR=\" NR \" FN=\" FILENAME} {print \"main: [\" $0 \"]: FNR=\" FNR}",
        ],
        "f1r1\nf1r2\n",
    )
    .success()
    .stdout("BEGIN got: [f1r1] ret=1 FNR=1 NR=1 FN=-\nmain: [f1r2]: FNR=2\n");
}

/// `getline var` 在 BEGIN 中只赋变量、不动 $0。
#[test]
fn begin_getline_to_variable_keeps_dollar_zero() {
    awk_stdin(
        &["BEGIN{r = getline x; print \"x=[\" x \"] ret=\" r \" $0=[\" $0 \"]\"} {print \"main: \" $0}"],
        "f1r1\nf1r2\n",
    )
    .success()
    .stdout("x=[f1r1] ret=1 $0=[]\nmain: f1r2\n");
}

/// 无输入时 BEGIN getline 返回 0。
#[test]
fn begin_getline_without_input_returns_zero() {
    awk_stdin(
        &["BEGIN{r = getline; print \"ret=\" r \" $0=[\" $0 \"]\"}"],
        "",
    )
    .success()
    .stdout("ret=0 $0=[]\n");
}

/// BEGIN getline 命中打不开的首操作数：致命错误退出 2（gawk）。
#[test]
fn begin_getline_missing_first_file_is_fatal() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("g1.txt"), "r\n").unwrap();
    awk_files(
        &dir,
        &[
            "BEGIN{r = getline; print \"ret=\" r} {print \"m:\" $0}",
            "nosuch.txt",
            "g1.txt",
        ],
    )
    .failure()
    .stdout("")
    .stderr("awk: fatal: cannot open file `nosuch.txt' for reading: No such file or directory\n");
}

/// BEGIN getline 打开首操作数同样触发 BEGINFILE（gawk）。
#[test]
fn begin_getline_fires_beginfile() {
    let dir = TempDir::new().unwrap();
    setup_files(&dir);
    awk_files(
        &dir,
        &[
            "BEGIN{getline} BEGINFILE{print \"BF \" FILENAME} {print}",
            "g1.txt",
        ],
    )
    .success()
    .stdout("BF g1.txt\nf1r2\n");
}

// --- 赋值表达式 ---------------------------------------------------------------

/// 模式位置的赋值表达式求值并生效；字段在记录读入时切分，因此从下一条
/// 记录开始生效（gawk 实测一致）。
#[test]
fn assignment_in_pattern_position_takes_effect() {
    awk_stdin(&["FS=\",\" {print NF}"], "a,b\nc,d\n")
        .success()
        .stdout("1\n2\n");
}

/// 链式赋值 `x=y=1` 与赋值表达式的返回值。
#[test]
fn chained_assignment_evaluates_to_the_value() {
    awk_stdin(&["BEGIN{x=y=1; print x y (x=2)}"], "")
        .success()
        .stdout("112\n");
}
