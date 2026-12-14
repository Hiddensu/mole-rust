//! 清理/卸载/分析的公共基础：路径安全守卫与并发体积统计。

pub mod cleaner;
pub mod disk_analyzer;
pub mod optimizer;
pub mod rules;
pub mod uninstaller;

use std::path::{Component, Path};

/// 绝对禁止触碰的系统路径（前缀匹配）。
const PROTECTED_SYSTEM: &[&str] = &[
    "/System",
    "/usr",
    "/bin",
    "/sbin",
    "/etc",
    "/private/etc",
    "/private/var/db",
    "/var/db",
    "/dev",
    "/cores",
    "/Volumes",
    "/Library/Apple",
    "/Library/Keychains",
    "/Library/Extensions",
    "/Library/Frameworks",
    "/Applications/Utilities/Terminal.app",
];

/// 用户目录下禁止整体删除的子目录（只允许删它们内部的具体条目）。
const PROTECTED_IN_HOME: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Pictures",
    "Movies",
    "Music",
    "Public",
    "Library",
    "Library/Keychains",
    "Library/Mobile Documents",
    "Library/CloudStorage",
    "Library/Application Support/com.apple.TCC",
];

fn normalize(p: &Path) -> String {
    let mut out = String::new();
    for comp in p.components() {
        match comp {
            Component::RootDir => out.push('/'),
            Component::Normal(s) => {
                if !out.ends_with('/') && !out.is_empty() {
                    out.push('/');
                }
                out.push_str(&s.to_string_lossy());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                // 出现 `..` 一律视为不安全，用不可能匹配的字符串标记
                return "\u{0}unsafe".to_string();
            }
            _ => {}
        }
    }
    if out.is_empty() {
        "/".to_string()
    } else {
        out
    }
}

/// 该路径是否属于「绝不能删」的黑名单。
pub fn is_protected(path: &Path) -> bool {
    let p = normalize(path);
    if p == "/" || p.starts_with('\u{0}') {
        return true;
    }
    for root in PROTECTED_SYSTEM {
        if p == *root || p.starts_with(&format!("{root}/")) {
            return true;
        }
    }
    if let Some(home) = dirs::home_dir() {
        let hs = normalize(&home);
        if p == hs {
            return true;
        }
        for sub in PROTECTED_IN_HOME {
            let full = format!("{hs}/{sub}");
            if p == full {
                return true;
            }
        }
    }
    false
}

/// 删除前的最后一道闸：必须是已知根目录的子项，且不在黑名单里。
pub fn is_deletable_child(parent: &Path, child: &Path) -> bool {
    let cp = normalize(child);
    let pp = normalize(parent);
    if cp.starts_with('\u{0}') || pp.starts_with('\u{0}') {
        return false;
    }
    if !cp.starts_with(&format!("{pp}/")) {
        return false;
    }
    !is_protected(child)
}

/// 并发统计目录占用：返回 (字节数, 文件数)。
///
/// 用 `jwalk`（内部 rayon 并行）而不是 `walkdir`，在 `~/Library/Caches`
/// 这类几十万小文件的目录上差距非常明显。
pub fn walk_size(path: &Path) -> (u64, u64) {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(_) => return (0, 0),
    };
    if meta.is_file() {
        return (meta.len(), 1);
    }
    if !meta.is_dir() {
        return (0, 0);
    }

    // 注意：这里强制 jwalk 串行。调用方（扫描引擎）已经在 rayon 里并发，
    // 若让 jwalk 再开一层线程池会造成嵌套过载，反而卡住。
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in jwalk::WalkDir::new(path)
        .skip_hidden(false)
        .follow_links(false)
        .parallelism(jwalk::Parallelism::Serial)
        .into_iter()
        .flatten()
    {
        if let Ok(md) = entry.metadata() {
            if md.is_file() {
                bytes += md.len();
                files += 1;
            }
        }
    }
    (bytes, files)
}


/// 人类可读的体积。
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} B", bytes)
    } else if v >= 100.0 {
        format!("{v:.0} {}", UNITS[i])
    } else if v >= 10.0 {
        format!("{v:.1} {}", UNITS[i])
    } else {
        format!("{v:.2} {}", UNITS[i])
    }
}

/// 把体积拆成 (数值, 单位)，方便在卡片里做大小字号排版。
pub fn split_size(bytes: u64) -> (String, String) {
    let s = human_size(bytes);
    match s.split_once(' ') {
        Some((v, u)) => (v.to_string(), u.to_string()),
        None => (s, String::new()),
    }
}

/// 写一行操作日志到 `~/Library/Logs/mole-rs/operations.log`。
pub fn log_operation(line: &str) {
    let Some(home) = dirs::home_dir() else { return };
    let dir = home.join("Library/Logs/mole-rs");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("operations.log");
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "[{stamp}] {line}");
    }
}
