//! 深度清理：分类勾选列表 + 实时扫描进度 + 一键清理。

use crate::core::cleaner::{self, CleanItem, CleanJob, CleanMsg, Group, ScanJob, ScanMsg, TargetKind};
use crate::core::{human_size, log_operation};
use crate::platform::trash::DeleteMode;
use crate::theme::Palette;
use crate::ui::{self, bar, draw_icon, paint_check, Confirm, Icon, Toast};
use crossbeam_channel::Receiver;
use egui::{Align2, CornerRadius, FontFamily, FontId, Layout, RichText, Sense, Ui, Vec2};
use std::collections::HashSet;
use std::path::PathBuf;

pub struct CleanState {
    pub items: Vec<CleanItem>,
    pub scanning: bool,
    pub scanned_once: bool,
    pub scan_rx: Option<Receiver<ScanMsg>>,
    pub scan_done: usize,
    pub scan_total: usize,
    pub last_scan_ms: u128,
    pub clean_rx: Option<Receiver<CleanMsg>>,
    pub cleaning: bool,
    pub clean_done: usize,
    pub mode: DeleteMode,
    pub confirm: Option<Confirm>,
    pub last_freed: Option<u64>,
    pub collapsed: HashSet<Group>,
}

impl Default for CleanState {
    fn default() -> Self {
        let items = cleaner::build();
        let total = items.len();
        Self {
            items,
            scanning: false,
            scanned_once: false,
            scan_rx: None,
            scan_done: 0,
            scan_total: total,
            last_scan_ms: 0,
            clean_rx: None,
            cleaning: false,
            clean_done: 0,
            mode: DeleteMode::Trash,
            confirm: None,
            last_freed: None,
            collapsed: HashSet::new(),
        }
    }
}

impl CleanState {
    pub fn total_size(&self) -> u64 {
        self.items.iter().map(|i| i.size).sum()
    }

    pub fn selected_size(&self) -> u64 {
        self.items.iter().filter(|i| i.selected).map(|i| i.size).sum()
    }

    pub fn selected_count(&self) -> usize {
        self.items.iter().filter(|i| i.selected).count()
    }

