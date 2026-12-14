//! 垃圾扫描引擎。
//!
//! 分类 → 目标目录 → 并发体积统计 → 安全清理。
//! 扫描在后台线程用 rayon 并发跑，通过 channel 把逐项结果推给 UI。

use crate::core::{is_deletable_child, walk_size};
use crate::platform::trash::{
    clear_dir_contents, clear_selected_contents, delete_path, DeleteMode, DeleteReport,
};
use crossbeam_channel::{unbounded, Receiver};
use rayon::prelude::*;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    UserCache,
    Logs,
    Developer,
    Browser,
    Trash,
    System,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Self::UserCache => "用户缓存",
            Self::Logs => "日志与崩溃报告",
            Self::Developer => "开发者缓存",
            Self::Browser => "浏览器缓存",
            Self::Trash => "废纸篓与临时文件",
            Self::System => "系统级缓存",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::UserCache => "应用运行时产生的可再生数据，清理后首次启动会略慢",
            Self::Logs => "诊断日志与崩溃报告，删除不影响使用",
            Self::Developer => "Xcode、Homebrew、npm 等构建产物，会重新下载或重新编译",
            Self::Browser => "网页缓存，清理后部分网站需重新加载",
            Self::Trash => "废纸篓内容与系统临时目录",
            Self::System => "需要管理员权限的共享缓存",
        }
    }

    pub fn order(self) -> u8 {
        match self {
            Self::UserCache => 0,
            Self::Logs => 1,
            Self::Developer => 2,
            Self::Browser => 3,
            Self::Trash => 4,
            Self::System => 5,
        }
    }

    pub const ALL: [Group; 6] = [
        Group::UserCache,
        Group::Logs,
        Group::Developer,
        Group::Browser,
        Group::Trash,
        Group::System,
    ];

    /// 规则文件里的分组键 → 枚举。无法识别返回 None（该条会被跳过）。
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "UserCache" | "user_cache" => Some(Self::UserCache),
            "Logs" | "logs" => Some(Self::Logs),
            "Developer" | "developer" => Some(Self::Developer),
            "Browser" | "browser" => Some(Self::Browser),
            "Trash" | "trash" => Some(Self::Trash),
            "System" | "system" => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetKind {
    /// 清空目录内部，保留目录本身
    DirContents,
    /// 删除路径本身
    Path,
    /// 只删匹配通配符的子项（`~/Library/Suggestions/*`）
    Glob,
}

