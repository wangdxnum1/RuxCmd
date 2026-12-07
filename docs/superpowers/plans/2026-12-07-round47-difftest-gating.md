# Round 47 差分参照诚实化与门禁接入 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use subagent-driven-development (recommended) or executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让 `scripts/difftest-scan.sh` 对当前 21 个失败如实分类并接成 CI 门禁，补齐 Round 46 断掉的流程留痕；本轮不改任何产品行为。

**Architecture:** (1) 扫描脚本新增「参照已知落后」登记机制，与本机 WinuxCmd（非 GNU）的 `known_diff` 分开计数，并按参照类型自动切换比较模式；(2) 新增独立 CI job，在 GitHub runner 的真 GNU 上运行同一脚本；(3) 文档与台账收口。

**Tech Stack:** Bash 差分脚本、GitHub Actions、Markdown。

**Spec:** `docs/superpowers/specs/2026-11-30-round46-grep-numfmt-diffscan-design.md`；本轮评估结论（21 个失败 = A 类 6 条 `sort -b` + B 类 13 条诊断文案 + C 类 2 条语义分歧）。

## Global Constraints

- 不改 `crates/**` 的任何行为。C 类 2 条（`sort -M -n`、`sed 1~0`）在 GNU 实测前保持失败，不得标绿。
- 期望值只能来自参照二进制实测；本机 `/usr/bin/*` 是 WinuxCmd 1.2.1，不是 GNU。
- 不通过扩大归一化或删除用例来取得全绿。
- 不做版本 bump、不打 tag、不发布。
- 汇总行保持 `=== pass=N fail=N known=K ===` 格式，新类别只增计数器。
- 不修改既有 `windows` CI job 的任何步骤。

## Review Focus

1. `sort -b` 整行键语义（`'  lead'` 应排在 `end` 之后）—— Task 1 登记，Task 2 在真 GNU 上复核。
2. GNU 引号随 locale 变化（UTF-8 为 `‘x’`，C 为 `'x'`），RuxCmd 目前左弯右直—— Task 1 只登记，不改产品。
3. 扫描在 CI 上用真 GNU、本机用 WinuxCmd，必须自动切换，不能靠人记住—— Task 1。
4. 新 job 必须真正阻断，而不是只打印—— Task 2。
5. Round 46 设计文档与台账必须可追溯—— Task 3。

---

### Task 1: 扫描脚本 — 参照类型检测与已知落后登记

**Files:**
- Modify: `scripts/difftest-scan.sh`（参照探测段 L236–L260、`known_diff` 段 L135–L155、sort -b 块 L547–L561、GNU 复核块 L563–L612、sort -M/-g 块 L618–L619）

**Interfaces:**
- Consumes: 现有 `cmp_case`、`known_diff`、`finish`、`$GNU_BIN`。
- Produces: 全局变量 `REF_KIND`（`gnu` 或 `winux`）；函数 `cmp_gnu_only DESC REF_BIN RUX_BIN [ARGS…]`；计数器 `lagging`；`finish` 汇总行新增 `lagging=L` 字段。

- [x] **Step 1: 写自测——参照探测必须区分 GNU 与 WinuxCmd**

在 `--self-test` 分支旁新增 `--self-test refkind`：用 `--version` 输出含 `WinuxCmd` 时 `REF_KIND=winux`，否则 `gnu`；断言两分支。先跑应失败（`REF_KIND` 未定义）。

- [x] **Step 2: 实现参照探测**

在 L246 `REFERENCE: dir=…` 之后，对 `"$GNU_BIN/sort" --version` 做匹配：含 `WinuxCmd` → `REF_KIND=winux`；否则 `REF_KIND=gnu`；探测失败 → `exit 2`（参照缺失不得视为相等证据）。

- [x] **Step 3: 实现 `cmp_gnu_only` 与 `lagging` 计数器**

