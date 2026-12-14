//! 应用深度卸载器。
//!
//! 扫描 `/Applications` 与 `~/Applications`，解析 `Info.plist` 拿到 Bundle ID，
//! 再按 macOS 的目录约定把散落各处的配置/缓存/容器/启动项全部找出来。

use crate::core::walk_size;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct IconRgba {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Residue {
    pub path: PathBuf,
    pub label: String,
    pub size: u64,
    pub selected: bool,
    pub needs_admin: bool,
}

#[derive(Clone, Debug)]
pub struct AppInfo {
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub path: PathBuf,
    pub size: u64,
    pub icon: Option<IconRgba>,
    /// 残余文件（选中应用后才去扫描）
    pub residues: Vec<Residue>,
    pub residues_loaded: bool,
    pub running: bool,
}

impl AppInfo {
    pub fn residue_total(&self) -> u64 {
        self.residues.iter().filter(|r| r.selected).map(|r| r.size).sum()
    }

    pub fn uninstall_total(&self) -> u64 {
        self.size + self.residue_total()
    }

    /// 用户可能想保留的配置类残余（取消勾选这些可保留偏好设置）。
    pub fn is_preference(&self, r: &Residue) -> bool {
        r.label.contains("偏好") || r.label.contains("容器") || r.label.contains("应用数据")
    }
}

fn read_plist_string(dict: &plist::Dictionary, key: &str) -> String {
    dict.get(key)
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string()
}

fn decode_icns(path: &Path, target: u32) -> Option<IconRgba> {
    let file = std::fs::File::open(path).ok()?;
    let family = icns::IconFamily::read(std::io::BufReader::new(file)).ok()?;
    let available = family.available_icons();
    if available.is_empty() {
        return None;
    }
    // 选「不小于目标尺寸里最小的那张」，避免纹理过大
    let chosen = available
        .iter()
        .copied()
        .filter(|t| t.pixel_width() >= target)
        .min_by_key(|t| t.pixel_width())
        .or_else(|| available.iter().copied().max_by_key(|t| t.pixel_width()))?;

    let img = family.get_icon_with_type(chosen).ok()?;
    let img = img.convert_to(icns::PixelFormat::RGBA);
    Some(IconRgba {
        width: img.width(),
        height: img.height(),
        rgba: img.data().to_vec(),
    })
}

fn load_icon(app: &Path, dict: &plist::Dictionary) -> Option<IconRgba> {
    let res = app.join("Contents/Resources");
    let declared = read_plist_string(dict, "CFBundleIconFile");
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !declared.is_empty() {
        let mut p = res.join(&declared);
        if p.extension().is_none() {
            p.set_extension("icns");
        }
        candidates.push(p);
    }
    // 兜底：资源目录里任意一个 .icns
    if let Ok(rd) = std::fs::read_dir(&res) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "icns").unwrap_or(false) {
                candidates.push(p);
            }
        }
    }
    for c in candidates {
        if let Some(icon) = decode_icns(&c, 64) {
            return Some(icon);
        }
    }
    None
}

fn read_app(app_path: &Path) -> Option<AppInfo> {
    let info = app_path.join("Contents/Info.plist");
    let value = plist::Value::from_file(&info).ok()?;
    let dict = value.as_dictionary()?;

    let bundle_id = read_plist_string(dict, "CFBundleIdentifier");
    let name = {
        let display = read_plist_string(dict, "CFBundleDisplayName");
        let plain = read_plist_string(dict, "CFBundleName");
        let stem = app_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if !display.is_empty() {
            display
        } else if !plain.is_empty() {
            plain
        } else {
            stem
        }
    };
    let version = {
        let short = read_plist_string(dict, "CFBundleShortVersionString");
        if short.is_empty() {
            read_plist_string(dict, "CFBundleVersion")
        } else {
            short
        }
    };

    let (size, _) = walk_size(app_path);
    let icon = load_icon(app_path, dict);

    Some(AppInfo {
        name,
        bundle_id,
        version,
        path: app_path.to_path_buf(),
        size,
        icon,
        residues: Vec::new(),
        residues_loaded: false,
        running: false,
    })
}

/// 收集所有 .app 包（跳过系统目录）。
fn collect_app_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();

    let mut roots: Vec<PathBuf> = vec![PathBuf::from("/Applications")];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join("Applications"));
    }

    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().map(|e| e == "app").unwrap_or(false) {
                out.push(p);
                continue;
            }
            // 一层子目录里也可能有 app（如 /Applications/Utilities）
            if p.is_dir() {
                if let Ok(rd2) = std::fs::read_dir(&p) {
                    for e2 in rd2.flatten() {
                        let p2 = e2.path();
                        if p2.extension().map(|e| e == "app").unwrap_or(false) {
                            out.push(p2);
                        }
                    }
                }
            }
        }
    }

    out.sort();
    out.dedup();
    out
}

