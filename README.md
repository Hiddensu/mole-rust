# Mole for Mac · Rust + egui 原生重制版

[tw93/mole](https://github.com/tw93/mole) 的 **Rust + egui** 桌面重写版。

上游是 Shell + Go(Bubble Tea) 的终端工具，这里用**纯原生二进制**实现同一套能力，
把 TUI 换成 macOS 桌面 GUI —— 没有 Electron、没有 WebView，启动即用。

```
清理缓存 · 深度卸载 · 磁盘分析 · 系统优化 · 实时监控
```

## 界面

| 概览监控 | 深度清理 |
|---|---|
| ![概览监控](docs/shot-dashboard.png) | ![深度清理](docs/shot-clean.png) |

| 应用卸载 | 空间分析 |
|---|---|
| ![应用卸载](docs/shot-uninstall.png) | ![空间分析](docs/shot-disk.png) |

![系统优化](docs/shot-optimize.png)

## 为什么是原生

| | 本版 | Electron 类工具 |
|---|---|---|
| 运行时 | 单一 ~7MB 可执行文件 | 100MB+ 运行时 |
| 常驻内存 | 约 113MB，其中 72MB 是 GPU 帧缓冲（IOSurface + IOAccelerator），应用自身堆约 40MB | 200MB+ |
| 冷启动 | < 0.3s | 1–3s |
| 依赖 | 无（系统字体、系统框架） | Chromium |

## 五个模块

**概览监控** — CPU / 内存 / 磁盘 / 网络实时采样（1.5s 一次，后台线程），
健康评分、存储卷占用、内存占用最高的进程（可一键结束）。

**深度清理** — 6 大类清理目标：用户缓存、日志与崩溃报告、开发者缓存
（Xcode / Homebrew / npm / pip / Cargo / Gradle …）、浏览器缓存、废纸篓与临时文件、
系统级缓存。扫描用 `jwalk` + `rayon` 并发，结果逐项回填，不阻塞界面。
默认**移入废纸篓**，也可切到永久删除。

**应用卸载** — 解析 `Info.plist` 拿 Bundle ID，在 12 个 macOS 标准目录里匹配
关联残余（应用数据 / 缓存 / 偏好 / 窗口状态 / 沙盒容器 / Group Containers /
WebKit / HTTPStorages / LaunchAgents / LaunchDaemons / Cookie / ByHost）。
支持「保留配置」，只清缓存不删偏好。

**空间分析** — 逐层下钻，每行用比例条显示占用，悬停可移入废纸篓或在 Finder 中定位。

**系统优化** — DNS 刷新、QuickLook 缩略图、LaunchServices 重建、字体缓存、
Spotlight 重建、失效模拟器清理，带执行日志。

## 构建与运行

```bash
cargo run                # 开发运行
./bundle.sh              # 打包成 dist/Mole.app
./bundle.sh universal    # Apple Silicon + Intel 通用二进制（需先 rustup target add x86_64-apple-darwin）
```

可以直接打开某一页（调试与截图用）：

```bash
./target/release/mole clean      # clean | uninstall | disk | optimize，省略则进概览
MOLE_PAGE=clean open dist/Mole.app
```

要求：macOS 12+、Rust 1.80+。首次运行请到
**系统设置 › 隐私与安全性 › 完全磁盘访问权限** 勾选 Mole，
否则 `~/Library/Safari`、`~/Library/Mail`、部分容器目录读不到，扫描结果会不完整。

## 架构

```
src/
├── main.rs                 # 窗口与入口
├── app.rs                  # 侧边导航、页面路由、主题/权限/采样调度
├── theme.rs                # 调色板、系统字体注入（SF Pro + 冬青黑体 + Menlo）
├── platform/
│   ├── macos_priv.rs       # 完全磁盘访问检测、osascript 提权、Finder 定位、结束进程
│   ├── trash.rs            # 移入废纸篓（NSFileManager）/ 永久删除 / 管理员删除脚本
│   ├── sys_info.rs         # sysinfo 采样器 + 静态硬件信息
│   └── upstream.rs         # 上游版本锚点与 release 检查
├── core/
│   ├── mod.rs              # 路径安全守卫、并发体积统计、人类可读格式化、操作日志
│   ├── rules.rs            # rules.json 加载与查找顺序（可热替换的规则层）
│   ├── cleaner.rs          # 按规则构建目标 + 后台扫描/清理（glob/年龄/体积门槛）
│   ├── uninstaller.rs      # .app 扫描、Info.plist、图标解码、残余匹配
│   ├── disk_analyzer.rs    # 单层并发汇总 + 流式回推
│   └── optimizer.rs        # 维护任务定义与执行（任务来自 rules.json）
rules.json                  # 清理目标 + 维护命令，改它即可跟上游，不必重编译
tools/
├── sync-upstream.sh        # 列出上游功能变更
└── update-rules.sh         # 比对/校验/安装/卸载规则文件
└── ui/
    ├── mod.rs              # 图标（纯矢量手绘）、卡片、按钮、进度条、Toast、确认弹窗
    ├── dashboard.rs  clean_view.rs  uninstall_view.rs  disk_view.rs  optimize_view.rs
```

线程模型：UI 线程只做渲染。扫描/删除/卸载全部在后台线程执行，
通过 `crossbeam-channel` 把进度与结果推回主线程。

## 安全设计

清理类工具的第一原则是「不误删」：

1. **硬编码白名单**（`core::is_protected`）—— `/System`、`/usr`、`/bin`、`/etc`、
   `/Library/Keychains`、`~/Library/Keychains`、`~/Documents` 等一律拒绝，`..` 直接判为不安全。
2. **父子关系校验**（`is_deletable_child`）—— 只允许删除已知根目录的子项，不允许删根本身。
3. **目录清空而非目录删除** —— 清缓存时逐个删子项，保留目录结构，中途失败也不会破坏骨架。
4. **废纸篓优先** —— 默认移入废纸篓，永久删除需要显式切换并在确认框里再提示一次。
5. **二次确认** —— 列出条目数、总大小、需要授权的项数。
6. **操作日志** —— 写入 `~/Library/Logs/mole-rs/operations.log`。

## 权限

- **完全磁盘访问**：启动时探测 `~/Library/Safari` 等受 TCC 保护的路径，未授权时顶部显示提示条，
  一键跳转系统设置；每 30 秒复查一次。
- **管理员权限**：绝不 `sudo` 重启整个 GUI。需要 root 的删除与维护命令合并成一条脚本，
  交给 `osascript -e 'do shell script "…" with administrator privileges'`，
  由系统弹出原生授权框（支持 Touch ID）。

## 跟随上游：只更新规则，不重编译

清理目标和维护命令都是**数据**，放在 [`rules.json`](rules.json) 里，运行时读取。
上游新增一个清理路径时，通常只改这一个文件就行——**二进制不用动，app 不用重装**。
扫描、残余匹配、路径安全守卫这些真逻辑仍在 Rust 代码里，不会因换规则而失效。

规则查找顺序（先命中先用）：

1. `$MOLE_RULES` 环境变量指向的文件
2. `~/.config/mole/rules.json` —— 用户覆盖，推荐改这里
3. `<Mole.app>/Contents/Resources/rules.json` —— 随包发布
4. 源码目录下的 `rules.json` —— 仅 `cargo run` 时命中
5. 编译时内置的那份 —— 兜底，保证任何情况下都能启动

```bash
./tools/update-rules.sh                 # 拉上游，列出「上游有、本地没有」的清理路径
./tools/update-rules.sh --validate      # 校验 rules.json 是否合法
./tools/update-rules.sh --install       # 装成用户覆盖，重开 app 即生效
./tools/update-rules.sh --uninstall     # 删掉覆盖，回到随包规则
./tools/update-rules.sh --bump 1.78.0   # 确认对齐后推进版本标记
mole --dump-rules                       # 打印当前生效的规则版本与来源
```

侧边栏底部会显示 `v0.1.0 · 规则 1.77.0`，用了覆盖文件时追加 `· 已覆盖`；
鼠标悬停可看到规则文件的完整路径。

**什么时候必须重编译**：上游改的是扫描/匹配/删除的算法本身（比如换了一套
沙盒容器遍历逻辑），而不只是清理路径清单。这类变更会记在
[UPSTREAM.md](UPSTREAM.md) 的「变更审阅记录」里。

功能层面的跟住上游：

- 侧边栏显示 `上游 V1.77.0 已对齐` / `上游 1.78.0 可更新`
- `./tools/sync-upstream.sh` 拉取上游并列出「当前对齐版本之后」的全部变更
- `UPSTREAM.md` 有上游文件 → 本仓库 Rust 文件的模块映射表，以及「未移植能力」清单

## 已知限制

- `mo purge`（项目产物）、`mo installer`（安装包）、`mo slim`（瘦身）尚未移植，见 UPSTREAM.md
- 卸载判定运行中进程用的是进程名匹配，个别应用可能识别不到
- 应用图标走 `icns` 解码，少数只有资产目录（Assets.car）的应用会退化为首字母色块
- 首次扫描 `~` 会触发 macOS 对 iCloud 云盘的访问授权弹窗，属系统行为

## 许可

GPL-3.0，与上游一致。
