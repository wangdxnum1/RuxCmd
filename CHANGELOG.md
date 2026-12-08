# Changelog

## 0.6.0 — 文档站、反馈闭环与发布哈希校验(2026-12-08)

- 文档站:新增 VitePress 文档站(中英双语导航、侧栏、本地搜索),首页与 `.github/workflows/pages.yml`,`npm run docs:build` 本地通过;GitHub Pages 已启用为 GitHub Actions 来源,站点地址 https://wangdxnum1.github.io/RuxCmd/。
- 反馈闭环:新增「行为差异」Issue 模板与 `docs/feedback-to-difftest*.md`,把用户反馈对齐到 `scripts/difftest-scan.sh` 的 `cmp_case`/`cmp_gnu_only` 用例字段;纳入 difftest 门禁防回归。
- 发布校验:`scripts/check-manifests.ps1` 新增 `-ReleaseTag`,从已发布 Release 的 `.zip.sha256` 资产核对清单哈希,抓出「哈希格式合法但停留在旧版本」的断链;接入 `release.yml` 发布后步骤与 `check-manifests.yml` PR 门禁。
- join:诊断引号跟随 locale——GNU `quotearg` 在 UTF-8 locale 下用弯引号 `‘’`,在 C/POSIX 下用直引号 `''`;此前无条件输出弯引号,CI 真 GNU(`LC_ALL` 未设)下 4 条用例不一致。
- join:`quotef` 不再把 `:` 视为 shell 特殊字符——GNU 8.32 对 `C:/x/nope.txt` 原样打印,此前加了外层引号;反斜杠路径仍加引号(`\` 在 GNU 列表中亦为特殊字符)。
- 差分基建:首次在 CI 真 GNU(coreutils 8.32 / grep 3.0,windows-2025)上运行的结果为 pass=181 fail=5 known=5 lagging=0 skipped=1;A 类 `sort -b` 7 条与 C 类 3 条(`sed 1~0`、`sort -M -n`、`sort -g -M`)在真 GNU 上全部通过——本机 WinuxCmd 参照落后于产品的判断得到证实;5 条 join 引号差异即上述两条修复。
- 差分基建:`scripts/difftest-scan.sh` 按参照二进制 `--version` 横幅识别参照类型(`REF_KIND=gnu|winux`,探测失败退出 2),新增 `cmp_gnu_only`:参照为真 GNU 时与 `cmp_case` 完全等价,参照为 WinuxCmd 时两侧仍执行、计入 `lagging` 并只印一行,不再把「参照落后」与「产品差异」混为一谈;汇总行新增 `lagging=N`。
- 差分基建:7 条 `sort -b` 整行键场景(A 类)与 12 条 GNU 诊断文案/引号场景(B 类:sed 7、join 5)改为 `cmp_gnu_only`;`sed 1~0`、`sort -M -n`、`sort -g -M`(C 类语义分歧)保持 `cmp_case` 并在 GNU 实测前保持失败。本机(WinuxCmd 1.2.1 参照)结果 pass=165 fail=3 known=5 lagging=19,退出码 1。
- 差分基建:修正临时目录路径归一化——RuxCmd(原生 Windows)与 GNU(经 MSYS `/tmp`)对同一临时目录打印的路径形态不同,此前只剥离到 `Temp/`,残留 `tmp.XXXX/` 基名导致 16 条用例在 CI 真 GNU 参照上假失败;现两侧均剥离到基名。参照树缺少某工具(util-linux `rev` 不在 Git-for-Windows 中)时计 `SKIP` 而非失败,汇总行新增 `skipped=N`;新增 `--self-test skip`。
- 差分基建:`$1`(发布目录)在启动时解析为绝对路径;此前以相对路径调用时,`cmp_sh` 先 `cd` 进临时目录再执行 `"$R/<tool>.exe"` 会落空,导致 split 两条用例假失败。
- 差分基建:新增 `--self-test refkind` 与 `--self-test gnuonly` 自测,覆盖参照识别与两种比较分支。
- CI:新增 `difftest` job(windows-2025),在 runner 自带的真 GNU coreutils 上运行同一扫描脚本;`windows` job 未改动。该 job 已设为 main 分支的 required status check(经 GitHub API,要求 `difftest`、app_id=15368,strict=false,enforce_admins=false)。
- 文档:补提交 Round 46 设计文档;迭代状态页刷新至 0.5.25。

## 0.5.25 — GNU 对齐补强与 grep/numfmt 差分覆盖(2026-12-06)

- join:按 GNU 8.32 对齐选项解析、排序顺序检查与 `-o` 字段输出；补充 GNU 文件名诊断与选项组合集成测试。
- sed:按 GNU 4.9 重写脚本解析与文本命令执行，修正命令后缀、地址注释、`s` 标志重复、大小写与 `-f` 错误文件名诊断；补充 GNU 脚本与文件名集成测试。
- sort:新增 `-g` 通用数值排序的 NaN 优先比较；`-M` 与 `-n/-g/-h` 任意两个同给时按 GNU 8.32 报错退出 2；修正 -b 整行排序空格语义；补充 GNU 差分用例。
- 差分基建:`scripts/difftest-scan.sh` 汇总失败必须返回非零，增加受控不一致自测；Round 46 新增 11 个 grep 场景与 8 个 numfmt 场景，记录参照路径/版本与 locale，递归路径只做必要的分隔符归一化；WinuxCmd 1.2.1 作为本地回归口径、原生 GNU 无法启动时明确标记未验证，不以 WinuxCmd 差异单独驱动产品语义修改。
- 方法论:本轮行为变化先 RED 集成测试、再 GREEN 实现；fmt/clippy/受影响 crate 测试/发布构建与差分扫描均核验。

## 0.5.24 — 差分扫描第二轮收敛：join/od/uniq/sort/sed 补齐 GNU 行为(2026-11-29)

- 基建:scripts/difftest-scan.sh 扩展至 95 用例（15 命令 × 参数组合）；修正测试数据/路径归一化/分页横幅等脚本伪影，保留全部真实差异作为必须修复的缺口。
- join:改用排序归并语义（取代原 HashMap），修复默认连接重复行；新增 `-a1/-a2/-v1/-v2`、`-o FIELDS`（含字段 0）；按 GNU 校验非法字段号/字段规格（退出 1）。
- od:新增 `-b`（等价于 `-t o1`，八进制字节）。
- uniq:新增 `-w N`（在 `-f`/`-s` 跳过后按字节截断比较键）。
- sort:新增 `-M`（月份排序，未知月份先于已知月份）与 `-k F.C[,F.C]` 键内字符偏移；修正 `-b` 只作用于显式 `-k` 键（整行比较保留前导空白，与 GNU 一致）；`-M` 与 `-n/-g/-h` 共存时按最后指定模式生效。
- sed:新增 a/i/c 文本命令、`N~M` 步进地址、`N,+K` 相对地址、`!` 取反；修复正则地址闭合、`-n` 下 c 文本、同一 `-e` 多条 a/i/c、非法零步进等 GNU 边界行为。
- 方法论:全部期望输出取自本机 GNU coreutils 8.32 / sed 4.9 实测；每个行为变化先 RED 集成测试、再最小 GREEN 实现；最终 95/95 全绿，fmt/clippy/受影响 crate 测试/发布构建均通过。

## 0.5.23 — 差分扫描收敛：awk FS 多形态、uniq -s、wc 列对齐、sed y///z、sort -g/-k 修饰/-c 诊断(2026-11-28)

- awk:FS 多形态——空串逐字符成字段、单字符字面切分、多字符按 ERE 切分（空匹配不切分，gawk 5.4.0 实测）；`cmd | getline` 与 `cmd |& getline` 的管道读入同样按 RS 切分（GNU 实测）；sub/gsub 与字段赋值重切分共用同一套规则。
- uniq:新增 `-s/--skip-chars`（在 -f 之上跳过字节，GNU）。
- wc:列对齐对齐 coreutils 8.32 compute_number_width——共享宽度 = 正则文件 stat 字节大小之和的位数（非实际计数），stdin/非正则输入最小 7，单操作数单列宽 1；首列无前导、列间单空格。
- sed:新增 `y/from/to/` 逐字节转换（
/	/ 与转义分隔符解码、首现字符优先、长度不等报 GNU 同款文案）与 `z` 清空模式空间（GNU 扩展）；未知命令改用 GNU 引号对 `` `X' ``。
- sort:新增 `-g` 通用数值排序（完整浮点含科学计数法；与 -n/-h 互斥报 options '-gn' are incompatible）；`-k` 支持每键附加修饰符 n/g/h/f/b/r（与全局叠加、end 字段修饰符作用于整键、`-k2,1` 空键走后备比较），数字缺失/杂散字符/零字段号报 GNU 同款文案（退出 2）；`-c/-C` 逐行诊断（`sort: <操作数>:<行号>: disorder: <行>`，多操作数报 extra operand 退出 2），缺失文件 -c 报 open failed、其它模式报 cannot read。
- 方法论:新增 scripts/difftest-scan.sh 系统化差分扫描（15 命令 × 参数组合，55 用例全绿）；本轮全部期望输出取自本机 GNU coreutils 8.32 / gawk 5.4.0 / sed 4.9 实测。

## 0.5.22 — awk RS 多形态/ENDFILE/BEGIN getline、六项缺陷修复(2026-11-28)

- awk:RS 支持单字符、多字符 ERE（gawk 扩展）与 "" 段落模式；RT 保存匹配的分隔文本，三种形态与末记录/EOF 边界均按 gawk 5.4.0 实测对齐；RS 可运行中切换；CRLF 输入按 GNU 文本模式剥 `\r\n`，行内尾部空白保留。
- awk:新增 BEGINFILE/ENDFILE 伪规则——逐文件触发（空文件与 stdin 亦然）、FILENAME 逐记录更新；BEGINFILE 中 ERRNO 持打开错误，`nextfile` 跳过文件（无其 ENDFILE、退出码不变），不处理则为致命退出 2；`nextfile` 在 BEGIN/END/ENDFILE 与 `next` 在 BEGIN/BEGINFILE/ENDFILE 中按 gawk 报解析错误。
- awk:BEGIN 阶段的 getline 读取首条主输入记录（`getline var` 只赋变量），无输入返回 0，首操作数打不开为致命退出 2，并触发 BEGINFILE（gawk）。
- awk:表达式级赋值 `var = expr` 生效——模式位置的 `FS="," { ... }` 惯用法与链式 `x=y=1`；与 gawk 一致，字段在记录读入时切分，模式中的 FS 赋值从下一条记录生效。
- awk 修复六项既有缺陷:print 参数列表以函数调用结尾时闭括号被截断（未加花括号的循环体）、function 定义向 stderr 输出 DBGParsed 调试行、解析错误双 `awk:` 前缀、主输入记录尾部空白被吞、赋值型模式 `FS="," { ... }` 被拆成裸变量默认 print、文件错误消息本地化（改为 C 风格 strerror 文案）。

## 0.5.21 — uniq/comm 分组与排序校验开关、sha 家族 --strict、dd conv 完整面(2026-11-28)

- uniq:新增 `-D/--all-repeated[=none/prepend/separate]`（打印重复组全部成员，prepend/separate 分隔组，-z 时分隔符为 NUL；-u 组合时打印组首之外的成员）与 `--group[=prepend/append/separate/both]`（打印全部行并按组分隔，空输入无分隔行，末行缺换行时补齐）；`-D -c` 与 `--group`×过滤器按 GNU 报错，非法方法名报 invalid argument 退出 1，`-D` 与 `--all-repeated` 同给时最后一个生效。期望输出全部以 MSYS2 GNU coreutils 8.32 实测为准。
- comm:新增 `--check-order`/`--nocheck-order`。排序校验修正为 GNU 三态语义——默认只在出现 unpairable 行之后检查（此前对全可配对输入的乱序会误报），`--check-order` 无条件检查且检出即退出，文件结束时对最后两行复检；`--total` 汇总行改在结尾诊断之前输出（与 GNU 顺序一致）。
- md5sum/sha1sum/sha256sum/sha512sum/b2sum:新增 `--strict`——校验模式遇到 improperly formatted 行（含空行）退出 1。同时修正告警语义：此前静默跳过非法行且告警全局汇总一次，现按 GNU 逐清单文件发出 improper → mismatch → unreadable 告警（GNU 8.32 实测）。
- dd:conv 新增 `swab`（奇数尾字节结转跨块、结束/count 停止时冲刷）、`block`/`unblock`（+`cbs=` 操作数：定长记录转换、记录跨 ibs 边界、超长行截断、unblock 去尾空格补换行；未给 cbs 为直通）并补齐冲突检查——`block`+`unblock`、`lcase`+`ucase` 同给报错（此前 ucase/lcase 同给静默以 ucase 为准）。转换顺序固化为 sync → swab → block/unblock → ucase/lcase → 表（探针实测）。

## 0.5.20 — sort -b/-s/-C 新选项(2026-11-14)

- sort:新增 `-b/--ignore-leading-blanks`（比较前跳过前导空格）、`-s/--stable`（等值行保留输入顺序，禁用末行逐字节后备比较）、`-C/--check-silent`（类似 -c 但无诊断输出，仅退出码）。

## 0.5.19 — 版本号自动化脚本、兼容表纠偏(2026-11-14)

- 基建:新增 scripts/bump-version.ps1——一条命令完成版本号推进（Cargo.toml、desktop/src-tauri/Cargo.toml + Cargo.lock、README ×2、scoop/winget 清单）并自动运行 check-manifests 校验；根治手工 bump 遗漏 desktop 版本号和 Cargo.lock 的重复事故。
- 文档:sha 系列（md5sum/sha1sum/sha256sum/sha512sum）兼容表纠偏——GNU 8.32 实测同样拒绝 （--zero 在校验模式下不受支持），NUL 清单解析不是缺口而是与参照一致；不支持 --strict 保留。

## 0.5.18 — comm 排序校验(2026-11-14)

- comm:新增排序输入校验——检测到乱序行时 stderr 报 `comm: file N is not in sorted order`（每文件首次），结尾报 `comm: input is not in sorted order`，退出码 1；比较输出照常。与 MSYS2 GNU comm 8.32 实测一致。

## 0.5.17 — du --inodes、-X/--exclude-from(2026-11-14)

- du:新增 `--inodes`——计数子树条目数（文件+目录各算 1）替代块大小；与 -a 组合时文件行计数 1、目录行计子树总数。
- du:新增 `-X/--exclude-from=FILE`——从文件读排除模式（每行一条，空行跳过），与 --exclude 模式合并；`-` 读 stdin。

## 0.5.16 — touch 相对日期、timefmt 语法共享(2026-11-14)

- touch:`-d/--date` 新增相对日期——`now`/`yesterday`/`tomorrow`/`N unit(s) [ago]`（second/minute/hour/day/week/fortnight/month/year），语法与 find -newermt 一致（实测 GNU touch -d yesterday = now−1 天保留时钟）。
- 基建:相对日期语法提升到 ruxcmd-core::timefmt（parse_relative + apply_relative + RelativeShift），find -newermt 与 touch -d 共享一份实现；find 移除本地拷贝。

## 0.5.15 — sizeword/纪元换算统一、发布后清单自动同步(2026-11-14)

- 基建:ruxcmd-core 新增 `sizeword` 模块——GNU 尺寸后缀双底表（K/KB/M/MB/… 到 E/EB，1024/1000 进制）+ dd 的 c/w/b/kib/mib/gib 扩展；du `--block-size`、truncate `-s`、dd 数字操作数三处后缀表统一为一份；dd 顺带补齐 GNU 对齐的 T/TB/P/PB/E/EB（此前缺失，GNU 8.32 支持）。
- 基建:timefmt 新增 `days_from_civil` 与 `civil_to_epoch_seconds`——find 与 zip 的 Howard-Hinnant 算法拷贝统一为一份共享实现。
- 发布自动化:新增 scripts/sync-manifest-hash.ps1（正则替换清单中任意现有 SHA256 哈希 + check-manifests 复核）；release.yml 发布步骤后追加 "Sync manifest hashes after publish" 自动提交推送——消灭手动 hash 同步环节。

## 0.5.14 — 升级链路稳定性与安装结构整理(2026-11-10)

CLI 命令无变更；本版集中修复实测中暴露的升级问题并整理安装目录。

- **下载修复**：`ureq` 的整体超时（含读取响应体）导致 60 MB 包在 20 秒内下不完即被掐断，表现为 `peer closed connection without sending TLS close_notify`。改为连接超时 + 空闲读超时，下载不再受总时长限制。
- **断点续传**：GitHub 资产支持 `Range`/`206`，下载中断后重试从已有字节继续，不再从头重下；并增加自动重试、停滞检测与传输中断识别。
- **升级过程可见**：Inno 由 `/VERYSILENT`（完全无界面）改为 `/SILENT`（显示安装进度窗口）；交接提示停留 4 秒并说明后续动作，不再是点一下就黑屏几十秒。
- **交互精简**：移除「下载并安装」前的 WebView 原生确认弹窗，点击后直接开始。
- **安装结构**：`ruxcmd-desktop.exe` 从 `bin\`（PATH 目录）移到安装根目录 `%LOCALAPPDATA%\RuxCmd\`；`bin\` 只保留命令与 shim。Inno 升级时自动清理旧位置残留，UI 的完整性校验与重启路径同步适配，并兼容旧布局。
- **暂存目录**：更新下载暂存从 `%LOCALAPPDATA%\RuxCmd\Desktop\updates`（污染安装目录）移到系统临时目录 `%TEMP%\RuxCmd\Desktop\updates`。
- **自动清理**：升级成功后 helper 删除本次下载的 `<id>` 目录（含 setup.exe 与日志）；失败时保留日志供排查。每次升级不再留下约 19 MB 残留。
- **文案**：界面不再暴露服务商与实现细节（GitHub Releases、API 限流、ETag/304、下载路径等）。

## 0.5.13 — 桌面 UI 体验打磨(2026-11-09)

仅调整 RuxCmd Desktop 界面与窗口行为，CLI 命令无变更。

- 关于页：默认 960×700 窗口内一屏展示全部信息，不再出现滚动条；补齐「安装时间」（Inno 安装读卸载记录的 `InstallDate`）与「发布包 ZIP SHA256」（本地未记录整包哈希时改用已发布资产的哈希），长哈希独立成行、可选中复制。
- 关于页：移除「dirty 标记」「安装方式」等用户无需关心的内部字段；修复「已安装」徽标出现双层边框的问题（容器与内部 pill 重复描边）。
- 窗口：改为固定尺寸 960×700，禁止拖拽改变大小与最大化（`resizable`/`maximizable` 均为 false）；在高 DPI 或小屏幕上启动时自动缩到工作区，避免窗口超出屏幕且无法调整。
- 设置页：移除「设置仅在本次运行内生效」提示与「能力边界与设计约束」整块说明，只保留「更新偏好」。
- 文案：界面不再暴露服务商与实现细节（如「GitHub Releases」「GitHub API 限流」「ETag/304」），统一改为面向用户的说法；错误提示同步调整。

## 0.5.12 — 带 UI 的安装包与发布链路闭环(2026-11-09)

首个随套件分发 RuxCmd Desktop（UI）的正式版本；无 CLI 行为变更。

- 打包：`package.ps1` 将 `ruxcmd-desktop.exe` 放入 ZIP 的 `bin/` 并写入 manifest 的 `desktop` 字段；`RuxCmd.iss` 新增 `desktop` 组件（`full` 安装类型默认勾选），安装/卸载/升级时一并处理 UI 可执行文件；发布 ZIP 同时附带 `install.ps1`、`common.ps1`、`process-job.ps1`，供应用内升级调用。
- 桌面 UI：新增独立 Tauri 2 工作区 `desktop/src-tauri`（只读探测、安装完整性校验、GitHub Releases 检查与三方 SHA256 交叉校验、诊断信息）；实现 P2 自更新写路径 `prepare_update` / `apply_update` / `cancel_update` 及 `update-stage` / `update-progress` / `update-log` / `update-finished` 事件，helper 等 UI 退出后再执行安装，覆盖脚本安装与 Inno 安装两种方式。
- CI：修复 job 级 `CARGO_TARGET_DIR` 泄漏到 `entrypoint-tests.ps1` 夹具子进程导致 Debug/Release 断言失败的问题——移除 job 级变量，并在夹具内局部保存/移除/恢复该变量；`Desktop checks` 独立缓存键与目标目录，fmt / clippy / test 纳入全量 CI。
- 修复：UI 读取 `latest.html_url` 与后端 `serde(rename_all = "camelCase")` 序列化出的 `htmlUrl` 不一致，导致「在浏览器中查看发布页」按钮携带 `"undefined"` 而失效；新增序列化字段名契约测试防止回归。
- 收尾：`release.yml` 的桌面缓存步骤补齐 `workspaces: desktop/src-tauri`，与 CI 对齐。

## 0.5.11 — 文档与进度闭环(2026-11-07)

纯文档与发布状态收口，无 CLI 行为变更。

- 兼容表纠偏（中英双份）：`head` 移除残留的「`-n` 与 `-c` 互斥」旧文，改为 0.5.1 起可组合、最后出现的选项生效（经 `crates/head` 源码、测试与 CHANGELOG 核实）；`mv` 移除结尾与同行矛盾的「`-i` 提示写 stdout」旧文，统一为写 stderr（经 `crates/mv` 源码核实）。
- README 纠偏（中英双份）：`-Source 0.4.5` 与 `git tag -m "RuxCmd 0.4.5"` 等版本残留先对齐到 0.5.10，随本版发布统一提升为 0.5.11；「发展方向与见解」纳入文档索引。
- 迭代状态页重写到 v0.5.10 真实进度：记录当日 11 次发布、HEAD、Verify 门禁组成与 junction 测试的环境约束；保留 0.4.9 历史基线；新增下一阶段优先级（发布自动化收尾、分发落地、1.0 承诺冻结需 CLI 契约快照）。本版发布后锚点同步至 0.5.11。
- 新增双语发展方向文档 `docs/roadmap{,-zh}.md`（定位、现状判断、四条主线、非目标、版本路线图、风险与度量）。
- 归档 0.4.8 时代的 `gaps-048.txt` 到 `docs/archive/gaps-0.4.8-snapshot.txt` 并加说明头，明确其不代表当前状态，避免腐化缺口清单被误读。

## 0.5.10 — cp VERSION_CONTROL、grep 目录计数(2026-11-07)

- cp:VERSION_CONTROL 环境变量支持——裸 `-b` 的备份模式取自该变量（none/off/0、simple/never/3、existing/nil/2、numbered/t/1，无效值报 GNU 同款四行 Valid arguments 错误），`--backup=CONTROL` 显式控制仍覆盖环境变量；无 -b/--backup 时环境变量不启用备份（coreutils 同语义）。
- grep:未加 -r 的显式目录操作数对齐 GNU——stderr 报 Is a directory 的同时，`-c` 仍输出 0 计数行（单操作数裸计数、多操作数 name:0），退出码为 2（trouble）。

## 0.5.9 — find 相对日期与时区后缀(2026-11-07)

- find:`-newermt`/`-newerat` 日期解析对齐 GNU parse_datetime 子集——`now`/`yesterday`/`tomorrow`（相对当前时刻；实测 yesterday = now−1 天而非昨夜零点）、`N unit(s) [ago]`（second/minute/hour/day/week/fortnight 按时长，month/year 按日历移位并夹紧月末，`a/an` 计数）、紧凑 `YYYYMMDD[Thh[mm[ss]]]`、时区后缀 `Z`/`+hh[[:]mm]`（后缀固定距尾判定，仅当基准含时间分量，避免把 YYYY-MM-DD 的连字符误读为时区符号）。与 MSYS2 GNU find 11 组语义实测一致。
- 文档:sed 兼容表核实——嵌套替换分组反向引用（GNU 与本实现逐字节一致，此前记忆为缺口，实为已实现）。

## 0.5.8 — 发布基础设施加固(2026-11-07)

- 新增 `scripts/check-manifests.ps1` 并纳入 Verify 门禁：校验 scoop/winget 清单与 README 的版本号与 Cargo.toml 工作区版本一致、下载 URL 指向对应版本的 zip、SHA256 字段为 64 位十六进制、winget 与 scoop 哈希相等——版本号推进时遗漏清单更新会在门禁即失败，不再等到发布。
- 修正清单 SHA256 断链：v0.5.5/v0.5.6 的哈希更新此前从未写入（脚本失败被误判成功，清单停留在 v0.5.4 的哈希），校验和安装会失败；现同步至 v0.5.7 实际 ZIP 哈希（38e5a45e…），并已回溯核对 v0.5.4-0.5.7 五个发布的 sha256 文件。
- 发布流程教训固化：每次 Release 完成后必须下载该版本的 .zip.sha256 与清单哈希核对后才算收尾。

## 0.5.7 — iostat/sar 设备报表、nslookup SRV(2026-11-07)

- 基建:ruxcmd-core 新增 `disk` 模块——经 IOCTL_DISK_PERFORMANCE 采样每个 \\.\PhysicalDriveN 的读写字节数/次数（DISK_PERFORMANCE），供 iostat 与 sar 共享。
- iostat:新增 `-d/--device` 设备报表，列布局对齐 sysstat iostat -d（Device/tps/kB_read/s/kB_wrtn/s/kB_dscd/s/kB_read/kB_wrtn/kB_dscd）；首帧为开机以来累计（uptime 换算区间），后续帧为区间增量；Windows 无 discard 计数器，kB_dscd 恒 0（声明差异）；-d 模式只打印设备报表。
- sar:新增 `-d/--device` 带时间前缀的设备行（DEV/tps/rkB/s/wkB/s/kB_read/kB_wrtn），采样源与 iostat 共享；-f 历史日志仍不支持。
- nslookup:新增 SRV 查询（DnsQuery_W DNS_TYPE_SRV），输出 nslookup 同款 service location 布局（priority/weight/port/svr hostname），实测字段值与 Windows nslookup 一致（_xmpp-server._tcp.jabber.org → 30/30/5269/scarlet.jabber.org）。

## 0.5.6 — zip 追加更新与百分比、dd EBCDIC 转换(2026-11-07)

- zip:重写为 GNU info-zip 的更新语义——对已存在归档：未提名的条目原样保留（压缩方法/权限/DOS 时间戳），同名条目以 `updating:` 替换、新条目以 `adding:` 追加；条目行带 GNU 同款 `(deflated NN%)`/`(stored 0%)` 百分比（写完后重开归档统计，小文件膨胀的负百分比照打）；写入经临时文件原子重建，失败不残留半成品归档。新增 `-u/--update`（源文件比归档副本新才替换，DOS 2 秒时间戳粒度）、`-j/--junk-paths`（只保留文件名）、`-0/--store`（全 Stored）、`-9`（最高 deflate 级）；新条目写入源文件本地时区修改时间（timefmt）。9 场景 E2E（Python zipfile 校验）全过。
- dd:实现 `conv=ascii/ebcdic/ibm`——三张 256 字节表逐字节取自 GNU dd 3.12 实测（all256 探针），ascii 表证实为 ebcdic 表的逆（双射），IBM 变体在 GNU 文档的 5 个位置（5e/7e/cb/d5/e5）不同；`conv=ebcdic,ascii` 冲突报 GNU 同款 "cannot combine any two of {ascii,ebcdic,ibm}"；全值与随机数据 7 组对照与 GNU 逐字节一致（含 conv=ebcdic,ucase 组合）；表内建单元测试（字母映射/逆映射/IBM 差异位）。

## 0.5.5 — grep 二进制文件模式、mv 提示流(2026-11-07)

- grep:对齐 GNU 二进制文件模式——输入含 NUL（无 -a/-z）时按块切换：-c 按 NUL 分段计数（空段如空行不匹配 `. ` 等），匹配时输出一次 `Binary file <名> matches`（stdin 为 (standard input)；-h 也带名；-l/-L/-q/-c 例外），不再输出原始行；上下文/-o/-n 在二进制模式下同样折叠为通知行。判定在 NUL 所在读取块生效，与 GNU 的分块策略一致。新增 `-a/--text` 强制文本（NUL 原样透传），`-z/--null-data` 不视为二进制。difftest 以 nulbinary 形状新增 4 组用例，与 MSYS2 GNU 逐字节一致（48 pass / 0 fail）。
- mv:`-i` 覆盖提示改写 stderr（GNU 同款 `mv: overwrite 'X'? `），stdout 保持干净供脚本消费。
- 文档:uniq 兼容表纠偏——第二操作数 OUTPUT（0.5.2 已实现）从"不支持"清单移除。

## 0.5.4 — du 时间列与块缩放、timefmt 基建(2026-11-07)

- du:新增 `--time`/`--time=atime|access|use`/`--time=ctime|status`（裸 --time 为修改时间；ctime 经 NTFS ChangeTime 读取，与 MSYS 实测一致；非法取值报 GNU 同款 Valid arguments 错误）与 `--time-style=full-iso/long-iso/iso/+FORMAT`（strftime 子集：%,若含 %N 纳秒、%s 纪元秒、%F/%T 复合、%z/%:z 偏移，未知指令原样保留）；时间列插入 size 与 path 之间。
- du:新增 `--files0-from=FILE`（NUL 分隔操作数清单，`-` 读 stdin；与位置操作数并用报 GNU 同款 "extra operand / file operands cannot be combined" 两段式错误；清单内空项按行号报 invalid zero-length file name 并以退出码 1 收尾）；`-k`/`-m`/`--block-size=SIZE`（K/KB/M/GB... 后缀按 1024/1000 进制，三个选择器最后一个生效，clap value_source 门控命令行真实位置）。
- 基建:ruxcmd-core 新增 `timefmt` 模块——本地时区转换（FileTimeToSystemTime + SystemTimeToTzSpecificLocalTime + GetTimeZoneInformation）与 strftime 子集格式化，du --time 与 diff -u 头行共用；diff 的内嵌 timestamp 模块重构到 core（diff 移除 windows 直接依赖）。du --time 用例与 MSYS2 GNU 逐字节一致，纳入 difftest（46 pass / 0 fail）。

## 0.5.3 — cp 硬链接与备份、diff 递归与时间戳(2026-11-07)

- cp:新增 `-l/--link` 硬链接（std hard_link/CreateHardLinkW）：目标存在报 GNU 同款 "cannot create hard link ...: File exists"、`-f` 先删再链、`-r` 递归硬链接树中每个文件、与 `-s` 组合报 "cannot make both hard and symbolic links"；新增 `-b/--backup` 与 `-S/--suffix`：备份在确认覆盖后进行，plain `-b` 为 GNU existing 模式（存在 `.~N~` 编号备份则继续编号，否则加 `~` 后缀），`--backup=numbered/existing/simple/none` 显式选择，`-S` 覆盖 simple 后缀；`-n` 与 `-b` 互斥报 GNU 同款错误，新目标不产生备份，递归复制中的条目同样备份。
- diff:实现 `-r/--recursive` 目录树比较：单次合并字母序遍历，仅一侧存在的条目输出 `Only in`，公共子目录（无 `-r`）输出 `Common subdirectories` 且不计入差异，`-r` 递归，类型不匹配输出 GNU 措辞的 File ... while file ...（stdout）并计为差异；每个差异对输出 `diff [flags] L R` 头行，flags 按命令行原样回显（`-ru`、`-B -i -r`、长选项均保留）。文件操作数与目录配对时按 GNU 与 `目录/同名文件` 比较（缺同名文件报 GNU 同款错误退出 2）。
- diff:`-u` 头行补齐 GNU 时间戳（本地时间 + 9 位纳秒 + UTC 偏移，经 FileTimeToSystemTime/SystemTimeToTzSpecificLocalTime，stdin 按读取时刻打戳）；hunk 头 count=1 时按 GNU 省略（`@@ -1 +2,3 @@`）。目录遍历与直接比较的全部 9 组场景与 MSYS2 GNU diffutils 3.x 逐字节一致（唯 argv[0] 前缀差异不可比）。
- ci(release):Release 工作流发布时从 CHANGELOG 提取对应版本节作为发布说明（--notes-file），替代只生成比较链接的 --generate-notes；v0.5.0-v0.5.2 已回填。

## 0.5.2 — 校验和二进制模式、uniq 输出文件、truncate 调整符(2026-11-07)

- md5sum/sha1sum/sha256sum/sha512sum:新增 `-b/--binary` 与 `-t/--text`。`-b` 按 GNU 二进制格式输出 `hash *name`（星号前有空格），`-t` 显式文本模式（双空格）；同一命令行两者都给出时最后一个生效（GNU）；`--tag` 与 `-t` 组合报错退出 1，`--tag -b` 允许；`-c` 下任一模式报 GNU 同款 "meaningless" 错误；与 `-z` 组合保持 NUL 结尾。`-b`/`-t` 输出与 MSYS2 coreutils 逐字节一致，纳入 difftest（20 个新用例）。
- uniq:新增第二操作数 OUTPUT——`uniq IN OUT` 将结果写入文件（创建/截断，GNU 语义），`-` 仍表示标准输入/输出。
- truncate:新增 `-o/--io-blocks`（SIZE 视为 4096 字节 IO 块数，Linux 典型 st_blksize；后缀先解析再乘块大小；必须与 -s 同用），并实现 GNU 全部调整符：`+` 增加到、`-` 减少、`<` 至多、`>` 至少、`/` 向下取整到 N 的倍数、`%` 向上取整到 N 的倍数（结果不为负，`%0`/`/0` 报 division by zero）。行为修正：原先 `+` 被误作"不小于"（GNU 是增加到）。`-r` 与 `-s` 同用时仅接受 `+N`/`-N` 相对调整，绝对值报 GNU 同款错误。
- cut:兼容表修正——`-n`（-b 不拆分多字节字符）此前已实现，文档标记更新。

## 0.5.1 — bc 进制转换与 scale 算术、cut/head 对齐(2026-11-07)

- bc:支持 `scale=N`（0..=64）小数精度——scale>0 时 `/`、`%`、`^` 负指数、`sqrt()` 产生小数（i128 定点，约 38 位有效数字）；十进制字面量；非任意精度（超出报 overflow）。
- bc:支持 `ibase`/`obase` 进制转换（2..=16）：ibase≥11 时 A-F（大小写均可）作数字位；进制分数输入转十进制（十六进制 0.8→0.5）；obase≠10 时整数与分数（按 scale 位）按 obase 输出；裸 ibase/obase 按当前 obase 打印；越界赋值报错退出 1。
- bc:define/if 等未实现关键字的提示不再显示为 lex error（改为 `bc: <关键字> is not supported in this build`，退出 0 继续执行，与函数调用提示一致）。
- cut:新增 `-n`（不拆分多字节 UTF-8 字符）与 `--complement`（反转选择集）。
- head:`-n` 与 `-c` 后出现的选项生效（移除互斥报错，对齐 GNU）。

## 0.5.0 — 文件批处理联合迭代与发布基线稳定(2026-11-07)

- 文件批处理联合迭代：xargs 改为 UTF-8 流式解析，支持引号/转义、-I/-r、完整标记替换、NUL 空参数与明确子状态处理；子命令参数不再被误作 xargs 选项，未启用替换时花括号保持字面值。
- xargs 与 find -exec + 共用含引用开销的 8000 UTF-16 单位预算；-n 不绕过长度限制，find 每个动作独立分批并继续汇总失败。满批即执行可能影响后续遍历；非法 UTF-8 和超长项明确报错。
- 新增真实 find→xargs→cp 字节管道、find -exec + 与逐文件 SHA256 场景，纳入 Verify 和 ZIP 解压验证；测试工具 stdin 显式使用 UTF-8，避免本机代码页破坏中文校验清单。详见 docs/file-batch-usage.md。
- 稳定发布基线：兼容表校验纳入 `build.ps1 -Task Verify`，检查本次构建的 Debug/Release 目录并在失败时停止；CI、Release 与本地发布共用该门禁。
- Release 与 CI 使用相同的依赖缓存策略，不缓存工作区命令产物；补齐 cut/diff/mktemp 选项清单及中文 diff 说明。
- 新增按版本号与提交定位的迭代状态页，保留历史轮次记录。

## 0.4.9 — sed 反向引用、diff 换行标记(2026-11-07)

- sed:BRE 与 ERE 模式的反向引用 `\1`-`\9` 支持（经 ruxcmd-core 翻译器 fancy-regex 路径，地址与 s 命令均适用）；无效反向引用（前向/越界/引用未闭合分组）启动报错 Invalid back reference 退出 2；非 UTF-8 数据按原始字节匹配不变。
- diff:字节级读行改造（read_until 保留行尾信息）；末行无换行时按 GNU 输出 \ No newline at end of file 标记（普通与 -u 均适用）；缺尾换行参与行相等比较（-b 例外折叠）；支持 `-` 作操作数读 stdin；`-r/--recursive` 声明但使用报错退出 2；-u 相同输入无输出。
- expr:BRE 反向引用已升级（fancy-regex 回溯引擎，嵌套分组编号正确）。

## 0.4.8 — bc scale、expr 反向引用、cut --complement、mktemp dry-run(2026-11-07)

- bc:支持 `scale=N`(0..=64)赋值——scale>0 时 `/` 输出按 scale 截断的小数(i128 定点长除法,~38 位有效数字)、`%` = a−(a/b)·b、`^` 负指数与 `sqrt()` 产生小数;支持十进制字面量(1.5、.5);非零值打印完整小数位(前导 0)。仍非任意精度:超出报 overflow。
- expr:BRE 反向引用 `\1`-`\9` 支持(fancy-regex 0.20,纯 Rust 回溯引擎);POSIX 分组 `\(...\)` 编号保持嵌套语义;非法反向引用(前向/越界/未闭合)报 Invalid back reference 退出 2,与 GNU 8.32 一致。
- cut:新增 `--complement` 反转选择集(按行序输出)。
- mktemp:新增 `-u/--dry-run`(仅打印路径不创建)与无值 `--tmpdir`(用 $TMPDIR,否则 %TEMP%)。

## 0.4.7 — column fill、grep fnmatch、dd conv 扩展(2026-11-07)

- column:默认 fill 模式与 util-linux 2.40.2 逐字节一致(100 组固定输入 × 5 种宽度全 MATCH)——整行为词条、空行忽略、TAB 制表位对齐、列优先填充，词条宽 ≥ 终端宽时逐行原样输出；宽度仅读 COLUMNS 环境变量（默认 80）；-t 表格模式行为不变。
- grep:`--include`/`--exclude` glob 支持 fnmatch 字符类（[abc]、[a-z]、[!abc]、[]x]、转义），翻译规则与 GNU grep 3.0 实测一致。
- dd:`conv=sync`（短读补 NUL 到 ibs，修正 records in 计数时机）、`conv=nocreat`、`conv=fullblock`/`iflag=fullblock`（读侧短读合并）；conv/iflag 非法值错误格式对齐 GNU。

## 0.4.6 — 脚本必备 GNU 对齐(2026-11-07)

- touch:`-r/--reference`(取参考文件时间)、`-t STAMP`([[CC]YY]MMDDhhmm[.ss],本地时间经 TzSpecificLocalTimeToSystemTime 转换,DST 正确)、`-d/--date` 子集(@epoch、YYYY-MM-DD[THH:MM[:SS]]);源优先级 -r>-d/-t>now,-t 与 -d/-r 组合报 GNU 同款错误(8.32 实测对齐)。
- head:`-n -K`/`-c -K` 负计数(输出除末尾 K 个记录/字节,GNU 语义,-0 表示全部);非法数字按 GNU 措辞退出 1。
- comm:接受 `-` 作为任一操作数(两个 `-` 报错退出 1);`--total` 总计行(计数为未抑制的完整计数,-z 模式行尾 NUL);-1/-2/-3 的 TAB 前缀压缩 8 组旗标组合与 GNU 逐字节一致。
- du:`--max-depth=N`(GNU 数值解析含 0x/八进制)、`-a/--all`(文件与目录同深度计)、`-x/--one-file-system`(按卷剪枝)、`--exclude=PATTERN`(可重复,组件级 glob);`-a×-s` 报错退出 1、`-s×--max-depth` warning 分支与 GNU 一致;输出路径分隔符统一为 `/`。34 个 apparent-size 场景与本机 GNU 8.32 逐一比对全 MATCH。
- cp:`-a/--archive`(= -pR)、`-u/--update`(源 mtime 严格更新或目标缺失才复制,相等跳过且先于 -n/-i/-f)、`-t DIR`、`-T`;四类 GNU 错误文案复刻(exit 1 + Try 行);-t 与 -T 互斥。
- find:布尔运算符 `-o/-or`、`-a/-and`、`!/-not` 与 `\( \)` 分组(! > -a > -o,顺序短路求值,隐式 -print 补全);`-newer FILE`、`-newermt/-newerat DATE`(日期子集,空串=今日 00:00);表达式语法错误措辞复刻 GNU;55 个 find 测试全绿。
- diff:普通格式按 GNU 合并相邻删除+添加为单条 c 命令并折叠区间(0a…/…d0 锚点特例),与 GNU diffutils 3.12 逐字节对照一致(1800 组随机模糊验证:退出码 100% 一致、补丁应用 100% 还原);重复行等长 LCS 对齐选择差异仍存(输出仍为最短 diff)。
- 修同步的旧行为锁定测试:seq 尾换行、cut 无分隔符透传、nl 终止末行、sed 保留缺失尾换行、md5sum/sha256sum 两空格、wc stdin 裸计数(verify-behavior.ps1 同步)。

## 0.4.5 — 发布溯源修正、安装包纳入源码树(2026-11-06)

- 修正 0.4.4 的发布溯源缺口：`v0.4.4` tag 指向的提交早于安装包工具链，Release 中的 ZIP 与 setup 来自不同构建。本版的 ZIP 与 setup 由同一个 tag 提交、同一次 CI 构建产出，`manifest.json` 的 `sourceCommit` 与 tag 提交一致且 `dirty=false`。
- 安装包纳入正式源码树：新增 `scripts/packaging/inno/`（`RuxCmd.iss`、`install-inno.ps1`、`toolchain.json`，固定 Inno Setup 7.1.1，接受 7.x、拒绝 5/6/8）与 `scripts/package-installer.ps1`；CI 与 Release 均构建并上传 `ruxcmd-<version>-x86_64-pc-windows-msvc-setup.exe` 及其 `.sha256`。
- 安装包行为：首次安装可选“仅当前用户 / 所有用户”并自选目录（默认 `%LOCALAPPDATA%\RuxCmd\bin` 或 `%ProgramFiles%\RuxCmd\bin`）；升级与同版本重装就地覆盖并沿用原目录；降级拒绝；卸载移除安装文件、`rux-*.cmd`、`share`、PATH 条目与卸载项。
- PATH 与 `rux-` 前缀：安装结束把安装目录追加到用户级或机器级 PATH（卸载时精确移除该条目）；`C:\Windows\System32` 与 PowerShell 别名会抢先裸名，因此冲突名请使用 `rux-find`、`rux-cat`、`rux-ls` 等 shim（本套件实际生成 16 个），非冲突名可直接使用。PATH 变更只对新开进程生效，旧终端或 IDE 需重开。
- 安装包未签名，首次运行可能出现 SmartScreen 提示；可用 `Get-FileHash` 对照同名 `.sha256` 校验 ZIP 与 setup。
- 命令行为修正（0.4.4 tag 之后合入）：grep `-c` 对齐 GNU（按输入逐个输出 `name:count`，含 0 计数、无总计，并遵循 `-h`/`-l`/`-L`/`-m 0`）；du 后序遍历全部子目录、总是追加 `-c` 总计并按目录身份去重；find 按命令行顺序求值（隐式 `-and` 短路），`-delete` 可与 `-print`/`-print0`/`-exec` 组合。
- 工程：CI 改用 Swatinem/rust-cache（key 覆盖 `Cargo.lock`、`rust-toolchain.toml`、`.cargo/config.toml` 与该 workflow），工作区 crate 产物不缓存，保证 142 个 release 二进制由当前运行产出。
- 文档记录 Inno 7 的卸载值名变更（`Inno Setup: App Path`）、许可横幅、16 个 shim 的真实数量，以及 CI 与本机安装/重装/改目录拒绝/卸载/PATH 精确恢复的验证结果。

## 0.4.4 — 语义收口、安装与打包基线、awk 流式化(2026-11-06)

- du：默认改为 GNU 的 1K 已分配块（GetCompressedFileSize），新增 `-b/--bytes`、`-c/--total`、`-h` 与 `--apparent-size`；硬链接每次调用只计一次。已知差异：MSYS GNU du 按 4K 簇估算，在分配粒度等于逻辑大小的文件系统上块数会不同（apparent 模式一致）。
- cp：默认覆盖已存在的可写目标对齐 GNU；`-n`/`-i` 以最后出现者为准、`-n` 恒压过 `-f`，覆盖只读目标必须带 `-f`，`-i` 提示写 stderr，递归单条失败不中断其余条目但整体退出 1；`-p` 保留只读属性与访问/修改时间（不可映射的 POSIX mode 位与 owner/group 除外）。
- mv：覆盖、不覆盖与 `-f` 的优先级对齐 GNU；覆盖只读目标先清属性，删除失败时回退。
- uptime `-p` 采用 GNU 的英文措辞；zip 从 PowerShell shim 改为 zip crate 的原生实现。
- find 新增 `-print0`、`-delete`（隐式 -depth）、`-size`、`-mtime`、`-type l`、`-exec`（`{} \;` 与 `{} +`）；未知谓词与非法 glob 报错退出 1。grep 新增 `--include`/`--exclude`/`--exclude-dir`、`-m/--max-count`、`-z/--null-data`、`-L/--files-without-match`，并修复第 max-count 条匹配后仍输出尾部上下文。
- 新增 `scripts/install.ps1`：先按 SHA256 校验归档，安装到用户目录，生成 `rux-` 前缀 shim，只修改用户 PATH；支持 `-Uninstall`/`-RemoveInstallDir`。新增 scoop 与 winget 清单源（`scripts/packaging/`）。
- 文档与兼容表收敛为单一事实源：命令/包计数、wc stdin 说明、各命令验证状态、awk split 注释等统一；新增 `scripts/compat-check.ps1`，在 CI 中校验兼容表列结构、双语行数、选项与 `--help` 的一致性，以及 README/开发文档/兼容表/脚本 README 引用的计数。
- 工程基线：clippy 以 `-D warnings` 全仓通过并纳入 CI；发布 EXE 数（142）与 `cargo metadata` 的 bin 目标逐一核对。
- awk 内存有界：主输入与 `getline < file` 由一次性预加载改为按记录流式读取，峰值工作集不随输入增长（266 MB 输入实测：主输入 372 MB → 7.4 MB，`getline < file` 626 MB → 7.4 MB）。NR/FNR 计数、按文件（含空文件）重置 FNR、主输入 getline 共享游标、管道与协程不改计数等语义保持不变；缺失输入文件改为轮到它时才报错，报错后继续处理后续文件并退出 1。
- difftest 扩展：为 cp、mv、ls、du、find、tar 新增 32 条隔离 fixture 用例，除 stdout/退出码外比对执行后的文件树快照（路径、大小、只读位）；tar 创建类改为解包后比对条目。`du` 分配块数与 `mv -v` 措辞仍以 `$KnownDifferences` 记录，未放宽全局断言。

## 0.4.3 — xxd 移植与新增选项、awk 协程与 FNR、logger 事件日志(2026-11-03)

- 新增 2 个命令（sha3sum、xxd），命令总数 140 → 142（145 个包）：sha3sum 计算 SHA-3 摘要（--bits 支持 224/256/384/512，默认 512，多文件与 stdin，输出格式对齐 GNU）；xxd 提供十六进制转储与逆向。
- xxd 补齐 GNU 转储选项 -l、-s（绝对、+N 相对、-N 从末尾、0x）、-g（0=不分组）、-p、-i、-e（小端）、-u（大写）、-b（二进制位）、-a（autoskip 折叠）、-n（覆盖 -i 变量名）；默认列宽按 GNU（16，-i 12，-p 30，-b 6，-e 分组 4），冲突组合按 GNU 报错。地址、十六进制、-a 折叠与 -n 命名输出已用本机 GNU xxd 逐字节对照 46 组全部一致。
- 修复 xxd -r：只解析地址后的十六进制主体，ASCII 列不再参与，支持地址空洞零填充、`*` 折叠行、`-` 分组符与 CRLF 输入。
- awk 新增 `print |& cmd`、`cmd |& getline` / `cmd |& getline var` 协程：同一命令复用同一个 cmd /C 子进程（双向管道），close() 同时关闭读写两端并返回退出码，读入返回 1/0/-1，失败写 ERRNO。
- awk 新增 `cmd | getline` 与 `cmd | getline var`：同一命令字符串复用同一进程，close("cmd") 返回退出码并在下次使用时重启管道。
- awk 修正 FNR：按输入文件重置（打开成功的空文件也会归零），NR 仍跨文件累计；主输入 getline 与主循环共享同一记录游标，读取成功时同时递增 NR 与 FNR 且可跨文件续读；管道、协程与 `getline < file` 不改 NR/FNR，返回 0 或 -1 时都不改目标变量与 $0/NF；裸 `getline` 语句此前不实际读取，现按 GNU 语义执行。上述行为用本机 gawk 5.4.0 对照 17 组全部一致。
- logger 改为写入 Windows 应用程序事件日志：RegisterEventSourceW 注册来源、ReportEventW 逐行上报（固定事件 ID 1），-p 优先级映射 Error/Warning/Information；打开或上报失败、以及非 Windows 主机回退到 stderr 并打印原因，消息不会被静默丢弃。
- top 补 3 个集成测试（--version、单帧输出、进程表 20 行上限），并移除从未被使用的内存占用百分比返回值（输出不变）。
- 修复 chmod -R：递归遍历遇到 junction/符号链接按 GNU 语义忽略（不递归、不改属性）；此前会对条目本身应用模式并经 fs::metadata 跟随其目标，目标不可解析（如悬空 junction）时整个递归以 os error 3 中止退出 1。
- 修复 rm：删除前先用 ruxcmd-core 的 clear_readonly 清除只读属性（同 cp/unzip 的既有做法）——std 的 remove_file/remove_dir 不清只读位，`rm <只读文件>` 与 `chmod -R 444` 后 `rm -r` 的经典组合此前都会以 os error 5 中止；符号链接/junction 跳过清理以免波及目标。
- 文档修正：兼容性表把 iostat、mpstat、sar、w、pgrep、pkill、top 的验证状态改为行为测试；README 示例与 tag 引用同步到 0.4.3。
- 已知限制：awk 输入改为预加载（全量驻留内存），缺失输入文件在首条记录处理前即报错，BEGIN 阶段的 getline 不读主输入，ENDFILE 伪规则未实现；xxd 仍未实现 -C/-t 的 C 头定制、-o、-d、-E、-R 与 postscript，-s 不接受 `16k` 之类后缀；logger 在来源未注册消息 DLL 时无法显示消息正文。

## 0.4.2 — tree/envsubst/logger、awk getline(2026-10-31)

- awk getline：从文件读取行（getline < file、getline var < file），支持 while ((getline ...) > 0) 循环模式；close(file) 重置读取位置。
- 新增 3 个命令（tree/envsubst/logger），命令总数 137 → 140（143 个包）：tree（目录树，-a/-L/--charset=ascii）、envsubst（$VAR/${VAR} 环境变量替换，SHELL-FORMAT 过滤）、logger（标签消息输出到 stderr）。

## 0.4.1 — awk while/do-while、sed -f、dd conv 扩展(2026-10-31)

- awk：while 循环、do-while 循环、相邻值字符串拼接（`print "a" "b"` → `ab`，优先级紧于比较、松于加法）。
- sed：-f FILE 从文件读脚本。
- dd：conv=sync/noerror/ucase/lcase。
- 兼容性表双语同步；awk "仍不支持"列表缩减为 getline、协程 (|&)。

## 0.4.0 — 行为收口、命令扩展与 awk/sed 深化(2026-10-31)

### Round 24 awk 用户函数/重定向与 sed ERE(2026-10-31)

- awk 用户函数:function name(params) { body }、return 带值、递归(深度上限 512)、动态局部参数(调用后恢复);输出重定向:print/printf > 文件、>> 文件、| 命令(经 cmd /C)、/dev/stdout、/dev/stderr、close() 内建(GNU 语义:同一目标打开后持续写入)。
- sed -E/-r/--regexp-extended:切换 ERE 方案(共享转换器加开关);ERE 直传 Rust 正则语法(未转义 + ? {m,n} | ( ));反向引用在两种方言中均报错。
- 修复:expr_end 将函数调用括号误判为相邻值拼接;print 多参数在括号参数后丢失;statement_end 缺 Return 臂导致 if 内 return 值丢失;参数收集重写为显式深度扫描解决包装/无包装逗号深度混淆。

### Round 23 awk 数组与控制流(方向 3 收尾,2026-10-31)

- awk 支持关联数组:元素读写、delete arr[k] 与 delete arr、`k in arr`、for-in(键排序输出)、split 入数组(含默认 FS);三段式 for 循环与 i++/i-- 后缀;复合赋值 += -= *= /=(标量与数组元素)。
- 参数收集重写为显式深度扫描,修正三处历史缺陷:函数调用括号被当作相邻值拼接截断、print 的多参数在括号参数后丢失、包装式调用与无包装列表的逗号深度混淆。
- 已知差异更新:awk 仍不支持用户函数、重定向、相邻值字符串拼接(双语兼容性表同步)。

### Round 22 系统测试收尾与 dd(2026-10-31)

- 补齐 R17 遗留的四个系统命令行为测试：iostat（百分比范围/多采样）、mpstat（all 行/Average 汇总）、sar（时间戳报告/逐行百分比限定）、w（本地化启动头部）——至此仅冒烟清单清零，全部 137 个命令均有行为验证。
- 新增 dd（核心子集：if/of/bs/ibs/obs/count/skip/seek，GNU 尺寸后缀 c/w/b/K/KB/M/G；conv=notrunc，其余拒绝；records/copy 统计与 GNU 格式一致，实测向量对齐）；命令总数 136 → 137（140 个包）。
- 兼容性表双语与 README 计数同步；"仅冒烟"状态自此不复存在。

### Round 21 awk 解释器升级(方向 3 第二片,2026-10-31)

- awk 模式升级为 ERE(regex crate,编译期报错);求值器改为可变求值并新增内建函数:length(含裸形式)、substr(gawk 裁剪语义)、index、sprintf、toupper、tolower、sub/gsub(& 写回变量或 $0,字段重切分);printf 语句复用 printf crate 的完整 GNU 格式化器(crate 拆分为 lib+bin 共享)。
- 修复升级过程中暴露的三处执行缺陷:expr_end 将函数调用括号误判为相邻值拼接、sub/gsub 裸语句被跳过、Regex 字面量参数在求值中丢失。
- 已知差异更新:awk 仍不支持数组与 split、用户函数、重定向、相邻值拼接(双语兼容性表同步)。

### Round 20 差分收口与最后两个命令(2026-10-30)

- 新增 chgrp(LookupAccountNameW + SetNamedSecurityInfoW,复用 chown --group 语义,带 -R/-v/-f)与 b2sum(BLAKE2b,sha1sum 家族的 --tag/校验规则,-l 支持 8-512 位);命令总数 134 → 136(139 个包)。
- b2sum 引入 blake2 依赖;摘要与 GNU b2sum 实测一致(MSYS 对 stdin 的二进制标记差异沿用既有已知差异类)。
- 差分矩阵扩至 770 用例(echo -e 全集/printf 宽度精度复用/cmp fixture/factor/expand 列表/base32/sum/tsort/expr/sed 正则),并借差分修复三处对齐:sum -s 改为逐块 16 位一补数(此前整体折叠,实测向量 60108/65025/64515 全对齐)、base32 -w 0 不输出尾换行且 -d 拒绝非字母表数字、tsort 成环时向 stderr 报环成员并向 stdout 输出(与 GNU 一致,退出 1)。

### Round 19 sed 正则(方向 3 第一片,2026-10-30)

- sed 的地址与 s 命令升级为 POSIX BRE(含 GNU 扩展 \+、\?、\{m,n\}):替换端支持 & 与 \1-\9 分组引用、\n/\t/\r、g/N/p/i 标志;BRE 反向引用明确报错(记录为差异)。
- BRE 转换器提升为 ruxcmd-core 共享模块(此前在 expr 内部),expr 改为复用并锚定;regex 依赖移入 core。字节安全保持:非 UTF-8 数据按原始字节匹配与透传。
- 新增 15 个正则行为测试并用 GNU sed 做抽样差分(分组、&、g/N/p/i、区间、锚定地址、转义分隔符);sed 行为测试总数 50。
- 兼容性表双语 sed 行改写。

### Round 18 命令补齐(9 个新命令,2026-10-29)

- 新增 9 个命令,命令总数 125 → 134(137 个包):nproc、printenv、truncate、base32、sum、tsort、pathchk、hostid、expr。
- 全部参照本机 GNU coreutils 8.32 实测语义实现并附行为测试:expr 支持 i64 四则/比较/|&/锚定 BRE 匹配/substr/index/length 与 GNU 退出码(BRE 反向引用除外);sum 实现 BSD 与 SysV 两种算法(实测向量 36979/542);base32 按 RFC 4648 含 GNU 换行语义;truncate 支持 +/- 与 1024/1000 进制后缀;tsort 按 GNU 措辞报环与奇数 token;printenv 支持 -0 与任一缺失退出 1;pathchk 检查组件/路径长度与便携字符集;hostid 输出机器名散列。
- expr 引入 regex 依赖(BRE 转换);其余命令零新增依赖;冒烟清单 134 项,双语兼容性表与 README 计数同步。
- 明确不做并记录:chgrp(复用 chown 组逻辑,单独一轮)、dd、b2sum(需 BLAKE2 依赖)。

### Round 17 质量收口（行为测试覆盖 + P2 清偿，2026-10-29）

- 为 27 个"仅冒烟"命令补齐行为测试：clear/cmp/df/expand/factor/free/hexdump/kill/mkdir/mkfifo/readlink/realpath/reset/rev/seq/shred/strings/time/uname/who/whoami/zcat/printf/sleep/echo/which/whereis；iostat、mpstat、sar、w 仍为仅冒烟并在兼容性表声明。
- cmp 对齐 GNU：differ 消息改走 stdout（char N、line M），退出码 0/1/2，EOF 消息带引号与字节/行上下文（末字节为换行时省略 in），-l 八进制清单，单操作数与 stdin 比较，-l/-s 互斥拒绝；修复行号误用字节位置与打开失败退出码。
- printf 全量重写：宽度/精度/标志（- 0 + 空格 #）、d/i/u/o/x/X（base-0 解析、%u 回绕）、f/e/E/g/G（指数两位带符号、%g 去尾零）、%b（\c 截断）、%q、跨参数格式复用、无转换指令多余参数警告、未知指令报错退出 1、\a\b\e\f\v\'\? 转义与 coreutils 八位八进制规则；缺参 %f 输出 0.000000（GNU 一致）。
- echo 改为手工前导选项扫描（弃用 clap）：未知选项簇按操作数输出（`echo -x`、`echo --`），-e 补齐 \a\b\c（截断且无换行）\e\f\v\0NNN\xHH 全集。
- sleep 支持多操作数求和与小写 s/m/h/d 后缀；拒绝大写后缀与负数（GNU 语义），移除非 GNU 的 -v。
- which 改用 PATHEXT 探测（精确名优先、标准扩展后接自定义项、大小写不敏感去重），输出改为 PATH 书写形式不解析符号链接。
- whereis 移除硬编码 D:\develop\rust-tools 搜索路径，输出对齐 GNU（`cmd: path...`/裸 `cmd:`），新增 -b/-m/-s 与命中退出码。
- 其他修复：expand 字节安全化（CRLF/非 UTF-8/未终止末行透传）与 GNU tab 诊断（0 尺寸、升序）；factor 0 输出 `0:`；rev 按 util-linux 字符语义反转并对非法 UTF-8 字节回退；strings 对齐 binutils（TAB 可打印、-t 偏移 7 宽空格填充、8 位模式 raw 输出、-f 按书写路径）；shred 失败传播退出码 1；seq 接受选项后的负数操作数（`seq -w -3 0`）。
- 兼容性表双语逐条更新（验证状态与差异说明）；维持 125 个命令。

## 0.3.2 — Windows 文件属性与 ps 结构收敛（2026-10-25）

- 收敛 ps 结构：将仅供 ps 使用的 ps-core 合入 ps-bin，保留 ps/pgrep/pkill 共用的 ps-sys；以静态列描述表及四组格式化函数替代 40 个列类型和动态工厂，清理未使用的过滤/采样框架及内部字段。42 个列名/别名、格式、排序和树形输出保持原行为；当前 128 个包生成 125 个命令。

- 全部 125 个命令在普通编译时嵌入 Windows 版本资源：功能说明、产品/文件版本、发布者、版权、内部名称及原始文件名；套件版本集中管理，ps/vdir 身份分别正确，补齐缺失包描述。新增仅构建时使用的 ruxcmd-build，当前 128 个包仍生成 125 个命令。
- Verify 与打包新增原生版本属性门禁，ZIP 解压后再次验证并在 manifest 记录版本字段；新增真实 RC 特殊字符/空格路径/缓存刷新回归及缺失/过期/错误身份拒绝测试。不生成自签证书或修改系统信任。

## 0.3.1 — 桌面交互测试改为手动执行（2026-10-25）

- 将 open 的桌面交互测试统一改为显式手动执行，避免常规测试与发布验证启动真实窗口、因临时目录删除触发资源管理器“位置不可用”弹窗。

## 0.3.0 — 命令扩展、NUL 模式与流式处理（2026-10-25）

- 修复 top 行为测试遗漏系统态 CPU、在高内核负载主机上误报的问题；断言检查各列范围与百分比总和，并以失败样本锁定回归。
- Round 16 为 15 个已有命令增加 NUL 模式：sort/uniq/cut/paste/comm/shuf/head/tail 的 -z/--zero-terminated，basename/dirname/md5sum/sha1sum/sha256sum/sha512sum/cksum 的 -z/--zero。仍为 125 个命令，无新增依赖包版本。
- ruxcmd-core 的 ByteLines 增加可选分隔符，默认 LF/CRLF 规则保留；NUL 模式原样保留记录内 CR/LF 和非法 UTF-8。head/tail 不补末记录终止符；tail follow 在收到 NUL 前即可输出部分追加内容，并显式刷新初始输出。
- 同步修复：sort 不再将不同非法字节经有损字符串混同；sort/uniq 字段按 GNU 的 space/TAB/LF 分界（CR 保留）；uniq -f 不归一化剩余空白；comm 隐藏列后压缩 TAB；paste 解码分隔符转义、重复 - 共享 stdin，串行空输入仍输出终止符；tail 多文件标题增加 LF 间隔，-v 作用于 stdin。
- 校验和 NUL 输出不转义文件名，四种摘要拒绝 -z -c（exit 1）；md5sum/sha256sum 同步 Round 15 的 stdin 清单、精确文件名/GNU 转义/tag、FAILED 输出和读取错误传播修复。
- GNU 差分增加专用 NUL/未终止/NUL 二进制/空记录形态，保持旧矩阵形态不变；摘要 tag-zero 及四种摘要清单实际比较。GNU 具体选项能力探测先要求 --help 成功，旧 cksum 8.32 不支持 --zero 时只跳过该用例；不将进程初始化失败当作不支持选项。

- Round 15 新增 14 个命令：rmdir、link、unlink、mktemp、install、sha1sum、sha512sum、cksum、users、logname、nohup、watch、traceroute、vdir；当前 128 个包生成 125 个命令。ls 增加 -h，vdir 复用 ls 库并默认启用长格式。
- 新命令补齐行为测试、125 项冒烟清单、GNU 差分矩阵、双语兼容性说明及开发文档；差分测试为修改文件的命令创建两份隔离 fixture，比较 stdout、退出码及文件内容/目录状态。SHA 检查模式实际纳入差分，MSYS 生成格式、utmp 和长列表格式差异单列豁免。
- 收尾修复：install 单操作数误报成功、缺失 -D、目标链接别名覆盖；mktemp 改用 BCryptGenRandom，并补 -t、Windows 前缀/根路径与后缀校验；SHA 清单 stdin、精确文件名/GNU 转义/BSD tag、失败输出流及读取错误传播；cksum 隐式 stdin 不再输出文件名；nohup 使用 DETACHED_PROCESS、保留重定向流并明确警告 Job 脱离限制；traceroute 不再因连续三跳静默提前终止。
- Round 15 经维护者确认将 NUL 分隔的 -z 系列交给后续 Round 16，现由上述 Round 16 实现；仍不声明完整 GNU coreutils 覆盖，也不包含 winget 上架。

- 新增 GNU 差分测试框架 scripts/difftest.ps1:对 cat/head/tail/sort/uniq/tr/cut/paste/fold/wc/nl/grep/sed/od/seq/echo/printf 等 30+ 命令的 87 个用例矩阵,生成确定性随机输入(ASCII/CRLF/非 UTF-8/空/无尾换行/长行),与 Git 自带 GNU 工具逐字节比对 stdout 与退出码;支持种子复现、单命令筛选、已知差异豁免表与缺失工具自动跳过。
- 差分测试首轮发现并修复 5 个 GNU 对齐缺陷:seq 缺结尾换行;cut 无分隔符行未按 GNU 透传;nl 未给无尾换行输入补终止换行;sed 未保留缺失尾换行(纠正 0.2.0 前的"恒补 \n"错误假设);md5sum/sha256sum 文本模式改用 GNU 两空格分隔。MSYS 二进制模式校验和输出差异登记为已知差异。
- 更新 wc/sed/nl/cut/md5sum 兼容性表条目与相关测试锁定。

- 新增 ruxcmd-core 共享 crate(字节安全读行/路径净化/CPU 采样/只读清除),which/readlink/realpath、iostat/mpstat/sar/top/vmstat、grep/cut/sort、cp/unzip 的重复实现收敛(净删约 500 行);dirname/basename/head/tail/sed/fold 因语义差异保留本地实现(已记录)。
- 流式化:curl/wget 下载与 base64 编解码改为流式(300MB 下载内存峰值 342MB→11.5MB);nl/od/hexdump/strings/iconv 逐行/分块处理(1550 次随机差分验证与旧实现输出一致)。

## 0.2.0 — 缺陷修复与行为验证轮（2026-10-25）

- 完成第 12 轮 P1 缺陷修复(批次 A1-I1,约 45 个命令):进程工具原生化(pkill/pgrep/kill 弃用 tasklist/wmic/taskkill,复用 ps-sys;w/who 改 WTSEnumerateSessions);真实数据源(iostat/mpstat/sar/time/top/vmstat 的 GetSystemTimes、ps 的存活期 %CPU);文本工具字节安全化(grep/cut/sort/head/tail/sed/fold 的非 UTF-8 透传);sed 地址与 p/d/q 命令;awk 条件求值重写;网络工具语义修正(curl body-only/-d POST/-L/-f、wget 退出码 8、ping -t 持续语义);netstat -o PID、xargs -0 与分批、find GNU maxdepth 与单横线选项;chmod 符号模式、test POSIX 子集、env 命令执行;md5sum/sha256sum --tag/--status、od 全规格、iconv 严格 -f、numfmt 分隔符;tar -C/-O/--exclude、patch 多文件按计数解析等。
- 完成第 11 轮 P0 缺陷修复(48 任务,覆盖审查报告全部 50 项 P0):每个修复附行为回归测试,涉及命令的验证状态由"仅冒烟"升级为"冒烟 + 行为测试"。
  - 安全:tar/unzip 解包拒绝路径穿越条目(退出码 2);zip 参数经 PowerShell 单引号转义防注入;sync 防自递归并传播退出码。
  - 数据正确性:cat 字节透明化;base64 解码重写;touch 经 SetFileTime 真实更新时间戳;echo 默认不解释转义;printf 实现格式串转义;bc 求值器重写。
  - 进程控制:nice 改用优先级类并透传退出码;timeout 轮询子进程、超时返回 124 并实现 -k。
  - 伪造数据清除:nslookup 经 DnsQuery_W 真实查询 MX/TXT/CNAME;id/groups 取自进程令牌;ps %MEM 用真实总内存;chown --group 正确设置组;tty 改用 IsTerminal;vmstat 逐帧采样。
  - 输出与路径语义:which/readlink/realpath/dirname/basename 输出净化;ls 着色下长格式列不丢失;stat -c 对齐 GNU;sort 实现 -k/-t;diff 退出码与行号;uniq/tac/nl/wc/tee/tail/split/csplit/column/pr/shuf/du/grep/file 语义修复。
  - 附加:df/du/free/pr/whoami/sort 的 -h 与 help 冲突(六命令 debug 构建启动即 panic)修复;test 的 clap 参数名冲突修复。
- 完成全部 111 个命令的源码级代码审查(报告 docs/command-review-2026-10-07.md):50 个命令存在 P0 级缺陷,报告给出逐命令的功能/移植完整性/技术评估与 P0-P2 分级。
- 制定第 11 轮 P0 缺陷修复设计与计划(specs/2026-10-07-p0-remediation-design.md、plans/2026-10-07-p0-remediation.md):安全(zip slip/命令注入/自递归)、数据损坏、panic、伪造数据清除四大类,48 个任务。
- 清理提交进仓库的手工测试杂物(29 个 crate 根目录的 test_*/checksum/fixture 文件与 ls 的 .codegraph/reasonix.toml),.codegraph 加入 .gitignore。
- 新增全仓库 MIT 许可证（LICENSE）、贡献者行为准则（CODE_OF_CONDUCT.md）与安全策略（SECURITY.md）。
- 根 Cargo.toml 增加 `[workspace.package]`，113 个 crate 统一声明 license/repository 元数据。
- 贡献规范、开发说明、命令兼容性表及脚本使用说明提供中英双语版本，中文版使用 `-zh.md` 后缀；两份 README 更新徽章、文档链接与许可证章节。
- 清理迁移遗留的根目录构建产物（游离 `ls/` 目录、`build-output.log`、`rust.html`）。
- 用 PowerShell 构建入口替代 build-all.bat，支持任务、单包、Debug/Release、离线、并行数及只读预览。
- 增加本地与 GitHub 发布入口，复用清单、校验和及解压验证，拒绝冲突 tag 和覆盖已有 Release。
- CI 与 Release workflow 复用统一入口，补充入口失败路径测试及中英文使用说明。

## 0.1.0 — 基础设施基线

- 将 111 个 Windows 命令归入根 Cargo workspace，固定工具链并统一依赖锁定。
- 增加代表性行为测试及每个命令的发布冒烟策略。
- 增加带源码信息、PE 依赖记录、SHA-256 及解压验证的 ZIP 打包流程。
- 增加 Windows CI、手动发行 artifact workflow 及贡献文档。
- 修复 cp/mv 源文件参数声明导致的 debug 启动断言，以及 grep 普通模式未匹配时的退出码。
- 将 csplit 的溢出边界检查改为 checked_add，消除 Clippy 阻断。

此版本建立发布基线；不代表所有命令已经完整兼容 GNU/POSIX 行为。
