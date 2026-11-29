# Round 45 差分扫描选项覆盖 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use subagent-driven-development (recommended) or executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** 把路线 A 的 38 个“已声明未测”选项 case 并入 `scripts/difftest-scan.sh`，修复实测发现的唯一 CLI 缺口 `join --nocheck-order`，扫描收敛到 133/133。

**Architecture:** 绝大多数是差分脚本纯增 case（参照已实测一致）；只有 join 一个真缺口需要 RED→GREEN 的 Rust 集成测试与 clap 选项。延续 Round 44 的“参照实测为准、不删真实缺口、台账留痕”工作方式。

**Tech Stack:** Rust（clap CLI）、Bash 差分脚本、cargo test（MSVC target）。

**Spec:** `docs/superpowers/specs/2026-11-29-round45-diffscan-options-design.md`

## Global Constraints

- 期望值只能来自参照二进制**实测输出**；`/usr/bin/*` 实为 WinuxCmd 1.2.1，不是 GNU coreutils，禁止照 GNU 文档推断。
- RuxCmd 二进制路径：`target/x86_64-pc-windows-msvc/release`。
- CLI 行为变更必须 RED（集成测试先失败）→ GREEN（最小修复）；不得删除真实缺口来凑绿。
- NUL fixture 避开 Windows 保留名（`nul`/`con` 等），用 `nulrec`；复用 `cmp_case` 现有路径归一化。
- 不在 final review 前提交 main；使用 SDD 台账 `.superpowers/sdd/2026-11-29-round45-diffscan-options/progress.md`。
- 本轮不发版、不改 manifest 版本。

## Review Focus

- `join --nocheck-order` 与 `--check-order` 并存：参照接受 `--nocheck-order` 且对已排序输入输出不变；测试须断言二者输出一致（Task 2）。
- NUL 记录边界：连续 NUL、末尾 NUL 不额外制造空记录；`sort -z`/`uniq -z`/`cut -z`/`head -z`/`tail -z`/`comm -z` 用例须用 `nulrec` fixture (byte-exact)（Task 1）。
- 写文件/多文件输出：`head -q`/`tail -q` 多文件不得输出文件名标题；测试用两个文件断言无标题（Task 1）。
- `od` 偏移/宽度/格式组合：`-j4 -N8 -tx1`、`-w4 -tx1`、`-td1`、`-to2`、`-tx2`、`-c -w8` 均须 byte-exact（Task 1）。
- 路径归一化：新 case 若输出文件名（`head -q` 多文件不带名，故无），仍依赖 `$D`→`T`；MSYS 与原生路径均覆盖（Task 1）。

---

### Task 1: 差分脚本追加 37 个纯覆盖 case

**Files:**
- Modify: `scripts/difftest-scan.sh`（末尾追加）

**Interfaces:**
- Consumes: 现有 `cmp_case`（路径归一化 `$D`→`T`、`/tmp/`→`T`、`C:/.../Temp/`→`T`）、现有 fixtures `w.txt`/`s.txt` 等。
- Produces: 37 个新 case（不含 join --nocheck-order，那是 Task 2）。

- [x] **Step 1: 追加 NUL fixture 定义与 sort/cut case**

在脚本 fixture 段增加 `printf 'a\0a\0b\0c\0' > "$D/nulrec"`、`printf ... > "$D/wide.txt"` 等；在 case 段追加（全部 `cmp_case "<名>" <ref> <rux> [args]`）：
- `sort -C` 已排序、未排序、`-C -z`、`-z`、`-z -u`、`-u`（6 个，含设计表中 sort 4 + 2 扩展）
- `cut -b2-3`、`-f2 -d,`、`--output-delimiter=:`、`-z -b2-3`、`-s -f1`、`-z -f2 --output-delimiter=:`（6 个）

- [x] **Step 2: 追加 head/tail/wc/uniq case**

- `head -q -n2` 双文件、`head -z -n2 nulrec`、`head -q -c5` 双文件（3）
- `tail -q -n2` 双文件、`tail -z -n2 nulrec`、`tail -q -c5` 双文件（3）
- `wc -c`、`wc -m`、`wc -L`（3）
- `uniq -z`、`uniq -z -c`（2）

- [x] **Step 3: 追加 od/comm case**

- `od -An -j4 -N8 -tx1`、`od -An -w4 -tx1`、`od -An -td1`、`od -An -to2`、`od -An -tx2`、`od -An -c -w8`（6）
- `comm -1 -2`、`comm -3`、`comm --total`、`comm -z`（4）

