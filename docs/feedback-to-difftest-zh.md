# 行为差异报告 → difftest 用例

行为差异只有能复现成 `scripts/difftest-scan.sh` 里的 `cmp_case`，才算可处理。**行为差异** issue 模板收集的正是写用例所需的字段：

- **环境**——记录参照工具的 `--version`，让「GNU」不再含糊。脚本按 `--version` 横幅把参照识别为 `REF_KIND=gnu|winux`：winux 参照无法仲裁需要真 GNU 的用例。
- **命令 + 完整调用和输入**——成为用例的命令行和夹具。
- **RuxCmd 结果 / GNU 结果**（stdout、stderr、退出码、文件变化）——成为期望/实际断言；只能由真 GNU 仲裁的用例走 `cmp_gnu_only`。
- **分类**——提示是输出格式、选项解析、文件效果还是 locale/引号，决定用例落在扫描脚本的哪一段。

## 处理流程

1. 用记录的参照版本本地复现。若参照是 WinuxCmd 且需要真 GNU，给候选打上 `needs-gnu-reference`。
2. 把输入缩到仍能复现差异的最小用例。
3. 在 `scripts/difftest-scan.sh` 中新增 `cmp_case`（或 `cmp_gnu_only`），用例 ID 带上 issue 编号。
4. 跑扫描：确认在报告版本上失败、修复后通过。在记录的参照上不复现的差异不建回归用例。
5. 收尾：用例注释里链回 issue，issue 里记下用例 ID。

这样反馈就不会漂成模糊的「兼容性」说法：每条被接受的报告都有机器可校验的用例，CI 的 `difftest` 门禁防止它回归。
