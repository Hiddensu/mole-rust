//! 系统维护任务集。
//!
//! 每条任务都是一段明确、可审计的 shell 脚本；需要 root 的走原生授权弹窗，
//! 执行结果（stdout/stderr）原样回传给 UI 的日志框。
//!
//! 任务清单来自 `rules.json`（见 [`crate::core::rules`]），替换该文件即可增删任务。

use crate::platform::macos_priv::run_with_admin;
use crate::platform::run_shell;

#[derive(Clone, Debug)]
pub struct OptTask {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub needs_admin: bool,
    pub script: String,
    /// 执行后建议重启/注销
    pub note: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub enum OptStatus {
    #[default]
    Idle,
    Running,
    Ok(String),
    Failed(String),
}

impl OptStatus {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

pub fn tasks() -> Vec<OptTask> {
    crate::core::rules::get()
        .optimize
        .iter()
        .map(|r| OptTask {
            id: r.id.clone(),
            title: r.title.clone(),
            detail: r.detail.clone(),
            needs_admin: r.needs_admin,
            script: r.script.clone(),
            note: r.note.clone(),
        })
        .collect()
}

/// 同步执行一条任务（调用方应放在后台线程）。
pub fn run(task: &OptTask) -> Result<String, String> {
    if task.needs_admin {
        run_with_admin(&task.script)
    } else {
        run_shell(&task.script)
    }
}
