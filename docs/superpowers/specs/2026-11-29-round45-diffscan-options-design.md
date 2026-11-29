# Round 45 设计：差分扫描已声明未测选项（路线 A）

日期：2026-11-29。基线：main `047b39f`，v0.5.24 已发布，`scripts/difftest-scan.sh` 95/95 全绿。

## 背景与目标

Round 44 把 95 个差分 case 收敛到全绿，但兼容表声明的能力中仍有大量选项从未进入差分脚本。按“表里声明、脚本未出现”统计，sort 14 个、uniq 10 个、od 10 个、grep 23 个、numfmt 10 个等，合计 90+ 个。本轮按用户确认的**路线 A**：只吃“已声明未测的低垂果实”，不改未声明能力，不引入新比较机制。

目标：把路线 A 的选项覆盖转成分差 case 并入 `scripts/difftest-scan.sh`，对参照实测发现的真实缺口就地修复，收尾时扫描全绿、台账更新、提交；本轮默认不发版。

## 关键约束（沿用 Round 44）

1. 期望值只来自参照二进制**实测输出**。本环境 `/usr/bin/*` 实际是 WinuxCmd 1.2.1（详见 `which -a`），**不是** GNU coreutils 原生版本；不能照 GNU 文档推断语义。
2. 参照路径用 `bash -lc` 中的 `/usr/bin/<cmd>`（脚本内继承 PATH），RuxCmd 二进制用 `target/x86_64-pc-windows-msvc/release`。
3. 任何 CLI 行为修复必须 RED（集成测试先失败）→ GREEN（最小修复），保留扩展 coverage，不删真实缺口来凑绿。
4. NUL/写文件 case 复用现有机制：`cmp_case` 路径归一化（`$D`→`T`，MSYS `/tmp/` 与原生 `C:/.../Temp/`），写文件类用 `cmp_sh`（仿 `split` 用例）。
5. 不在 final review 前提交 main；用 SDD 台账 `.superpowers/sdd/2026-11-29-round45-diffscan-options/progress.md`。

## 范围（已声明、未测、两实现都有）

选项清单来自 `docs/compatibility.md` 对应行，且参照与 RuxCmd `--help` 同时出现（B 类只在 RuxCmd 出现的如 `sort --check-silent`、`od --decimal`、`join --separator/--check-order/--header/--ignore-case` 不在本轮差分区分）：

| 命令 | 选项 | case 数 |
|---|---|---|
| sort | `-C`（已排序/未排序/多文件）、`-z`、`-z -u`、`-C -z` | 4 |
| cut | `-b`、`-f -d`、`--output-delimiter`、`-z`、`-s` | 5 |
| head | `-q` 多文件、`-z -n`、`-q -c` | 3 |
| tail | `-q` 多文件、`-z -n`、`-q -c` | 3 |
| wc | `-c`、`-m`、`-L` | 3 |
| uniq | `-z`、`-z -c` | 2 |
| od | `-j/-N`、`-w`、`-td1`、`-to2`、`-tx2`、`-c -w8` | 6 |
| comm | `-1 -2`、`-3`、`--total`、`-z` | 4 |
| join | `-t,`、`-v1`、`-a1`、`-a2`、`--nocheck-order` | 5 |

合计 38 个新 case（含 `--nocheck-order` 缺口修复及 sort -z/-u、cut -z 等 8 组已在侦察中验证一致的 NUL/边界扩展）。

## 已完成的实测侦察（本设计依据）

用 `target/r45-probe.py` 对 39 组输入逐字节比较参照与当前 RuxCmd（NUL 用文件名 `nulrec`，避开 Windows 保留名 `nul`）：

- 30/31 组路线 A 核心 case 已一致（sort -C/-z/-u、cut 全部、head/tail -q/-z/-c、wc -c/-m/-L、uniq -z、od -j/-N/-w/-d/-x/-o/-c、comm -1/-2/-3/--total/-z、join -t/-v/-a）。
- 唯一真实缺口：`join --nocheck-order` → RuxCmd `error: unexpected argument '--nocheck-order' found`，参照输出 `b\nc\n`、exit 0。
- 8 组 NUL/边界扩展 case（sort -C -z/-u -z、cut -z --output-delimiter、head/tail -q -c、uniq -z -c、od -c -w8、join -t, -a2）全部一致。

## 实施要点

### 脚本（Task 1）

在 `scripts/difftest-scan.sh` 末尾追加上述 38 个 `cmp_case`（NUL fixture 用 `printf` 加 `\0`，注意 bash `printf` 的 `\0` 写法）。`--nocheck-order` case 在 CLI 修复前先 RED（脚本 fail），修复后 GREEN。

### join --nocheck-order（Task 2，RED→GREEN）

- RED：在 `crates/join/tests/gnu_compat.rs` 增测试，断言 `--nocheck-order` 被接受且等价默认行为（对已排序输入输出一致）。
- GREEN：`crates/join/src/cli.rs` 增加 `nocheck_order: bool`（与 `--check-order` 共存的 no-op，参照对已排序输入输出无差异；保留 `--check-order` 的校验语义不变）。最小实现，不改排序合并主逻辑。

### 验收（Task 3）

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc --locked -- -D warnings`。
- 受影响 crate 测试：`cargo test --locked --target x86_64-pc-windows-msvc -p join -p od -p uniq -p sort -p sed -p cut -p head -p tail -p wc -p comm`。
- `bash scripts/difftest-scan.sh` → 133/133（95 原 + 38 新）。
- 台账 + 计划勾选 + 独立审查后提交。

## 不做

- 不扩展 grep 深选项、sed/numfmt 写文件族、pr 分页矩阵（留给 Round 46+）。
- 不把 RuxCmd 独有长选项（`--check-silent`、`--decimal` 等）当 GNU 一致断言。
- 不在本轮发版或改 manifest 版本。