impl TargetKind {
    /// 规则文件里的字符串 → 枚举
    pub fn from_key(k: &str) -> Self {
        match k.trim() {
            "path" => Self::Path,
            "glob" => Self::Glob,
            _ => Self::DirContents,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CleanItem {
    pub group: Group,
    pub name: String,
    pub path: PathBuf,
    /// 原始规则里的路径写法，含通配符，用于在界面上显示真实目标
    pub pattern: String,
    pub kind: TargetKind,
    pub size: u64,
    pub files: u64,
    pub selected: bool,
    pub needs_admin: bool,
    /// 废纸篓/临时目录里的东西再移进废纸篓没意义，强制永久删除
    pub always_permanent: bool,
    pub note: String,
    pub min_age_days: u32,
    pub min_size_mb: u64,
    pub keep_dir: bool,
    /// glob 命中的实际路径；非 glob 为空
    pub matched: Vec<PathBuf>,
}

/// 通配符匹配：支持 `*`（不跨 `/`）与 `?`。
fn wildcard_match(pat: &str, s: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = s.chars().collect();
    // dp[j] = pat[..i] 能否匹配 t[..j]
    let mut dp = vec![false; t.len() + 1];
    dp[0] = true;
    for i in 1..=p.len() {
        let mut next = vec![false; t.len() + 1];
        match p[i - 1] {
            '*' => {
                // 星号匹配零个字符（沿用上一行同列）或吃掉一个字符
                let mut carry = false;
                for j in 0..=t.len() {
                    carry = carry || dp[j];
                    next[j] = carry;
                }
            }
            '?' => {
                for j in 1..=t.len() {
                    next[j] = dp[j - 1];
                }
            }
            c => {
                for j in 1..=t.len() {
                    next[j] = dp[j - 1] && t[j - 1] == c;
                }
            }
        }
        dp = next;
    }
    dp[t.len()]
}

/// 目录下所有匹配 `pattern` 最后一段的子项。
fn expand_glob(base: &std::path::Path, pattern: &str) -> Vec<PathBuf> {
    let (dir, last) = match base.parent() {
        Some(p) => (p.to_path_buf(), base.file_name().map(|n| n.to_string_lossy().to_string())),
        None => return Vec::new(),
    };
    let Some(last) = last else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            !n.starts_with('.') && wildcard_match(&last, &n)
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    let _ = pattern;
    out
}

/// 构建清理目标清单。
///
/// 条目来自 `rules.json`（见 [`crate::core::rules`]），这里只做四件事：
/// 展开路径与通配符、过滤不存在的目录、过滤体积过小的项、按分组排序。
pub fn build() -> Vec<CleanItem> {
    let mut v: Vec<CleanItem> = Vec::new();

    for r in &crate::core::rules::get().clean {
        let Some(group) = Group::from_key(&r.group) else {
            continue;
        };
        let raw = crate::core::rules::expand(&r.path);
        let kind = TargetKind::from_key(&r.kind);

        // glob 的父目录可能不存在（`~/Library/Suggestions/*` 而目录没有），
        // 这种情况直接跳过，不要报错。
        let matched = if kind == TargetKind::Glob {
            expand_glob(&raw, &r.path)
        } else {
            Vec::new()
        };

        if kind == TargetKind::Glob {
            if matched.is_empty() {
                continue;
            }
        } else if !raw.exists() {
            continue;
        }

        let s = raw.to_string_lossy().to_string();
        let needs_admin =
            s.starts_with("/Library/") || s.starts_with("/var/") || s.starts_with("/private/var/");

        v.push(CleanItem {
            group,
            name: r.name.clone(),
            path: raw,
            pattern: r.path.clone(),
            kind,
            size: 0,
            files: 0,
            selected: true,
            needs_admin,
            always_permanent: group == Group::Trash,
            note: r.note.clone(),
            min_age_days: r.min_age_days,
            min_size_mb: r.min_size_mb,
            keep_dir: r.keep_dir,
            matched,
        });
    }

    v.sort_by_key(|i| (i.group.order(), i.name.clone()));
    v
}

#[derive(Debug)]
pub enum ScanMsg {
    Item { index: usize, size: u64, files: u64 },
    Done { total: u64, elapsed_ms: u128 },
}

/// 一个待扫描目标：路径 + 处理方式 + 年龄门槛。
#[derive(Clone, Debug)]
pub struct ScanJob {
    pub index: usize,
    pub path: PathBuf,
    pub kind: TargetKind,
    pub min_age_days: u32,
}

/// 文件最后修改时间是否超过 `days` 天。
fn older_than(path: &std::path::Path, days: u32) -> bool {
    if days == 0 {
        return true;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    match modified.elapsed() {
        Ok(age) => age.as_secs() >= days as u64 * 86400,
        // 系统时间被调到过去时 elapsed 会报错，保守起见视为「不够老」
        Err(_) => false,
    }
}

/// 统计目录内容体积（不含目录自身），可选按年龄过滤。
fn size_of_contents(path: &std::path::Path, min_age_days: u32) -> (u64, u64) {
    let mut s = 0;
    let mut f = 0;
    if let Ok(rd) = std::fs::read_dir(path) {
        for e in rd.flatten() {
            if !older_than(&e.path(), min_age_days) {
                continue;
            }
            let (a, b) = walk_size(&e.path());
            s += a;
            f += b;
        }
    }
    (s, f)
}

/// 后台并发扫描，逐项回推体积。
pub fn spawn_scan(items: Vec<ScanJob>) -> Receiver<ScanMsg> {
    let (tx, rx) = unbounded();
    std::thread::spawn(move || {
        let start = Instant::now();
        let total = std::sync::atomic::AtomicU64::new(0);

        items.par_iter().for_each(|job| {
            let (size, files) = match job.kind {
                // 统计目录内容（不含目录自身）
                TargetKind::DirContents => size_of_contents(&job.path, job.min_age_days),
                TargetKind::Path => walk_size(&job.path),
                TargetKind::Glob => size_of_contents(&job.path, job.min_age_days),
            };
            total.fetch_add(size, std::sync::atomic::Ordering::Relaxed);
            let _ = tx.send(ScanMsg::Item {
                index: job.index,
                size,
                files,
            });
        });

        // 体积门槛：太小的项目自动取消勾选，免得用户为了几 KB 反复确认
        let _ = tx.send(ScanMsg::Done {
            total: total.load(std::sync::atomic::Ordering::Relaxed),
            elapsed_ms: start.elapsed().as_millis(),
        });
    });
    rx
}

#[derive(Debug, Clone)]
pub struct CleanJob {
    pub index: usize,
    pub path: PathBuf,
    pub kind: TargetKind,
    pub force_permanent: bool,
    pub needs_admin: bool,
    /// 扫描阶段已知的体积，用于统计释放量
    pub known_size: u64,
    pub min_age_days: u32,
    pub keep_dir: bool,
}

#[allow(dead_code)]
#[derive(Debug)]
pub enum CleanMsg {
    Item {
        index: usize,
        freed: u64,
        removed: usize,
        failed: Vec<(PathBuf, String)>,
    },
    Done {
        report: DeleteReport,
        elapsed_ms: u128,
    },
}

/// 后台执行清理。
///
/// 普通权限的项逐条处理并回推进度；需要 root 的项合并成一条命令，
/// 只弹一次系统授权框。
pub fn spawn_clean(jobs: Vec<CleanJob>, mode: DeleteMode) -> Receiver<CleanMsg> {
    let (tx, rx) = unbounded();
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut agg = DeleteReport::default();

        let (admin_jobs, user_jobs): (Vec<CleanJob>, Vec<CleanJob>) =
            jobs.into_iter().partition(|j| j.needs_admin);

        for job in user_jobs {
            let use_mode = if job.force_permanent {
                DeleteMode::Permanent
            } else {
                mode
            };
            let report = match job.kind {
                TargetKind::DirContents | TargetKind::Glob => {
                    if crate::core::is_protected(&job.path) {
                        DeleteReport {
                            freed: 0,
                            removed: 0,
                            failed: vec![(job.path.clone(), "命中安全保护规则，已跳过".into())],
                        }
                    } else if job.min_age_days > 0 || job.keep_dir || job.kind == TargetKind::Glob {
                        clear_selected_contents(&job.path, use_mode, job.min_age_days, job.keep_dir)
                    } else {
                        clear_dir_contents(&job.path, use_mode)
                    }
                }
                TargetKind::Path => {
                    let mut r = DeleteReport::default();
                    let parent = job.path.parent().unwrap_or(&job.path).to_path_buf();
                    if is_deletable_child(&parent, &job.path) {
                        match delete_path(&job.path, use_mode) {
                            Ok(s) => {
                                r.freed = s;
                                r.removed = 1;
                            }
                            Err(e) => r.failed.push((job.path.clone(), e)),
                        }
                    } else {
                        r.failed
                            .push((job.path.clone(), "命中安全保护规则，已跳过".into()));
                    }
                    r
                }
            };

            agg.freed += report.freed;
            agg.removed += report.removed;
            agg.failed.extend(report.failed.clone());

            let _ = tx.send(CleanMsg::Item {
                index: job.index,
                freed: report.freed,
                removed: report.removed,
                failed: report.failed,
            });
        }

        if !admin_jobs.is_empty() {
            let dirs: Vec<PathBuf> = admin_jobs
                .iter()
                .filter(|j| j.kind == TargetKind::DirContents)
                .map(|j| j.path.clone())
                .collect();
            let paths: Vec<PathBuf> = admin_jobs
                .iter()
                .filter(|j| j.kind == TargetKind::Path)
                .map(|j| j.path.clone())
                .collect();

            let script = crate::platform::trash::admin_delete_script(&dirs, &paths);
            let result = if script.is_empty() {
                Ok(String::new())
            } else {
                crate::platform::macos_priv::run_with_admin(&script)
            };

            for job in &admin_jobs {
                let freed = if result.is_ok() { job.known_size } else { 0 };
                if result.is_ok() {
                    agg.freed += freed;
                    agg.removed += 1;
                } else if let Err(e) = &result {
                    agg.failed.push((job.path.clone(), e.clone()));
                }
                let _ = tx.send(CleanMsg::Item {
                    index: job.index,
                    freed,
                    removed: if result.is_ok() { 1 } else { 0 },
                    failed: match &result {
                        Ok(_) => Vec::new(),
                        Err(e) => vec![(job.path.clone(), e.clone())],
                    },
                });
            }
        }

        let _ = tx.send(CleanMsg::Done {
            report: agg,
            elapsed_ms: start.elapsed().as_millis(),
        });
    });
    rx
}