- [x] **Step 4: 追加 join 非缺口 case**

- `join -t,`、`join -v1`、`join -a1`、`join -a2`（4，使用 `-t,` fixture）

- [x] **Step 5: 运行扫描，确认除 join --nocheck-order 外全绿**

Run: `bash scripts/difftest-scan.sh`
Expected: `=== pass=132 fail=1 ===`，唯一 fail 为 join --nocheck-order（Task 2 修复）。

- [x] **Step 6: 提交脚本 case**

```bash
git add scripts/difftest-scan.sh
git commit -m "test(difftest): Round 45 declared-but-untested option cases"
```

---

### Task 2: join --nocheck-order RED→GREEN

**Files:**
- Modify: `crates/join/src/cli.rs`
- Modify: `crates/join/src/main.rs`（如需要）
- Test: `crates/join/tests/gnu_compat.rs`

**Interfaces:**
- Consumes: Task 1 扫描中 `join --nocheck-order` 的 fail。
- Produces: `JoinArgs.nocheck_order: bool`，clap 接受 `--nocheck-order`。

- [x] **Step 1: RED 测试**

在 `crates/join/tests/gnu_compat.rs` 追加测试：用 `Command::new(env!("CARGO_BIN_EXE_join"))` 对两个已排序 fixture 分别跑 `--nocheck-order` 与默认，断言两者 stdout/stderr/exit 完全一致（参照已实测 `--nocheck-order` 输出 `b\nc\n`、exit 0）。

- [x] **Step 2: 运行 RED 测试**

Run: `cargo test --locked --target x86_64-pc-windows-msvc -p join --test gnu_compat`
Expected: FAIL（clap 拒绝 `--nocheck-order`）。

- [x] **Step 3: GREEN 最小实现**

在 `crates/join/src/cli.rs` 的 `JoinArgs` 增加 `#[arg(long)] pub nocheck_order: bool`。该选项对当前实现为 no-op（参照对已排序输入输出不变，且项目没有主动的 order 校验要关闭）；不改 `main.rs` 的合并逻辑。

- [x] **Step 4: 运行 GREEN 测试**

Run: `cargo test --locked --target x86_64-pc-windows-msvc -p join --test gnu_compat`
Expected: PASS。

- [x] **Step 5: 提交 join 修复**

```bash
git add crates/join/src/cli.rs crates/join/tests/gnu_compat.rs
git commit -m "fix(join): accept --nocheck-order (GNU compatibility)"
```

---

### Task 3: 全量验收、台账与独立审查

**Files:**
- Modify: `.superpowers/sdd/2026-11-29-round45-diffscan-options/progress.md`（新建台账）
- Modify: `docs/superpowers/plans/2026-11-29-round45-diffscan-options.md`（勾选）

**Interfaces:**
- Consumes: Task 1、Task 2 的提交。

- [x] **Step 1: 格式与 lint**

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc --locked -- -D warnings
```
Expected: 均 exit 0。

- [x] **Step 2: 受影响 crate 测试 + release 构建 + 扫描**

```bash
cargo test --locked --target x86_64-pc-windows-msvc -p join -p od -p uniq -p sort -p sed -p cut -p head -p tail -p wc -p comm
cargo build --workspace --bins --release --target x86_64-pc-windows-msvc --locked
bash scripts/difftest-scan.sh
```
Expected: tests 全绿；build exit 0；扫描 `=== pass=133 fail=0 ===`。

- [x] **Step 3: 独立审查 + 台账 + 提交**

启动独立 reviewer 审查 `git diff`（Focus: 新 case 是否弱化断言、join no-op 是否安全、NUL fixture 是否误用保留名）。修复发现后更新台账与计划勾选，提交台账。

## Self-Review

- Spec coverage: 设计文档 38 case 全部落在 Task 1（37）+ Task 2（1）；约束全部进入 Global Constraints；验收进入 Task 3。✓
- Review Focus: 5 项分别由 Task 2（选项并存）、Task 1 Step 1-2（NUL 边界、多文件）、Task 1 Step 3（od 组合）、Task 1 Step 1-4（路径归一化）覆盖。✓
- Type consistency: `JoinArgs.nocheck_order: bool` 只在 Task 2 定义使用。✓
- Proportion: 计划与 spec 长度相当，无代码转录。✓
