# 跟随上游：`tw93/mole`

本项目是 [tw93/mole](https://github.com/tw93/mole) 的 **Rust + egui 原生重写版**（macOS）。
上游用 Shell + Go(Bubble Tea) 实现，这里用纯原生二进制实现同一套能力，界面换成桌面 GUI。

为了不跟丢上游，仓库里做了三层机制：

| 机制 | 位置 | 作用 |
|---|---|---|
| 版本锚点 | `src/platform/upstream.rs` 的 `SYNCED_UPSTREAM` | 声明当前代码对齐到上游哪个 release |
| 在线检查 | 同上 `check_latest()` | 启动时查 GitHub 最新 release，落后则侧边栏亮黄点 |
| 同步脚本 | `tools/sync-upstream.sh` | 拉取上游、列出新版本变更、给出对照清单 |

侧边栏底部会显示：`● 上游 V1.77.0 已对齐`（绿）/ `● 上游 1.80.0 可更新`（黄）。
点这一行会打开对应 release 页面，悬停可看 changelog 摘要。

---

## 当前对齐状态

- 对齐的上游版本：**V1.77.0**（2026-12-12）
- 已移植模块：clean / uninstall / analyze / optimize / status

## 变更审阅记录

`origin/main` 在 V1.77.0 之后还有若干未发版提交，已逐条审阅（`./tools/sync-upstream.sh` 可复现）：

| 上游提交 | 内容 | 对本项目的结论 |
|---|---|---|
| `#2413` `#2393` `bin/uninstall.sh` | 修复应用路径含管道符/换行时被截断 | **不适用** — 本版走 Rust `fs` + `plist` 直接读，不经过 shell 文本解析 |
| `#2392` `#2398` `#2406` `cmd/analyze/*` | overview 快照跨进程缓存与文件锁 | **不适用** — `disk_analyzer` 是单进程单次扫描，没有跨进程缓存层 |
| `#2397` `cmd/status/metrics_network*` | macOS 上按接口取网络采样时间 | **已等效** — `Sampler` 用两次采样的真实 `Instant::elapsed()` 算聚合速率，不存在固定间隔假设 |
| `#2402` `lib/clean/dev.sh` | 孤立模拟器运行时检测要把 Xcode Previews 设备集算进去 | **待跟进** — 本版只执行 `simctl delete unavailable`（由 simctl 自身判定），从不删 runtime，因此没有误删风险；但「孤立 runtime 审查」这个能力本版缺失，单个 runtime 常有数 GB |
| `#2400` `lib/core/history.sh` | 删除日志只读尾部 | **不适用** — 本版操作日志是追加写，尚无查看界面（见「未移植能力」的 `mo history`） |
| `#2407` `lib/core/base.sh` | ICON_* 字节改用 ASCII 八进制转义 | **不适用** — TUI 图标渲染问题，GUI 用矢量绘制 |
| `lib/clean/user.sh` 缓存路径 | 上游 `safe_clean` 有 203 条 `~/Library/...` 目标 | **部分已并入规则** — 已被 `~/Library/Caches` / `Logs` 等顶层条目覆盖的无需重复；新增 9 条独立路径到 `rules.json`（Siri 建议、身份缓存、信息预览、输入法、设备固件、旧邮件附件、用户诊断报告等） |

## 规则层（只换 JSON，不重编译）

清理目标与维护命令放在 `rules.json`，运行时读取。**上游新增清理路径这类变更，
改 JSON 即可，不用动 Rust、不用重装 app。** 详见 README「跟随上游」一节和
`./tools/update-rules.sh --help` 的用法注释。

规则支持的字段（应对不同的清理语义）：

| 字段 | 作用 | 典型用例 |
|---|---|---|
| `kind: dir_contents` | 清空目录内部，保留目录 | 各类缓存目录 |
| `kind: path` | 删除路径本身 | QuickLook 缩略图数据库文件 |
| `kind: glob` | 只删匹配通配符的子项 | `~/Library/Suggestions/*` |
| `min_age_days` | 只删超过 N 天未修改的项 | 旧邮件附件：只删 30 天前的副本 |
| `min_size_mb` | 小于门槛自动取消勾选 | 设备固件缓存：低于 100MB 不值得清 |
| `keep_dir` | 子项是目录时只清空内部 | 邮件附件、输入法缓存：保留目录骨架 |

判断一条上游变更要写代码还是改规则：`./tools/update-rules.sh` 会列出上游有、
本地规则没有的清理候选路径，以及上游 48 个 `opt_*` 维护动作的覆盖情况。
路径清单类 → 改 `rules.json`；遍历/删除算法类（如 `#2402` 的运行时审查）→ 改 Rust。

## 模块映射表

改代码时按这张表找位置：

| 上游（Shell / Go） | 本仓库（Rust） | 说明 |
|---|---|---|
| `bin/clean.sh`, `lib/clean/*` | `src/core/cleaner.rs` + `src/ui/clean_view.rs` | 缓存/日志/开发者产物扫描与清理 |
| `bin/uninstall.sh`, `lib/uninstall/*` | `src/core/uninstaller.rs` + `src/ui/uninstall_view.rs` | Info.plist 解析、Bundle ID 残余匹配 |
| `bin/analyze.sh`, `cmd/analyze` | `src/core/disk_analyzer.rs` + `src/ui/disk_view.rs` | 目录下钻与体积汇总 |
| `bin/optimize.sh`, `lib/optimize/*` | `src/core/optimizer.rs` + `src/ui/optimize_view.rs` | DNS / LaunchServices / 字体 / Spotlight |
| `bin/status.sh`, `cmd/status` | `src/platform/sys_info.rs` + `src/ui/dashboard.rs` | CPU / 内存 / 磁盘 / 网络 / 进程 |
| `lib/check.sh`, 路径守卫 | `src/core/mod.rs`（`is_protected` / `is_deletable_child`） | 安全白名单 |
| 废纸篓逻辑 | `src/platform/trash.rs` | NSFileManager 移入废纸篓 / 永久删除 |
| `mo touchid`, sudo 提权 | `src/platform/macos_priv.rs` | `osascript ... with administrator privileges` |

## 未移植能力（上游有、本版还没有）

按上游优先级从高到低，欢迎按上面的映射表补：

| 上游命令 | 状态 | 备注 |
|---|---|---|
| `mo purge` | 未移植 | 清理 `node_modules` / `target` / `dist` 等项目产物，可作为「深度清理」的新分组 |
| `mo installer` | 未移植 | 查找并删除 `~/Downloads` 里的 dmg/pkg/iso/xip |
| `mo slim` | 未移植 | 移除通用二进制里的 Intel 代码（需 `lipo`，有破坏性，建议先只读扫描） |
| 孤立模拟器 runtime 审查 | 未移植 | 上游 `check_orphaned_simulator_runtimes`：`xcrun simctl runtime list -j` 找出没有设备引用的 runtime，需同时查默认设备集与 `~/Library/Developer/Xcode/UserData/Previews/Simulator Devices` 才不误判。只读列出 + 手动确认删除，单个常有 3–8 GB |
| `mo history` | 部分 | 操作日志已写入 `~/Library/Logs/mole-rs/operations.log`，尚未做查看界面 |
| `mo touchid` | 未移植 | 配置 sudo Touch ID，需要改 `/etc/pam.d/sudo` |
| `mo completion` | 不适用 | GUI 版没有 shell 补全 |
| `--json` / `--watch` | 不适用 | GUI 直接消费结构化数据 |

## 同步流程

```bash
# 1. 看上游现在到哪了
./tools/sync-upstream.sh --tags

# 2. 拉取上游并列出「当前对齐版本之后」的变更
./tools/sync-upstream.sh

# 3. 如果是「新增清理路径 / 维护命令」——只改规则，不用重编译
./tools/update-rules.sh              # 列出上游有、本地没有的路径
# 编辑 rules.json，加入需要的条目
./tools/update-rules.sh --validate
./tools/update-rules.sh --install    # 装成用户覆盖，重开 app 生效
mole --dump-rules                    # 确认生效的版本与来源

# 如果是「扫描/删除算法」变更——按映射表改 Rust
cargo build --release
./bundle.sh

# 4. 确认对齐后推进版本锚点
./tools/sync-upstream.sh --bump 1.80.0
./tools/update-rules.sh --bump 1.80.0
```

脚本会浅克隆上游到 `.upstream/mole`（已在 `.gitignore` 里），只取最近 300 个提交，不会污染主仓库。

## 判断「要不要跟」的经验

- **安全/正确性修复**（路径守卫、误删、权限）→ 必须跟，优先级最高
- **新增扫描目标**（新的缓存目录、新的浏览器）→ 跟，改动通常只有几行常量
- **TUI 交互改动** → 不跟，GUI 不适用
- **新增子命令** → 看是否需要：先补 `UPSTREAM.md` 的「未移植能力」表，再排期
