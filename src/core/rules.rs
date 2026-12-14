//! 可替换的规则文件：清理目标 + 系统维护命令。
//!
//! 这些内容不编译进二进制，运行时从 `rules.json` 读取。上游 mole 新增
//! 清理目标时，替换这一个 JSON 即可，不必重新编译、不必重装 app。
//!
//! 查找顺序（先命中先用，解析失败会自动跳过并继续下一个）：
//!
//! 1. `$MOLE_RULES` 指向的路径
//! 2. `~/.config/mole/rules.json` —— 用户覆盖，推荐改这里
//! 3. `<Mole.app>/Contents/Resources/rules.json` —— 随包发布
//! 4. 源码目录下的 `rules.json` —— 仅 `cargo run` 时命中
//! 5. 编译时内置的那份 —— 兜底，保证任何情况下都能启动

use serde::Deserialize;
use std::path::PathBuf;
use std::sync::OnceLock;

const BUNDLED: &str = include_str!("../../rules.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Rules {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub clean: Vec<CleanRule>,
    #[serde(default)]
    pub optimize: Vec<OptRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CleanRule {
    /// UserCache | Logs | Developer | Browser | Trash | System
    pub group: String,
    pub name: String,
    /// 支持 `~` 与 `$TMPDIR`
    pub path: String,
    /// dir_contents（清空目录内）| path（删掉路径本身）| glob（只删匹配项）
    #[serde(default = "kind_default")]
    pub kind: String,
    #[serde(default)]
    pub note: String,
    /// 只删除最后修改时间超过这么多天的项。0 表示不限制。
    /// 用于 Mail Downloads 这类「可能是用户唯一副本」的目录。
    #[serde(default)]
    pub min_age_days: u32,
    /// 目录体积低于这么多 MB 就整项跳过，避免为几 KB 反复折腾。
    #[serde(default)]
    pub min_size_mb: u64,
    /// 匹配项本身也是目录时，只清空内部而不是删掉目录（glob 用）。
    #[serde(default)]
    pub keep_dir: bool,
}

fn kind_default() -> String {
    "dir_contents".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct OptRule {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    pub script: String,
    #[serde(default)]
    pub needs_admin: bool,
    #[serde(default)]
    pub note: String,
}

static RULES: OnceLock<Rules> = OnceLock::new();
static SOURCE: OnceLock<String> = OnceLock::new();

/// 启动时调用一次；重复调用无副作用。
pub fn init() {
    let (rules, source) = load();
    let _ = SOURCE.set(source);
    let _ = RULES.set(rules);
}

/// 全局规则（首次访问时惰性加载）。
pub fn get() -> &'static Rules {
    RULES.get_or_init(|| load().0)
}

/// 当前生效的规则来源，用于界面上告诉用户改的是哪个文件。
pub fn source() -> &'static str {
    SOURCE
        .get()
        .map(|s| s.as_str())
        .unwrap_or("内置（尚未初始化）")
}

/// 用户覆盖文件的标准位置。
///
/// 固定为 `~/.config/mole/rules.json`，与 tools/update-rules.sh 保持一致。
/// 注意不能用 `dirs::config_dir()`——它在 macOS 上返回
/// `~/Library/Application Support`，会和脚本安装路径对不上。
pub fn user_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("~"))
        .join(".config")
        .join("mole")
        .join("rules.json")
}

/// 当前是否在使用用户覆盖文件（界面上据此标注来源）。
pub fn using_user_override() -> bool {
    SOURCE
        .get()
        .map(|s| s.as_str() == user_path().to_string_lossy())
        .unwrap_or(false)
}

fn candidates() -> Vec<(PathBuf, String)> {
    let mut v: Vec<(PathBuf, String)> = Vec::new();

    if let Some(p) = std::env::var_os("MOLE_RULES") {
        let p = PathBuf::from(p);
        v.push((p.clone(), format!("$MOLE_RULES（{}）", p.display())));
    }

    let user = user_path();
    v.push((user.clone(), format!("{}", user.display())));

    // <Mole.app>/Contents/MacOS/mole → Contents/Resources/rules.json
    if let Ok(exe) = std::env::current_exe() {
        if let Some(contents) = exe.parent().and_then(|p| p.parent()) {
            let p = contents.join("Resources").join("rules.json");
            v.push((p.clone(), format!("{}", p.display())));
        }
    }

    // cargo run 时直接读源码目录，改完重跑即可看到效果
    if let Some(dir) = option_env!("CARGO_MANIFEST_DIR") {
        let p = PathBuf::from(dir).join("rules.json");
        v.push((p.clone(), format!("{}", p.display())));
    }

    v
}

fn load() -> (Rules, String) {
    for (path, label) in candidates() {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        match serde_json::from_str::<Rules>(&text) {
            Ok(mut r) => {
                if r.version.trim().is_empty() {
                    r.version = "未知".to_string();
                }
                // 空清单视为无效，避免一个手误把界面清空
                if r.clean.is_empty() && r.optimize.is_empty() {
                    eprintln!("rules: {} 里没有任何条目，已跳过", path.display());
                    continue;
                }
                return (r, label);
            }
            Err(e) => {
                eprintln!("rules: {} 解析失败（{e}），改用下一个来源", path.display());
            }
        }
    }
    let r = serde_json::from_str(BUNDLED).expect("内置 rules.json 必须合法");
    (r, "内置".to_string())
}

/// 展开 `~` 与 `$TMPDIR`。
pub fn expand(path: &str) -> PathBuf {
    let p = path.trim();
    if p == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    }
    let mut s = if let Some(rest) = p.strip_prefix("~/") {
        match dirs::home_dir() {
            Some(home) => home.join(rest).to_string_lossy().to_string(),
            None => p.to_string(),
        }
    } else {
        p.to_string()
    };

    if s.contains("TMPDIR") {
        let tmp = std::env::var("TMPDIR").unwrap_or_default();
        s = s.replace("${TMPDIR}", &tmp).replace("$TMPDIR", &tmp);
    }
    PathBuf::from(s)
}
