//! 磁盘空间分析：按层下钻 + 并发体积汇总。
//!
//! 结果逐条回推给 UI（`DiskMsg::Item`），大目录不用等整层扫完才显示。

use crate::core::walk_size;
use crossbeam_channel::{unbounded, Receiver, Sender};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
    pub is_dir: bool,
}

#[derive(Debug)]
pub enum DiskMsg {
    Progress { done: usize, total: usize },
    Item(Node),
    Done { elapsed_ms: u128 },
}

/// 扫描一层目录，每个子项递归统计体积（子项之间并行）。
pub fn scan_children(dir: &Path, tx: Option<Sender<DiskMsg>>) -> Vec<Node> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let paths: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            // 跳过符号链接，避免重复计算与环
            std::fs::symlink_metadata(p)
                .map(|m| !m.file_type().is_symlink())
                .unwrap_or(false)
        })
        .collect();

    let total = paths.len();
    let done = AtomicUsize::new(0);

    let mut nodes: Vec<Node> = paths
        .par_iter()
        .map(|p| {
            let md = std::fs::symlink_metadata(p).ok();
            let is_dir = md.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let (size, files) = if is_dir {
                walk_size(p)
            } else {
                (md.as_ref().map(|m| m.len()).unwrap_or(0), 1)
            };
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| p.to_string_lossy().to_string());

            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some(tx) = &tx {
                let node = Node {
                    name: name.clone(),
                    path: p.clone(),
                    size,
                    files,
                    is_dir,
                };
                let _ = tx.send(DiskMsg::Item(node));
                if d % 4 == 0 || d == total {
                    let _ = tx.send(DiskMsg::Progress { done: d, total });
                }
            }

            Node {
                name,
                path: p.clone(),
                size,
                files,
                is_dir,
            }
        })
        .collect();

    nodes.sort_by(|a, b| b.size.cmp(&a.size));
    nodes
}

/// 后台扫描一层目录。
pub fn spawn_scan(dir: PathBuf) -> Receiver<DiskMsg> {
    let (tx, rx) = unbounded();
    std::thread::spawn(move || {
        let start = Instant::now();
        let _ = scan_children(&dir, Some(tx.clone()));
        let _ = tx.send(DiskMsg::Done {
            elapsed_ms: start.elapsed().as_millis(),
        });
    });
    rx
}

/// 路径 → 面包屑（从根到当前）。
pub fn breadcrumb(path: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut cur = PathBuf::new();
    for comp in path.components() {
        cur.push(comp.as_os_str());
        let name = match comp {
            std::path::Component::RootDir => "Macintosh HD".to_string(),
            std::path::Component::Normal(s) => s.to_string_lossy().to_string(),
            _ => continue,
        };
        out.push((name, cur.clone()));
    }
    out
}