    pub fn start_scan(&mut self, ctx: &egui::Context) {
        let jobs: Vec<ScanJob> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| ScanJob {
                index: i,
                path: item.path.clone(),
                kind: item.kind,
                min_age_days: item.min_age_days,
            })
            .collect();
        self.scan_total = jobs.len();
        self.scan_done = 0;
        self.scanning = true;
        self.scan_rx = Some(cleaner::spawn_scan(jobs));
        ctx.request_repaint();
    }

    fn start_clean(&mut self, ctx: &egui::Context) {
        let jobs: Vec<CleanJob> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.selected && i.size > 0)
            .map(|(i, item)| CleanJob {
                index: i,
                path: item.path.clone(),
                kind: item.kind,
                force_permanent: item.always_permanent,
                needs_admin: item.needs_admin,
                known_size: item.size,
                min_age_days: item.min_age_days,
                keep_dir: item.keep_dir,
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.clean_done = 0;
        self.cleaning = true;
        self.clean_rx = Some(cleaner::spawn_clean(jobs, self.mode));
        ctx.request_repaint();
    }

    pub fn poll(&mut self, ctx: &egui::Context, toasts: &mut Vec<Toast>) {
        if let Some(rx) = &self.scan_rx {
            let mut finished = false;
            let mut updates: Vec<(usize, u64, u64)> = Vec::new();
            let mut done_info: Option<(u64, u128)> = None;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ScanMsg::Item { index, size, files } => {
                        self.scan_done += 1;
                        updates.push((index, size, files));
                    }
                    ScanMsg::Done { total, elapsed_ms } => {
                        done_info = Some((total, elapsed_ms));
                        finished = true;
                    }
                }
            }
            for (index, size, files) in updates {
                if let Some(item) = self.items.get_mut(index) {
                    item.size = size;
                    item.files = files;
                    // 低于门槛的项默认不勾选：为几 KB 让用户多点一次确认不值得
                    if item.min_size_mb > 0 && size < item.min_size_mb * 1024 * 1024 {
                        item.selected = false;
                    }
                }
            }
            if finished {
                self.scanning = false;
                self.scanned_once = true;
                self.scan_rx = None;
                if let Some((total, ms)) = done_info {
                    self.last_scan_ms = ms;
                    if total > 0 {
                        toasts.push(Toast::info(format!(
                            "扫描完成，发现 {} 可清理",
                            human_size(total)
                        )));
                    }
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }

        if let Some(rx) = &self.clean_rx {
            let mut finished = false;
            let mut done: Option<(u64, usize, Vec<(PathBuf, String)>)> = None;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    CleanMsg::Item { index, freed, .. } => {
                        self.clean_done += 1;
                        if let Some(item) = self.items.get_mut(index) {
                            item.size = item.size.saturating_sub(freed);
                        }
                    }
                    CleanMsg::Done { report, .. } => {
                        done = Some((report.freed, report.removed, report.failed));
                        finished = true;
                    }
                }
            }
            if finished {
                self.cleaning = false;
                self.clean_rx = None;
                if let Some((freed, removed, failed)) = done {
                    self.last_freed = Some(freed);
                    log_operation(&format!(
                        "clean mode={:?} freed={} items={} failed={}",
                        self.mode,
                        freed,
                        removed,
                        failed.len()
                    ));
                    if failed.is_empty() {
                        toasts.push(Toast::success(format!(
                            "已释放 {}，处理 {} 项",
                            human_size(freed),
                            removed
                        )));
                    } else {
                        toasts.push(Toast::error(format!(
                            "释放 {}，{} 项失败（可能需要完全磁盘访问权限）",
                            human_size(freed),
                            failed.len()
                        )));
                    }
                }
                self.start_scan(ctx);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context, _toasts: &mut Vec<Toast>) {
        if !self.scanned_once && !self.scanning {
            self.start_scan(ctx);
        }

        // ---------------- 顶部工具条 ----------------
        ui.horizontal(|ui| {
            let text = if self.scanning {
                format!("正在扫描… {}/{}", self.scan_done, self.scan_total)
            } else if self.scanned_once {
                format!(
                    "共发现 {} 可清理 · 上次扫描 {} ms",
                    human_size(self.total_size()),
                    self.last_scan_ms
                )
            } else {
                "准备扫描".to_string()
            };
            ui.label(RichText::new(text).size(12.0).color(pal.muted));

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                let busy = self.scanning || self.cleaning;
                ui.add_enabled_ui(!busy, |ui| {
                    if ui::ghost_button(ui, pal, "重新扫描").clicked() {
                        self.start_scan(ctx);
                    }
                });
                ui.add_space(6.0);

                // 删除模式切换
                let trash = self.mode == DeleteMode::Trash;
                let label = if trash { "移入废纸篓" } else { "永久删除" };
                let color = if trash { pal.text } else { pal.red };
                let btn = egui::Button::new(RichText::new(label).size(12.0).color(color))
                    .fill(pal.card)
                    .stroke(egui::Stroke::new(1.0, if trash { pal.border } else { pal.alpha(pal.red, 90) }))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(0.0, 30.0));
                if ui.add(btn).on_hover_text("切换删除方式").clicked() {
                    self.mode = if trash {
                        DeleteMode::Permanent
                    } else {
                        DeleteMode::Trash
                    };
                }
            });
        });

        if self.scanning || self.cleaning {
            ui.add_space(8.0);
            let (done, total) = if self.cleaning {
                (self.clean_done, self.selected_count().max(1))
            } else {
                (self.scan_done, self.scan_total.max(1))
            };
            bar(ui, pal, done as f32 / total as f32, pal.accent, 4.0);
        }

        ui.add_space(12.0);

        // ---------------- 列表 ----------------
        let footer_h = 62.0;
        let list_h = (ui.available_height() - footer_h).max(120.0);

        egui::ScrollArea::vertical()
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut toggle_group: Option<Group> = None;
                let mut toggle_item: Option<usize> = None;

                for group in Group::ALL {
                    let idxs: Vec<usize> = self
                        .items
                        .iter()
                        .enumerate()
                        .filter(|(_, i)| i.group == group)
                        .map(|(i, _)| i)
                        .collect();
                    if idxs.is_empty() {
                        continue;
                    }

                    let group_size: u64 = idxs.iter().map(|i| self.items[*i].size).sum();
                    let all_on = idxs.iter().all(|i| self.items[*i].selected);
                    let collapsed = self.collapsed.contains(&group);

                    // 组头
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 32.0),
                        Sense::click(),
                    );
                    if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(7),
                            pal.tint(pal.border, 0.35),
                        );
                    }
                    let cb = egui::Rect::from_center_size(
                        rect.left_center() + Vec2::new(20.0, 0.0),
                        Vec2::splat(15.0),
                    );
                    paint_check(ui.painter(), pal, cb, all_on, resp.hovered());
                    let chev = egui::Rect::from_center_size(
                        rect.left_center() + Vec2::new(46.0, 0.0),
                        Vec2::splat(11.0),
                    );
                    if collapsed {
                        ui.painter().text(
                            chev.center(),
                            Align2::CENTER_CENTER,
                            "▸",
                            FontId::proportional(10.0),
                            pal.faint,
                        );
                    } else {
                        ui.painter().text(
                            chev.center(),
                            Align2::CENTER_CENTER,
                            "▾",
                            FontId::proportional(10.0),
                            pal.faint,
                        );
                    }
                    ui.painter().text(
                        rect.left_center() + Vec2::new(58.0, 0.0),
                        Align2::LEFT_CENTER,
                        group.label(),
                        FontId::proportional(13.0),
                        pal.text,
                    );
                    ui.painter().text(
                        rect.right_center() + Vec2::new(-12.0, 0.0),
                        Align2::RIGHT_CENTER,
                        human_size(group_size),
                        FontId::new(12.5, FontFamily::Monospace),
                        pal.muted,
                    );
                    ui.painter().text(
                        rect.right_center() + Vec2::new(-80.0, 0.0),
                        Align2::RIGHT_CENTER,
                        format!("{} 项", idxs.len()),
                        FontId::proportional(11.0),
                        pal.faint,
                    );

                    let resp = resp.on_hover_text(
                        RichText::new(group.hint()).size(11.0),
                    );

                    let cb_hit = egui::Rect::from_min_max(
                        rect.left_top(),
                        rect.left_top() + Vec2::new(36.0, rect.height()),
                    );
                    if resp.clicked() {
                        if cb_hit.contains(resp.interact_pointer_pos().unwrap_or(rect.center())) {
                            let target = !all_on;
                            for i in &idxs {
                                self.items[*i].selected = target;
                            }
                        } else {
                            toggle_group = Some(group);
                        }
                    }

                    if collapsed {
                        ui.add_space(2.0);
                        continue;
                    }

                    for i in idxs {
                        let item = &self.items[i];
                        let h = 44.0;
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), h),
                            Sense::click(),
                        );
                        let hovered = resp.hovered();
                        if hovered {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(8),
                                pal.card_hover,
                            );
                        }
                        let cb = egui::Rect::from_center_size(
                            rect.left_center() + Vec2::new(34.0, 0.0),
                            Vec2::splat(16.0),
                        );
                        paint_check(ui.painter(), pal, cb, item.selected, hovered);

                        let icon_rect = egui::Rect::from_center_size(
                            rect.left_center() + Vec2::new(62.0, 0.0),
                            Vec2::splat(15.0),
                        );
                        draw_icon(
                            ui.painter(),
                            icon_rect,
                            if item.kind == TargetKind::DirContents {
                                Icon::Folder
                            } else {
                                Icon::File
                            },
                            pal.faint,
                        );

                        ui.painter().text(
                            rect.left_top() + Vec2::new(80.0, 8.0),
                            Align2::LEFT_TOP,
                            &item.name,
                            FontId::proportional(13.0),
                            pal.text,
                        );

                        let mut sub = if item.kind == TargetKind::Glob {
                            // glob 的 pattern 比展开后的首项更有信息量
                            format!("{}  · 命中 {} 项", item.pattern, item.matched.len())
                        } else {
                            ui::truncate_path(&item.path, 56)
                        };
                        if item.min_age_days > 0 {
                            sub.push_str(&format!("  · 仅 {} 天前", item.min_age_days));
                        }
                        if item.needs_admin {
                            sub.push_str("  · 需授权");
                        }
                        if item.files > 0 {
                            sub.push_str(&format!("  · {} 个文件", item.files));
                        }
                        ui.painter().text(
                            rect.left_top() + Vec2::new(80.0, 25.0),
                            Align2::LEFT_TOP,
                            sub,
                            FontId::new(10.5, FontFamily::Monospace),
                            pal.faint,
                        );

                        let color = if item.size == 0 { pal.faint } else { pal.text };
                        ui.painter().text(
                            rect.right_center() + Vec2::new(-12.0, 0.0),
                            Align2::RIGHT_CENTER,
                            if item.size == 0 {
                                "—".to_string()
                            } else {
                                human_size(item.size)
                            },
                            FontId::new(12.5, FontFamily::Monospace),
                            color,
                        );

                        let resp = if item.note.is_empty() {
                            resp
                        } else {
                            resp.on_hover_text(RichText::new(&item.note).size(11.0))
                        };
                        if resp.clicked() {
                            toggle_item = Some(i);
                        }
                    }
                    ui.add_space(6.0);
                }

                if let Some(g) = toggle_group {
                    if !self.collapsed.remove(&g) {
                        self.collapsed.insert(g);
                    }
                }
                if let Some(i) = toggle_item {
                    self.items[i].selected = !self.items[i].selected;
                }
            });

        // ---------------- 底部操作栏 ----------------
        ui.add_space(8.0);
        ui::divider(ui, pal);
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let mut all = self.items.iter().all(|i| i.selected);
            if ui::check_box(ui, pal, &mut all).clicked() {
                for item in &mut self.items {
                    item.selected = all;
                }
            }
            ui.label(RichText::new("全选").size(12.0).color(pal.muted));

            ui.add_space(10.0);
            ui.label(
                RichText::new(format!(
                    "已选 {} 项 · {}",
                    self.selected_count(),
                    human_size(self.selected_size())
                ))
                .size(12.5)
                .color(pal.text),
            );

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = self.selected_size() > 0 && !self.cleaning && !self.scanning;
                ui.add_enabled_ui(enabled, |ui| {
                    let label = format!("清理所选 ({})", human_size(self.selected_size()));
                    if ui::primary_button(ui, pal, &label).clicked() {
                        let admin = self
                            .items
                            .iter()
                            .filter(|i| i.selected && i.needs_admin)
                            .count();
                        let mut detail = format!(
                            "{} 项将被{}，共 {}。",
                            self.selected_count(),
                            self.mode.label(),
                            human_size(self.selected_size())
                        );
                        if admin > 0 {
                            detail.push_str(&format!(
                                "\n其中 {admin} 项位于 /Library，需要输入管理员密码。"
                            ));
                        }
                        if self.mode == DeleteMode::Permanent {
                            detail.push_str("\n永久删除不可恢复。");
                        }
                        self.confirm = Some(Confirm {
                            title: "确认清理".into(),
                            body: "选中的缓存与日志将被删除，应用下次启动会重新生成。".into(),
                            detail: Some(detail),
                            confirm_label: self.mode.label().to_string(),
                            danger: self.mode == DeleteMode::Permanent,
                        });
                    }
                });
            });
        });

        if let Some(true) = ui::confirm_modal(ctx, pal, &mut self.confirm) {
            self.start_clean(ctx);
        }
    }
}

/// 供外部（概览页）读取的一句话摘要。
pub fn summary(state: &CleanState) -> String {
    if state.scanning {
        format!("扫描中 {}/{}", state.scan_done, state.scan_total)
    } else if state.total_size() == 0 {
        "暂无缓存可清理".to_string()
    } else {
        format!("可清理 {}", human_size(state.total_size()))
    }
}
