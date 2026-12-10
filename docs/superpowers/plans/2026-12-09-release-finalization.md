# Release Finalization Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use subagent-driven-development (recommended) or executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 正常发布和手动恢复共用独立的清单同步与校验，并可对同一个已发布 tag 重跑。

**Architecture:** `Release` 保留构建与上传；上传成功后调用 `Finalize release`。收尾先只读发现并校验发布哈希，再决定是否提出一个只改哈希的 PR；合并后重新运行可获得 `verified` 结果。

**Tech Stack:** GitHub Actions（Windows runner）、PowerShell 7、Git、GitHub CLI、现有 Cargo/Clap 与 VitePress 检查。

**Spec:** [2026-12-09-release-finalization-design.md](../specs/2026-12-09-release-finalization-design.md)

## Global Constraints

- 仅接受与 `main` 当前套件及包装清单完全同版的 `v<version>` 标签。
- 版本和路径只验证，不由收尾流程改写。清单只允许改 Scoop `hash` 与 winget `InstallerSha256`。
- 两份哈希均匹配时无写入、无提交、无 PR。PR 待合并与 `main` 已验证是两个不同结果。
- 收尾路径没有上传、删除或替换 Release 资产的操作。不改变 `main` 分支保护、`difftest` 要求或自动合并策略。
- 本次实施不创建或推送标签、不发布资产、不提交或推送当前工作。下一次预发布的远端验收单独安排。
- 不新增第三方运行依赖；`touch` 仅修改帮助描述，不修改实际解析行为。

## Review Focus

- 上一次只同步了一份清单：可修复合法但互不一致的哈希，不放宽常规清单门禁（任务 1）。
- 校验文件存在但写的是另一文件名，或返回多行：报错并保持两文件的原字节（任务 1）。
- 从较旧的 release tag 或非 `main` ref 手动重跑：在任何清单/远端写操作前停下（任务 1、2）。
- 已有同名分支或 PR，且包含其他改动：不覆盖、不强推；与预期 diff 完全一致才复用（任务 2）。
- 发布完成后 `main` 已推进：发 PR 前重新确认基线；超出最初验证的基线则停止，让下次从新 `main` 开始（任务 2）。

---

### Task 1: 可重复执行、先校验再修改的哈希同步

**Files:**
- Create: `scripts/manifest-helpers.ps1`, `scripts/tests/manifest-sync-tests.ps1`
- Modify: `scripts/check-manifests.ps1`, `scripts/sync-manifest-hash.ps1`, `scripts/build.ps1:81-92`

**Interfaces:**
- Produces: `Get-ManifestWorkspaceVersion([string]$CargoPath) -> string`；从 `[workspace.metadata.ruxcmd]` 读取合法的完整版本，不取其他 TOML 段里的 `version`。
- Produces: `Get-PublishedZipSha256([string]$ReleaseTag, [string]$Repository) -> string`；下载指定 ZIP 的 `.sha256` 到 stdout，检查命令退出码、单行、完整文件名和 SHA256，返回小写哈希。仓库从 `-Repository` / `GITHUB_REPOSITORY` 明确提供。
- Produces: `check-manifests.ps1 [-ExpectedVersion <version>] [-ReleaseTag <tag>] [-AllowHashMismatch]`。新开关仅供同步前校验，仍校验两边哈希各自格式，不接受与 `-ReleaseTag` 并用；默认保持严格。两清单的下载 URL 必须指向期望 tag 的精确 ZIP 文件名。
- Produces: `sync-manifest-hash.ps1 -ReleaseTag <tag> [-Repository <owner/repo>]`；成功退出，输出一行 `changed` 或 `verified`（日志走 `Write-Host`）。保留既有 `-ZipSha256` 路径。

- [ ] 写离线 RED 测试。复制真实清单、README 与脚本到唯一的含空格临时目录，用 PowerShell 的 `gh` 替身验证调用参数、返回 sidecar 文本和失败码；调用真实脚本，比较两个清单的字节。断言：同值为 `verified` 且保持文件原样；两份或单份旧值为 `changed`、只改相应字段，立即第二次跑为 `verified`；常规校验仍拒绝不一致的哈希。
- [ ] 补失败测试：`v0.5.25` 对 `0.6.0`、清单版本或 ZIP URL 错、sidecar 不存在、错误文件名、多行或非 SHA256。这些输入必须抛错，两清单的字节保持不变。增加 `0.6.1-rc.1` 且 TOML 前段含其他版本的正向夹具，锁定完整版本匹配。
- [ ] 运行 `pwsh -NoProfile -File scripts/tests/manifest-sync-tests.ps1` 看到旧脚本未满足准备好的断言。实现两个 helper、清单结构/哈希预检，以及逐文件同值跳过和更新后复核。用版本约束与预检保护 `-ZipSha256` 分支；只在所有预检成功后写文件。
- [ ] 将离线测试接入 `build.ps1 -Task Verify`；若入口夹具因新增脚本缺失而失败，把该脚本名加入对应 fixture stub 列表（`scripts/tests/entrypoint-tests.ps1`）。运行清单同步测试、`pwsh -NoProfile -File scripts/check-manifests.ps1` 和受影响的入口夹具，全部退出 0。

