//! 安全删除：默认走 NSFileManager 的「移入废纸篓」，也可以永久删除。
//!
//! 所有入口都先过 [`crate::core::is_deletable_child`] 这一道闸。

use crate::core::{is_deletable_child, walk_size};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeleteMode {
    /// 移入废纸篓（可恢复）
    Trash,
    /// 直接抹掉（不可恢复）
    Permanent,
}

impl DeleteMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trash => "移入废纸篓",
            Self::Permanent => "永久删除",
        }
    }
}

#[derive(Default, Debug)]
pub struct DeleteReport {
    pub freed: u64,
    pub removed: usize,
    pub failed: Vec<(PathBuf, String)>,
}

impl DeleteReport {
}

/// 删除单个路径（文件或整个目录）。
pub fn delete_path(path: &Path, mode: DeleteMode) -> Result<u64, String> {
    let (size, _) = walk_size(path);

    let result = match mode {
        DeleteMode::Trash => ::trash::delete(path).map_err(|e| e.to_string()),
        DeleteMode::Permanent => {
            let md = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
            if md.is_dir() {
                std::fs::remove_dir_all(path).map_err(|e| e.to_string())
            } else {
                std::fs::remove_file(path).map_err(|e| e.to_string())
            }
        }
    };

    result.map(|_| size)
}

/// 清空一个目录内部的全部内容，但保留目录本身。
///
/// 逐个处理子项而不是 `remove_dir_all(dir)`，这样即使中途出错，
/// 也不会把目录结构本身破坏掉。
pub fn clear_dir_contents(dir: &Path, mode: DeleteMode) -> DeleteReport {
    let mut report = DeleteReport::default();

    let Ok(rd) = std::fs::read_dir(dir) else {
        report
            .failed
            .push((dir.to_path_buf(), "无法读取目录".to_string()));
        return report;
    };

    for entry in rd.flatten() {
        let path = entry.path();
        if !is_deletable_child(dir, &path) {
            report
                .failed
                .push((path, "命中安全保护规则，已跳过".to_string()));
            continue;
        }
        match delete_path(&path, mode) {
            Ok(size) => {
                report.freed += size;
                report.removed += 1;
            }
            Err(e) => report.failed.push((path, e)),
        }
    }
    report
}

/// 清空一个目录内部的内容，但保留目录本身。
///
/// 与 [`clear_dir_contents`] 的区别：
/// - `min_age_days > 0` 时只删够老的子项（Mail Downloads 这类目录必须用）
/// - `keep_dir` 为真时，子项如果是目录，只清空它内部而不是整个删掉
///
/// 逐个处理子项而不是 `remove_dir_all(dir)`，这样即使中途出错，
/// 也不会把目录结构本身破坏掉。
pub fn clear_selected_contents(
    dir: &Path,
    mode: DeleteMode,
    min_age_days: u32,
    keep_dir: bool,
) -> DeleteReport {
    let mut report = DeleteReport::default();

    let Ok(rd) = std::fs::read_dir(dir) else {
        report
            .failed
            .push((dir.to_path_buf(), "无法读取目录".to_string()));
        return report;
    };

    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();

    for path in entries {
        if !is_deletable_child(dir, &path) {
            report
                .failed
                .push((path, "命中安全保护规则，已跳过".to_string()));
            continue;
        }

        if min_age_days > 0 {
            let old = std::fs::symlink_metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .map(|age| age.as_secs() >= min_age_days as u64 * 86400)
                .unwrap_or(false);
            if !old {
                continue;
            }
        }

        let is_dir = std::fs::symlink_metadata(&path)
            .map(|m| m.is_dir())
            .unwrap_or(false);

        if keep_dir && is_dir {
            let sub = clear_dir_contents(&path, mode);
            report.freed += sub.freed;
            report.removed += sub.removed;
            report.failed.extend(sub.failed);
            continue;
        }

        match delete_path(&path, mode) {
            Ok(size) => {
                report.freed += size;
                report.removed += 1;
            }
            Err(e) => report.failed.push((path, e)),
        }
    }
    report
}

/// 批量删除（用于应用卸载）。
pub fn delete_many(paths: &[PathBuf], mode: DeleteMode) -> DeleteReport {
    let mut report = DeleteReport::default();
    for p in paths {
        if crate::core::is_protected(p) {
            report
                .failed
                .push((p.clone(), "命中安全保护规则，已跳过".to_string()));
            continue;
        }
        match delete_path(p, mode) {
            Ok(size) => {
                report.freed += size;
                report.removed += 1;
            }
            Err(e) => report.failed.push((p.clone(), e)),
        }
    }
    report
}

fn sh_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

/// 构造一条管理员删除脚本：`dirs` 清空内部，`paths` 整体删除。
pub fn admin_delete_script(dirs: &[PathBuf], paths: &[PathBuf]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for d in dirs.iter().filter(|p| !crate::core::is_protected(p)) {
        parts.push(format!(
            "find {} -mindepth 1 -maxdepth 1 -exec rm -rf {{}} + 2>/dev/null || true",
            sh_quote(d)
        ));
    }
    for p in paths.iter().filter(|p| !crate::core::is_protected(p)) {
        parts.push(format!("rm -rf {} 2>/dev/null || true", sh_quote(p)));
    }
    parts.join("; ")
}

/// 需要 root 的路径：合并成一条命令，只弹一次授权框。
pub fn admin_delete_many(paths: &[PathBuf]) -> Result<(), String> {
    let script = admin_delete_script(&[], paths);
    if script.is_empty() {
        return Ok(());
    }
    crate::platform::macos_priv::run_with_admin(&script).map(|_| ())
}