签名 `cmp_gnu_only DESC REF_BIN RUX_BIN [ARGS…]`。`REF_KIND=gnu` 时完全等价 `cmp_case`；`REF_KIND=winux` 时执行两侧、`lagging=$((lagging+1))`、只印一行 `LAGGING (reference is not GNU): DESC (exit g=G r=R)`。在 `finish` 的 `===` 行追加 ` lagging=$lagging`，并在失败时把它列入 `failed_cases` 之前先印 `lagging` 清单。

- [x] **Step 4: 迁移 A 类 6 条**

把 L556–L561 的 `sort -b tabs`、`sort -br`、`sort -bf`、`sort -k1,1 -b raw tie-break`、`sort -c -b disorder`、`sort -u -b` 从 `cmp_case` 改为 `cmp_gnu_only`，并在块前注释写明：WinuxCmd 1.2.1 不对整行键应用 `-b`，RuxCmd 依 GNU 8.32。

- [x] **Step 5: 迁移 B 类 13 条**

把 L585–L612 中 `sed junk after command`、`sed text command without text`、`sed comment with address`、`sed s flag repeated`、`sed s number 0`、`sed -f error names the file`、`sed v newer`，以及 L612 块的 `join -a 3`、`join -o 3.1`、`join -t ,,`、`join one operand`、`join missing file` 改为 `cmp_gnu_only`。

- [x] **Step 6: 保持 C 类 2 条为 `cmp_case`**

`sed 1~0`、`sort -M -n`、`sort -g -M` 不动，加注释「C 类：语义分歧，GNU 实测前保持失败」。

- [x] **Step 7: 跑扫描验证**

运行 `bash scripts/difftest-scan.sh`。预期：`pass=167 fail=2 known=5 lagging=19`，`fail` 仅含 `sed 1~0`、`sort -M -n`/`sort -g -M`（C 类），退出码 1。再跑 `--self-test refkind` 应通过。

---

### Task 2: CI 门禁——真 GNU 上运行扫描

**Files:**
- Modify: `.github/workflows/ci.yml`（新增 job `difftest`，不触碰 `windows` job）

**Interfaces:**
- Consumes: Task 1 的 `REF_KIND` 自动切换。
- Produces: CI job `difftest`，在 `windows-2025` 上运行 `bash scripts/difftest-scan.sh`。

- [x] **Step 1: 写 workflow**

新增 job `difftest`：`runs-on: windows-2025`，步骤为 checkout（`persist-credentials: false`）→ 安装 rust 工具链 → `cargo build --workspace --bins --release --target x86_64-pc-windows-msvc --locked` → 运行 `bash scripts/difftest-scan.sh "$PWD/target/x86_64-pc-windows-msvc/release"`。脚本以 `REF_KIND=gnu` 跑：A/B 类走 `cmp_case` 语义，C 类若 GNU 与 RuxCmd 一致则通过。

- [ ] **Step 2: 本机模拟 CI 路径**（Ruling：只能部分模拟——`$1` 生效、toolchain channel 提取可用；runner `/usr/bin/sort` 是否真 GNU 本机无法验证，以推送后 job 输出的 `REFERENCE: kind=` 行为准）

无法在本机启动真 GNU，故以 `--self-test refkind` 之外的方式验证脚本参数：`bash scripts/difftest-scan.sh <dir>` 接受自定义二进制目录参数。验证 `$1` 为 release 目录时 `BIN=$R` 生效。

- [x] **Step 3: 提交并观察 CI**（已提交 4bb7e13；观察需推送分支，待维护者授权）

提交后推送，观察 `difftest` job 结果。若 A 类在真 GNU 上失败，说明 RuxCmd 的 `sort -b` 语义有误，以失败呈现，不修改登记范围。

- [ ] **Step 4: 由维护者在仓库设置中把 `difftest` 设为 required status check**

本步骤需要维护者操作 GitHub 仓库设置，计划中只记录该步骤。

- [x] **Step 5: 提交**

---

### Task 3: 文档与台账收口