### Task 2: 可调用与可手动派发的发布收尾

**Files:**
- Create: `.github/workflows/finalize-release.yml`, `scripts/finalize-release.ps1`, `scripts/tests/finalize-release-tests.ps1`
- Modify: `.github/workflows/release.yml:11-162`, `scripts/build.ps1:81-92`

**Interfaces:**
- Consumes: `sync-manifest-hash.ps1 -ReleaseTag <tag> -Repository <owner/repo>` 的 `changed` / `verified` 结果。
- Produces: `finalize-release.ps1 -ReleaseTag <tag> -Repository <owner/repo>`；从干净的 `main` 基线工作，输出 `verified` 或 `pending-pr`（后者打印 PR URL）。
- Produces: `Finalize release`（`workflow_call` 与 `workflow_dispatch` 均有必填 `tag`）；可调用路径声明既有 `RELEASE_PAT` secret，只有确需读写恢复分支或 PR 时才由对应步骤使用，`verified` 路径用只读 token。PR 凭据须能触发现有 PR CI，但无需拥有跳过分支保护的权限。

- [ ] 写离线 RED 测试。用临时 bare 仓库和两个 checkout 验证 Git 操作，用 `gh` 替身模拟发布读取和开 PR。断言：`verified` 无远端写；`changed` 只推 `release-manifests/<tag>`、PR 基线为 `main`、主分支不变；第二次复用同一 PR；遇不同 diff 或远端 `main` 在校验后推进，非零退出且不覆盖已有分支。再覆盖远端分支已推但前次开 PR 失败时可恢复。
- [ ] 跑 `pwsh -NoProfile -File scripts/tests/finalize-release-tests.ps1`，先确认 RED 对应尚未实现的入口；实现 PowerShell 编排，核对预期两个文件的 diff，检查 Git/gh 各自退出码。在重用既有恢复分支/PR 时，须核对目标仓库、base `main`、匹配的 head 及完整 diff，不强推，不自动合并。
- [ ] 配置新工作流：自动调用和手动 `workflow_dispatch` 都只接受 `refs/heads/main`；checkout `main`，使用统一 concurrency group 串行化收尾、不取消运行中任务。`Release` 删除原有的同 job 同步步骤，新增 `needs: package` 的调用 job，显式传 tag 和所需 secret。原发行包和格式继续不变。
- [ ] 跑两组离线脚本测试并接入 `Verify`（同步更新 Task 1 已涉及的入口测试 fixture stub 列表）；用可用的 `actionlint` 检查两份工作流（未安装时在报告中区分 YAML 静态检查与 GitHub 实跑）。以只读方式做 v0.6.0 两次 no-op 验证，比较前后清单 diff、版本及 ZIP 摘要。新工作流上线前不派发；若本机网络或 token 条件不满足，保留离线结果和待远端步骤。

### Task 3: 文档和帮助与状态一致

**Files:**
- Modify: `docs/iteration-status.md:13-54`, `docs/roadmap-zh.md:76-97`, `docs/roadmap.md:76-97`, `docs/development-zh.md`, `docs/development.md`
- Modify: `crates/touch/src/cli.rs:11-35`, `crates/touch/tests/cli.rs`, `docs/compatibility-zh.md:123`, `docs/compatibility.md`

- [ ] 在 `crates/touch/tests/cli.rs` 新增 `help_describes_supported_relative_dates`，执行 `touch --help`，断言含 `yesterday` 和 `ago`、不含 `are not supported`。先运行 `cargo test -p touch --locked help_describes_supported_relative_dates`，确认旧帮助触发 RED。
- [ ] 更新帮助和双语兼容表：相对时间为 `now` / `yesterday` / `tomorrow` 及 `N unit(s) [ago]` 等已有子集；具体单位按 `ruxcmd-core::timefmt` 真实语法，不承诺完整 GNU 日期解析。运行 `cargo test -p touch --locked`。
- [ ] 更正文档：v0.6.0 资产已发布、清单人工核对匹配、原发布运行的末尾校验跳过；PR 中的结构检查与发布后线上校验分开。共享尺寸后缀、相对日期、纪元换算按已落地范围列出。运维文档描述如何手动收尾、`pending-pr` 复核/合并及重试；提醒若版本已推进就不要合并旧版本恢复 PR。完整远端发布仍标待验证。
- [ ] 运行 `npm run docs:build`、`cargo fmt --check`、`git diff --check`，查阅最终 diff，确认没有修改 `touch` 运行时实现或版本/清单内容。

## 远端验收（另行安排）

- v0.6.0 手动收尾运行两次，均为 `verified`，没有新增提交、PR 或资产变更（前提是 `main` 仍为 0.6.0）。
- 在下一次预发布或专用验收仓库上，准备完全同版的 workspace、锁文件、README 与清单；现有 `bump-version.ps1` 只接收数字三段版本，不能拿稳定版 tag 冒充预发布。验证上传成功后自动调用收尾；校验 `pending-pr`、PR 的 `difftest` 门禁、合并后同 tag 重跑 `verified`；失败后只重跑收尾。记录完整运行 URL 和资产前后 digest。
