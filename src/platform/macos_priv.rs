//! macOS 权限桥接。
//!
//! 两个关键点：
//! 1. **完全磁盘访问权限（Full Disk Access / TCC）** —— 没有它，`~/Library/Safari`、
//!    `~/Library/Mail` 等目录读不到，扫描结果会不完整。启动时探测一次，UI 顶部提示。
//! 2. **管理员权限** —— 清理 `/Library/Caches`、刷新 DNS 等操作需要 root。
//!    绝不 `sudo` 重启整个 GUI，而是把单条命令丢给 `osascript` 的
//!    `with administrator privileges`，由系统弹出原生授权框（支持 Touch ID）。

use std::path::PathBuf;
use std::process::Command;

/// 探测完全磁盘访问权限。
///
/// 做法是读几个只有 FDA 才能读的位置：只要有任意一个返回 `PermissionDenied`，
/// 就判定未授权。目录不存在则跳过（不同 macOS 版本略有差异）。
pub fn has_full_disk_access() -> bool {
    let home = dirs::home_dir();

    let mut probes: Vec<PathBuf> = Vec::new();
    if let Some(h) = &home {
        probes.push(h.join("Library/Safari"));
        probes.push(h.join("Library/Mail"));
        probes.push(h.join("Library/Messages"));
    }
    probes.push(PathBuf::from("/Library/Application Support/com.apple.TCC/TCC.db"));

    let mut checked = 0usize;
    for p in probes {
        if !p.exists() {
            continue;
        }
        checked += 1;
        let readable = if p.is_dir() {
            std::fs::read_dir(&p).is_ok()
        } else {
            std::fs::File::open(&p).is_ok()
        };
        if !readable {
            return false;
        }
    }
    // 一个探针都没命中，无法判断 —— 乐观认为有权限。
    let _ = checked;
    true
}

/// 打开「系统设置 › 隐私与安全性 › 完全磁盘访问权限」。
pub fn open_fda_settings() {
    let _ = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        .status();
}

/// 以管理员权限执行 shell 脚本，走系统原生授权弹窗。
pub fn run_with_admin(script: &str) -> Result<String, String> {
    let escaped = script.replace('\\', "\\\\").replace('"', "\\\"");
    let applescript = format!("do shell script \"{escaped}\" with administrator privileges");

    let out = Command::new("osascript")
        .arg("-e")
        .arg(&applescript)
        .output()
        .map_err(|e| format!("无法唤起授权: {e}"))?;

    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();

    if out.status.success() {
        Ok(stdout)
    } else if stderr.contains("-128") || stderr.contains("User canceled") {
        Err("已取消授权".to_string())
    } else if stderr.is_empty() {
        Err("执行失败".to_string())
    } else {
        Err(stderr)
    }
}

/// 在 Finder 中显示某个路径。
pub fn reveal_in_finder(path: &std::path::Path) {
    let _ = Command::new("open").arg("-R").arg(path).status();
}

/// 用默认程序打开某个路径。
pub fn open_path(path: &std::path::Path) {
    let _ = Command::new("open").arg(path).status();
}

/// 结束进程（先温和 TERM，再 KILL 兜底）。
pub fn kill_process(pid: u32) -> Result<(), String> {
    let term = Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
    if matches!(term, Ok(s) if s.success()) {
        return Ok(());
    }
    let kill = Command::new("kill")
        .arg("-9")
        .arg(pid.to_string())
        .status()
        .map_err(|e| e.to_string())?;
    if kill.success() {
        Ok(())
    } else {
        Err(format!("无法结束进程 {pid}"))
    }
}

/// 进程是否在运行（按可执行文件名匹配）。
pub fn process_running(app_name: &str) -> bool {
    let out = Command::new("pgrep").arg("-x").arg(app_name).output();
    matches!(out, Ok(o) if o.status.success())
}

/// 按名字结束进程（先精确匹配，再模糊匹配）。
pub fn kill_process_by_name(app_name: &str) -> Result<(), String> {
    let exact = Command::new("pkill").arg("-x").arg(app_name).status();
    if matches!(exact, Ok(s) if s.success()) {
        return Ok(());
    }
    let fuzzy = Command::new("pkill").arg("-f").arg(app_name).status();
    if matches!(fuzzy, Ok(s) if s.success()) {
        return Ok(());
    }
    Err(format!("没有找到正在运行的 {app_name}"))
}