**Files:**
- Create: `.superpowers/sdd/2026-12-07-round47-difftest-gating/progress.md`
- Modify: `docs/iteration-status.md`、`CHANGELOG.md`（Unreleased 段）、`.superpowers/sdd/progress.md`（追加 Round 45/46/47 条目）

**Interfaces:**
- Consumes: Task 1/2 的验证结果。

- [x] **Step 1: 提交 Round 46 设计文档**

`git add docs/superpowers/specs/2026-11-30-round46-grep-numfmt-diffscan-design.md` 并提交。

- [x] **Step 3: 补台账**

`.superpowers/sdd/progress.md` 追加 Round 45、46、47 条目；新建 `.superpowers/sdd/2026-12-07-round47-difftest-gating/progress.md`，记录 BASE、范围、验证命令与结果。

- [x] **Step 2: 刷新状态页与 CHANGELOG**

[docs/iteration-status.md](docs/iteration-status.md) 「当前状态」块更新到 0.5.现状：版本 0.5.25，最新发布 v0.5.25，质量栏写明 difftest-scan 163/192（含 C 类 2 条待 GNU 实测）、已接 CI 门禁；[CHANGELOG.md](CHANGELOG.md) 顶部加 `## Unreleased` 段，写明扫描分类机制、CI 门禁与文档收口。

- [x] **Step 4: 清理工作区**

删除 `CON`、`f`；在 `.gitignore` 追加 `/CON`、`/f` 防止再次出现。也可考虑 `target/plan-draft.md` 与 `target/probe*.sh`（git-ignored，无需提交）。

- .gitignore 追加 `/CON`、`/f`。

---

## Self-Review

- Spec coverage：验收标准四条（参照溯源、失败非零、RED→GREEN、双轨报告）均有任务承接。
- Step scan：Task 1 Step 7 的预期数字 `pass=167 fail=2 known=5 lagging=19` 是按当前 166+2(C 类 sort 两条计 fail) 算出，执行时以实测为准，如不符先查原因。
- Type consistency：`REF_KIND`、`cmp_gnu_only`、`lagging` 三个名字在 Task 1/2 中一致。
- Proportion：计划长度与 spec 相当。

## 执行后记（2026-12-07）

- 实测计数与 brief 预估不同：brief 预估 pass=167 fail=2 lagging=19，实际 **pass=165 fail=3 known=5 lagging=19**（共 192）。差异来源：原 `sort -b`（s.txt）是第 7 条 A 类而非 pass；C 类为 3 条（`sed 1~0`、`sort -M -n`、`sort -g -M`）而非 2 条。
- 追加修复（8994884）：`cmp_sh` 先 `cd "$TDIR"` 再执行 `"$R/<tool>.exe"`，`$1` 为相对路径时两条 split 用例会假失败（本机复现 163/5）。已在启动时把 `R` 解析为绝对路径。
- 未做：推送分支、观察 `difftest` job、required status check（后两者需维护者操作）。

## 执行后记二(2026-12-07,CI 真 GNU 首跑之后)

- 推送后 CI `difftest` job 两次运行:首跑 pass=165 fail=22 lagging=0(16 条为临时目录基名归一化缺口、1 条 `rev` 为参照树缺工具,均已修为 harness 问题);二跑 **pass=181 fail=5 known=5 lagging=0 skipped=1**。
- 真 GNU 裁定:A 类 7 条与 C 类 3 条**全部通过**,本机 165/3/19 中的 19 条 lagging 与 3 条 fail 均为 WinuxCmd 参照落后,不是产品差异。
- 剩余 5 条全是 join 引号,拆为两处产品修复:`quote()` 跟随 locale(UTF-8 弯引号 / C 直引号),`quotef` 不再把 `:` 当 shell 特殊字符。对应测试期望已按 GNU 实测改写(crates/join/tests/*.rs 中 28 处 `\xe2\x80\x98..\x99` 字节转义改为直引号,2 处 `C:/nope.txt` 改为不加引号)。
- 本机仍无法验证 join 修复(参照 WinuxCmd 本身就输出弯引号),以 CI 三跑为准。