/// 扫描全部已安装应用（体积统计是并发跑的）。
pub fn scan_apps() -> Vec<AppInfo> {
    use rayon::prelude::*;
    let paths = collect_app_paths();
    let mut apps: Vec<AppInfo> = paths.par_iter().filter_map(|p| read_app(p)).collect();
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

fn push_if_exists(out: &mut Vec<Residue>, path: PathBuf, label: &str, needs_admin: bool) {
    if !path.exists() {
        return;
    }
    if crate::core::is_protected(&path) {
        return;
    }
    let (size, _) = walk_size(&path);
    out.push(Residue {
        path,
        label: label.to_string(),
        size,
        selected: true,
        needs_admin,
    });
}

/// 在某个目录下按前缀/包含关系匹配子项（用于 LaunchAgents、Group Containers）。
fn push_scan_matches(
    out: &mut Vec<Residue>,
    dir: &Path,
    needles: &[String],
    label: &str,
    needs_admin: bool,
) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let fname = p
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if needles.iter().any(|n| !n.is_empty() && fname.contains(n)) {
            if crate::core::is_protected(&p) {
                continue;
            }
            let (size, _) = walk_size(&p);
            out.push(Residue {
                path: p,
                label: label.to_string(),
                size,
                selected: true,
                needs_admin,
            });
        }
    }
}

/// 找出一个应用的全部关联残余。
pub fn find_residues(app: &AppInfo) -> Vec<Residue> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let lib = home.join("Library");
    let bid = app.bundle_id.clone();
    let name = app.name.clone();
    let name_nospace = name.replace(' ', "");

    let mut out: Vec<Residue> = Vec::new();

    let named = |out: &mut Vec<Residue>, base: PathBuf, label: &str| {
        if !bid.is_empty() {
            push_if_exists(out, base.join(&bid), label, false);
        }
        push_if_exists(out, base.join(&name), label, false);
    };

    named(&mut out, lib.join("Application Support"), "应用数据");
    named(&mut out, lib.join("Caches"), "缓存");
    named(&mut out, lib.join("Logs"), "日志");
    named(&mut out, lib.join("Containers"), "沙盒容器");
    named(&mut out, lib.join("WebKit"), "WebKit 数据");
    named(&mut out, lib.join("HTTPStorages"), "网络存储");
    named(&mut out, lib.join("Application Scripts"), "应用脚本");

    if !bid.is_empty() {
        push_if_exists(
            &mut out,
            lib.join("Preferences").join(format!("{bid}.plist")),
            "偏好设置",
            false,
        );
        push_if_exists(
            &mut out,
            lib.join("Saved Application State")
                .join(format!("{bid}.savedState")),
            "窗口状态",
            false,
        );
        push_if_exists(
            &mut out,
            lib.join("Cookies").join(format!("{bid}.binarycookies")),
            "Cookie",
            false,
        );
        // ByHost 偏好（带机器 UUID）
        push_scan_matches(
            &mut out,
            &lib.join("Preferences/ByHost"),
            std::slice::from_ref(&bid),
            "偏好设置（ByHost）",
            false,
        );
    }

    // Group Containers 一般是 <TeamID>.<bid>
    let needles = vec![bid.to_lowercase(), name_nospace.to_lowercase()];
    push_scan_matches(
        &mut out,
        &lib.join("Group Containers"),
        &needles,
        "共享容器",
        false,
    );
    push_scan_matches(
        &mut out,
        &home.join("Library/LaunchAgents"),
        &needles,
        "启动项",
        false,
    );
    push_scan_matches(
        &mut out,
        Path::new("/Library/LaunchAgents"),
        &needles,
        "全局启动项",
        true,
    );
    push_scan_matches(
        &mut out,
        Path::new("/Library/LaunchDaemons"),
        &needles,
        "后台服务",
        true,
    );

    if !bid.is_empty() {
        push_if_exists(
            &mut out,
            Path::new("/Library/Application Support").join(&bid),
            "共享数据",
            true,
        );
    }

    // 去重（不同规则可能命中同一路径）
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

/// 检查应用是否在运行。
pub fn is_running(app: &AppInfo) -> bool {
    crate::platform::macos_priv::process_running(&app.name)
}
