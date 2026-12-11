# 迭代状态

项目方向：优先服务 Windows 日常命令行与脚本使用。当前阶段已从「功能补齐」转入「分发与闭环」——先把发布基线稳定化，再围绕分发、反馈回流与承诺冻结补齐闭环。中期方向见[发展方向与见解](roadmap-zh.md)（[English](roadmap.md)）。

## 定位规则

以套件版本、源码提交和验证结果定位进度。历史台账的 Round 编号存在重复，只作为历史标题；不重写或重新编号已有记录。

- 当前代码与兼容性范围：[CHANGELOG](../CHANGELOG.md)、[兼容性表](compatibility-zh.md)。
- 逐轮执行记录：[旧台账](../.superpowers/sdd/progress.md)（Round 26–34 覆盖 0.5.2–0.5.10）。
- 发布基线稳定化的原始设计与计划：[设计](superpowers/specs/2026-11-07-release-baseline-design.md)、[实施计划](superpowers/plans/2026-11-07-release-baseline.md)。

## 当前状态（2026-12-11）

| 项目 | 值 |
| --- | --- |
| 套件版本 | **0.6.0**（[Cargo.toml](../Cargo.toml) `workspace.metadata.ruxcmd.version`） |
| 最新发布 | **v0.6.0** 已发布（VitePress 双语文档站上线；「行为差异」反馈→difftest 用例闭环；check-manifests `-ReleaseTag` 核对已发布哈希；join 引号 GNU 对齐与差分基建接入 CI 门禁） |
| 发布自动化 | [v0.6.0](https://github.com/wangdxnum1/RuxCmd/releases/tag/v0.6.0) 四项资产已上线。该版 [Release 运行](https://github.com/wangdxnum1/RuxCmd/actions/runs/48002100230) 上传成功，但清单同步失败、末尾校验跳过；随后在 `main` 上手动运行独立收尾两次（[第一次](https://github.com/wangdxnum1/RuxCmd/actions/runs/48467508721)、[第二次](https://github.com/wangdxnum1/RuxCmd/actions/runs/48467793859)），均返回 `verified`，未创建恢复分支或 PR，`main`、tag 与发布资产保持不变。`pending-pr` 写入路径仍待预发布验收。 |
| 命令 / 包 | 145 个 crate → 142 个独立可执行文件 |
| 质量 | [合并后 main CI](https://github.com/wangdxnum1/RuxCmd/actions/runs/48545188542) 的 Windows Verify 和 `difftest` 均通过；[PR #5](https://github.com/wangdxnum1/RuxCmd/pull/5) 将 5 条 `numfmt` 差异纳入 GNU 严格门禁，[GNU coreutils 8.32 差分](https://github.com/wangdxnum1/RuxCmd/actions/runs/48538985800/job/149125797540) 为 `pass=191 fail=0 known=0 lagging=0 skipped=1`。`difftest` 自 v0.6.0 起是 `main` 的必过检查。 |
| 方向 | 稳定性与 GNU 移植准确性为轴；v0.6.0 已增补文档站（GitHub Pages）、行为差异反馈闭环、已发布哈希校验，winget/scoop 分发落地转长期规划 |

当日（2026-11-07）连续发布 **11 个版本**（v0.5.0 → v0.5.10），随后以 0.5.11 收口文档与进度。主要增量均为 GNU 逐字节对齐与基建：

- 0.5.1–0.5.2：bc `scale`/`ibase`/`obase`、cut `-n`/`--complement`、校验和 `-b/-t`、uniq 输出操作数、truncate 全部调整符与 `--io-blocks`。
- 0.5.3–0.5.4：cp 硬链接/备份、diff `-r` 与 GNU 时间戳；du `--time`/`--time-style`/`--files0-from`/块缩放，抽出 `ruxcmd-core::timefmt`。
- 0.5.5–0.5.7：grep 二进制文件模式、mv 提示流；zip 追加更新语义与百分比、dd EBCDIC 转换；`ruxcmd-core::disk` 基建带动 iostat/sar `-d` 设备报表、nslookup SRV。
- 0.5.8：发布基础设施加固——[scripts/check-manifests.ps1](../scripts/check-manifests.ps1) 纳入 Verify，修复 v0.5.5/v0.5.6 清单 SHA256 断链，并固化「发布后下载 .zip.sha256 核对清单哈希」收尾步骤。
- 0.5.9–0.5.10：find 相对日期与时区后缀（GNU `parse_datetime` 子集）；cp `VERSION_CONTROL` 环境变量、grep 目录操作数计数行。
- 0.5.11：纯文档收口——兼容表 head/mv 过期描述纠偏、README 版本残留修正、迭代状态页重写、新增双语 roadmap、归档 0.4.8 缺口快照。无 CLI 行为变更。

环境与验证约束：本地全量 `build.ps1 -Task Verify` 需要管理员权限、允许子进程脱离 Job 且允许 ICMP 的环境。这类限制源于 Windows Agent 沙盒以**受限/过滤令牌**启动子进程（同一现象也让 SChannel 的 `AcquireCredentialsHandle` 失败，见[旧台账](../.superpowers/sdd/progress.md) Round 35）。受限会话中四个包的测试会失败，均与代码无关：`chmod` 的 junction 测试（`mklink /J` 被拒）、`chown` 的 `SetNamedSecurityInfoW`（缺 `SeTakeOwnershipPrivilege`/`SeRestorePrivilege`，error 5）、`nohup` 的 detached child（Job 禁止脱离，60s 超时）、`traceroute` 的 loopback（`IcmpSendEcho` Request failed）。以 unrestricted / 管理员会话重跑可通过（历史记录 243.1s）；本轮排除这四个包后 `cargo test --workspace --exclude ...` 346 项结果全绿、退出 0。正式发布由 GitHub Actions 在 `windows-2025` runner 上执行同款全量 Verify。逐轮验证与发布记录以[旧台账](../.superpowers/sdd/progress.md)为准。

## 已核验的历史发布基线

| 版本 | 源码提交 | 核验结果 |
| --- | --- | --- |
| 0.4.9 | `bf50d0e87019354ef9cb91fd153ca0bd0304f3e3` | Release 成功；ZIP SHA256 与清单匹配，manifest 的 sourceCommit 与 tag 一致且 dirty=false；发布包 GNU 差分 942 通过、0 失败、39 跳过 |

基线 main 提交 `2d79cfb9a8cfca050cf872e57a933adab1f23691` 只在上述源码后追加台账。本地全量 Verify 通过：1613 项 Rust 测试通过、19 项忽略，142 项冒烟检查；独立兼容表检查发现 cut/diff/mktemp 三处选项漏列。远端 CI 在兼容表步骤失败，Release 当时没有此检查——该缺口已由 0.5.0 的「兼容表校验纳入 Verify」门禁关闭。

- [0.4.9 Release](https://github.com/wangdxnum1/RuxCmd/releases/tag/v0.4.9)
- [Release 运行](https://github.com/wangdxnum1/RuxCmd/actions/runs/42317376720)
- [基线 CI 运行](https://github.com/wangdxnum1/RuxCmd/actions/runs/42317436193)

## 下一阶段（进行中 / 已排期）

来自 [roadmap-zh.md](roadmap-zh.md) 的取舍：**分发是乘数，不是继续堆功能**；winget/scoop 提交按维护者决定转长期规划。

1. **文档与进度闭环**：0.5.11 完成——兼容表过期描述纠偏、本页重写、方向文档纳入索引、历史缺口快照归档。
2. **发布收尾与上传解耦（只读路径已验收）**：`Release` 上传后自动调用 `Finalize release`，也可针对同一个已发布 tag 手动重跑。哈希已匹配则返回 `verified`，否则提出只改哈希的恢复 PR（`pending-pr`），交由现有门禁合并；工作流不直接推 `main`。下一次获准预发布时，再验证自动调用、恢复 PR 及合并后重跑。操作见[开发指南](development-zh.md#资产已上传后的恢复)。
3. **v0.6.0 —— 文档站与反馈闭环（已发布）**：VitePress 双语文档站（GitHub Pages，站点 https://wangdxnum1.github.io/RuxCmd/）、「行为差异」Issue 模板（反馈直连 difftest 用例）、`check-manifests.ps1 -ReleaseTag` 已发布哈希核对；winget-pkgs PR、公开 scoop bucket 转长期规划，代码签名评估留待 1.0 之前。
4. **1.0 —— 承诺冻结**：需配套机器可校验的 CLI 契约快照（`--help`/退出码/关键输出格式的黄金文件进 Verify），让「冻结」成为门禁而非口头承诺。

未开工部分的执行细节以 roadmap 与逐轮台账为准；本文只记录已发生的事实与当前锚点。
