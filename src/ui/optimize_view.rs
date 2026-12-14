//! 系统优化：一键维护工具箱 + 执行日志。

use crate::core::optimizer::{self, OptStatus, OptTask};
use crate::theme::Palette;
use crate::ui::{self, card, inset, Toast};
use crossbeam_channel::Receiver;
use egui::{Align, Color32, FontFamily, Layout, RichText, Ui, Vec2};
use std::collections::HashMap;

pub struct OptimizeState {
    pub tasks: Vec<OptTask>,
    pub status: HashMap<String, OptStatus>,
    pub log: Vec<(String, bool)>,
    pub running: Option<String>,
    pub rx: Option<Receiver<(String, Result<String, String>)>>,
}

impl Default for OptimizeState {
    fn default() -> Self {
        let tasks = optimizer::tasks();
        let mut status = HashMap::new();
        for t in &tasks {
            status.insert(t.id.clone(), OptStatus::Idle);
        }
        Self {
            tasks,
            status,
            log: vec![(
                "就绪。部分维护项需要管理员授权，执行时会弹出系统原生对话框。".to_string(),
                false,
            )],
            running: None,
            rx: None,
        }
    }
}

impl OptimizeState {
    fn run(&mut self, id: &str, ctx: &egui::Context) {
        let Some(task) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        self.status.insert(id.to_string(), OptStatus::Running);
        self.running = Some(id.to_string());
        self.log
            .push((format!("▶ 开始执行：{}", task.title), false));

        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            let result = optimizer::run(&task);
            let _ = tx.send((task.id, result));
        });
        self.rx = Some(rx);
        ctx.request_repaint();
    }

    pub fn poll(&mut self, ctx: &egui::Context, toasts: &mut Vec<Toast>) {
        let Some(rx) = &self.rx else { return };
        if let Ok((id, result)) = rx.try_recv() {
            let title = self
                .tasks
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.title.clone())
                .unwrap_or_else(|| id.clone());
            match result {
                Ok(out) => {
                    let text = if out.trim().is_empty() {
                        "完成，无输出".to_string()
                    } else {
                        out
                    };
                    self.status.insert(id.clone(), OptStatus::Ok(text.clone()));
                    for line in text.lines().take(12) {
                        self.log.push((format!("  {line}"), false));
                    }
                    self.log.push((format!("✓ {title} 完成"), false));
                    toasts.push(Toast::success(format!("{title} 完成")));
                }
                Err(e) => {
                    self.status.insert(id.clone(), OptStatus::Failed(e.clone()));
                    self.log.push((format!("✕ {title} 失败：{e}"), true));
                    toasts.push(Toast::error(format!("{title} 失败")));
                }
            }
            self.running = None;
            self.rx = None;
            crate::core::log_operation(&format!("optimize {id}"));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context, _toasts: &mut Vec<Toast>) {
        let gap = 12.0;
        let avail = ui.available_width();
        let card_w = ((avail - gap) / 2.0).max(240.0);

        let mut trigger: Option<String> = None;

        let log_h = 118.0;
        let grid_h = (ui.available_height() - log_h - 34.0).max(200.0);

        egui::ScrollArea::vertical()
            .id_salt("opt-grid")
            .max_height(grid_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let tasks = self.tasks.clone();
                let mut i = 0;
                while i < tasks.len() {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for k in 0..2 {
                            let Some(task) = tasks.get(i + k) else { continue };
                            let status = self
                                .status
                                .get(&task.id)
                                .cloned()
                                .unwrap_or(OptStatus::Idle);
                            let busy = status.is_running();

                            ui.allocate_ui_with_layout(
                                Vec2::new(card_w, 124.0),
                                Layout::top_down(egui::Align::Min),
                                |ui| {
                                card(pal).show(ui, |ui| {
                                    ui.set_width(card_w - 32.0);
                                    ui.set_min_height(84.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&task.title)
                                                .size(13.5)
                                                .color(pal.text)
                                                .strong(),
                                        );
                                        if task.needs_admin {
                                            ui::pill(ui, pal, "需授权", pal.amber);
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(&task.detail)
                                            .size(11.5)
                                            .color(pal.muted),
                                    );
                                    ui.add_space(10.0);

                                    ui.horizontal(|ui| {
                                        ui.add_enabled_ui(!busy && self.running.is_none(), |ui| {
                                            if ui::ghost_button(ui, pal, "执行").clicked() {
                                                trigger = Some(task.id.clone());
                                            }
                                        });
                                        if busy {
                                            ui.spinner();
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                match &status {
                                                    OptStatus::Idle => {
                                                        ui.label(
                                                            RichText::new(&task.note)
                                                                .size(10.5)
                                                                .color(pal.faint),
                                                        );
                                                    }
                                                    OptStatus::Running => {
                                                        ui.label(
                                                            RichText::new("执行中…")
                                                                .size(10.5)
                                                                .color(pal.accent),
                                                        );
                                                    }
                                                    OptStatus::Ok(_) => {
                                                        ui.label(
                                                            RichText::new("已完成")
                                                                .size(10.5)
                                                                .color(pal.green),
                                                        );
                                                    }
                                                    OptStatus::Failed(_) => {
                                                        ui.label(
                                                            RichText::new("失败")
                                                                .size(10.5)
                                                                .color(pal.red),
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    });
                                });
                            });
                        }
                    });
                    ui.add_space(gap);
                    i += 2;
                }
            });

        // ---------------- 日志 ----------------
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("执行日志")
                    .size(12.0)
                    .color(pal.muted)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("清空").size(11.0).color(pal.faint))
                            .fill(Color32::TRANSPARENT)
                            .stroke(egui::Stroke::NONE),
                    )
                    .clicked()
                {
                    self.log.clear();
                }
                // 告诉用户当前生效的是哪份规则文件，方便直接替换它来跟上游
                let rules = crate::core::rules::get();
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("规则 V{} · {}", rules.version, crate::core::rules::source()))
                        .size(10.5)
                        .color(pal.faint),
                )
                .on_hover_text(format!(
                    "清理目标 {} 条 · 维护任务 {} 条\n{}\n改这个文件即可生效，不必重新编译：\n{}",
                    rules.clean.len(),
                    rules.optimize.len(),
                    if rules.note.trim().is_empty() {
                        ""
                    } else {
                        rules.note.trim()
                    },
                    crate::core::rules::user_path().display()
                ));
            });
        });
        ui.add_space(6.0);

        inset(pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("opt-log")
                .max_height(log_h - 40.0)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for (line, is_err) in &self.log {
                        ui.label(
                            RichText::new(line)
                                .size(11.0)
                                .family(FontFamily::Monospace)
                                .color(if *is_err { pal.red } else { pal.muted }),
                        );
                    }
                });
        });

        if let Some(id) = trigger {
            self.run(&id, ctx);
        }
    }
}
