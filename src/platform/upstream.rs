//! 上游版本跟随。
//!
//! 这个 Rust 版本是 `tw93/mole` 的原生重写，功能面（清理 / 卸载 / 分析 / 优化）
//! 与上游 CLI 一一对应。为了不跟丢上游，这里做两件事：
//!
//! 1. `SYNCED_UPSTREAM` 记录当前代码对齐到上游的哪个 release；
//! 2. 启动时向 GitHub 查一次最新 release，落后就在侧边栏亮黄点，
//!    并给出 changelog 摘要，方便判断要不要同步新能力。
//!
//! 真正的同步流程见仓库根目录 `UPSTREAM.md` 与 `tools/sync-upstream.sh`。

use std::process::Command;

pub const REPO: &str = "tw93/mole";
/// 当前代码所对齐的上游版本（改功能时同步更新这个值）
pub const SYNCED_UPSTREAM: &str = "1.77.0";

#[derive(Clone, Debug)]
pub struct UpstreamInfo {
    /// 原始 tag，例如 `V1.77.0`
    pub tag: String,
    /// 归一化版本号，例如 `1.77.0`
    pub version: String,
    pub published: String,
    pub url: String,
    pub highlights: Vec<String>,
}

impl UpstreamInfo {
    pub fn compare(&self) -> SyncStatus {
        let local = parse_version(SYNCED_UPSTREAM);
        let remote = parse_version(&self.version);
        match (local, remote) {
            (Some(l), Some(r)) => match r.cmp(&l) {
                std::cmp::Ordering::Greater => SyncStatus::Behind,
                std::cmp::Ordering::Equal => SyncStatus::Aligned,
                std::cmp::Ordering::Less => SyncStatus::Ahead,
            },
            _ => SyncStatus::Unknown,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SyncStatus {
    Aligned,
    Behind,
    Ahead,
    Unknown,
}

impl SyncStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Aligned => "已对齐上游",
            Self::Behind => "上游有新版本",
            Self::Ahead => "本地领先上游",
            Self::Unknown => "版本未知",
        }
    }
}

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let cleaned = v.trim().trim_start_matches(['v', 'V']);
    let mut parts = cleaned.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().unwrap_or(0);
    let patch: String = parts
        .next()
        .unwrap_or("0")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let patch = patch.parse().unwrap_or(0);
    Some((major, minor, patch))
}

fn curl(url: &str) -> Result<String, String> {
    let out = Command::new("curl")
        .arg("-fsSL")
        .arg("--max-time")
        .arg("10")
        .arg("-H")
        .arg("User-Agent: mole-rs")
        .arg(url)
        .output()
        .map_err(|e| format!("无法执行 curl: {e}"))?;
    if !out.status.success() {
        return Err("网络请求失败".to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// 查询上游最新 release。
pub fn check_latest() -> Result<UpstreamInfo, String> {
    let body = curl(&format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    ))?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|_| "解析 GitHub 响应失败".to_string())?;

    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if tag.is_empty() {
        return Err("上游没有发布记录".to_string());
    }
    let published = v
        .get("published_at")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .chars()
        .take(10)
        .collect::<String>();
    let url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .unwrap_or("https://github.com/tw93/mole/releases")
        .to_string();

    // 从 release 正文里挑出前几条 changelog 要点
    let mut highlights: Vec<String> = Vec::new();
    if let Some(body) = v.get("body").and_then(|x| x.as_str()) {
        for line in body.lines() {
            let t = line.trim();
            let t = t.trim_start_matches(['-', '*', '•']).trim();
            if t.len() > 12
                && !t.starts_with('<')
                && !t.starts_with('!')
                && !t.starts_with('#')
                && !t.contains("img src")
                && highlights.len() < 4
            {
                highlights.push(t.chars().take(96).collect());
            }
        }
    }

    let version = tag.trim_start_matches(['v', 'V']).to_string();
    Ok(UpstreamInfo {
        tag,
        version,
        published,
        url,
        highlights,
    })
}

pub fn open_repo() {
    crate::platform::open_url(&format!("https://github.com/{REPO}"));
}
