pub mod macos_priv;
pub mod sys_info;
pub mod trash;
pub mod upstream;

use std::process::Command;

/// 运行一条普通 shell 命令，返回 stdout+stderr 合并文本。
pub fn run_shell(script: &str) -> Result<String, String> {
    let out = Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .output()
        .map_err(|e| format!("无法启动命令: {e}"))?;

    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    if !err.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&err);
    }
    if out.status.success() {
        Ok(text)
    } else {
        Err(if text.trim().is_empty() {
            format!("命令失败，退出码 {:?}", out.status.code())
        } else {
            text
        })
    }
}

/// 用默认浏览器打开 URL。
pub fn open_url(url: &str) {
    let _ = Command::new("open").arg(url).status();
}

/// 采集一条 sysctl 值（不存在时返回空串）。
pub fn sysctl(key: &str) -> String {
    Command::new("sysctl")
        .arg("-n")
        .arg(key)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}
