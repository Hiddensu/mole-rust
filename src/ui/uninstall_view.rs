//! 应用深度卸载：左列表 + 右残余详情。

use crate::core::human_size;
use crate::core::uninstaller::{self, AppInfo, Residue};
use crate::platform::trash::{admin_delete_many, delete_many, DeleteMode, DeleteReport};
use crate::theme::Palette;
use crate::ui::{self, card, paint_check, Confirm, Toast};
use crossbeam_channel::Receiver;
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Layout, RichText, Sense, TextureHandle, Ui,
    Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Size,
}

pub struct UninstallState {
    pub apps: Vec<AppInfo>,
    pub scanning: bool,
    pub scan_rx: Option<Receiver<Vec<AppInfo>>>,
    pub query: String,
    pub sort: SortBy,
    pub selected: Option<usize>,
    pub residue_rx: Option<Receiver<(PathBuf, Vec<Residue>, bool)>>,
    pub residue_loading: bool,
    pub confirm: Option<Confirm>,
    pub uninstall_rx: Option<Receiver<(PathBuf, Result<DeleteReport, String>)>>,
    pub icons: HashMap<PathBuf, Option<TextureHandle>>,
}

impl Default for UninstallState {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            scanning: false,
            scan_rx: None,
            query: String::new(),
            sort: SortBy::Size,
            selected: None,
            residue_rx: None,
            residue_loading: false,
            confirm: None,
            uninstall_rx: None,
            icons: HashMap::new(),
        }
    }
}

impl UninstallState {
    pub fn start_scan(&mut self, ctx: &egui::Context) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            let apps = uninstaller::scan_apps();
            let _ = tx.send(apps);
        });
        self.scan_rx = Some(rx);
        ctx.request_repaint();
    }

    fn select(&mut self, ctx: &egui::Context, index: usize) {
        self.selected = Some(index);
        let app = self.apps[index].clone();
        if app.residues_loaded {
            return;
        }
        self.residue_loading = true;
        let (tx, rx) = crossbeam_channel::unbounded();
        let path = app.path.clone();
        std::thread::spawn(move || {
            let residues = uninstaller::find_residues(&app);
            let running = uninstaller::is_running(&app);
            let _ = tx.send((path, residues, running));
        });
        self.residue_rx = Some(rx);
        ctx.request_repaint();
    }

    pub fn poll(&mut self, ctx: &egui::Context, toasts: &mut Vec<Toast>) {
        if let Some(rx) = &self.scan_rx {
            if let Ok(apps) = rx.try_recv() {
                let count = apps.len();
                self.apps = apps;
                self.scanning = false;
                self.scan_rx = None;
                toasts.push(Toast::info(format!("已扫描到 {count} 个应用")));
                // 默认选中体积最大的那个
                if let Some(best) = self
                    .apps
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, a)| a.size)
                    .map(|(i, _)| i)
                {
                    self.select(ctx, best);
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
        }

        if let Some(rx) = &self.residue_rx {
            if let Ok((path, residues, running)) = rx.try_recv() {
                if let Some(app) = self.apps.iter_mut().find(|a| a.path == path) {
                    app.residues = residues;
                    app.residues_loaded = true;
                    app.running = running;
                }
                self.residue_loading = false;
                self.residue_rx = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
        }

        if let Some(rx) = &self.uninstall_rx {
            if let Ok((path, result)) = rx.try_recv() {
                match result {
                    Ok(report) => {
                        toasts.push(Toast::success(format!(
                            "已卸载，释放 {}",
                            human_size(report.freed)
                        )));
                        crate::core::log_operation(&format!(
                            "uninstall {:?} freed={}",
                            path, report.freed
                        ));
                        self.apps.retain(|a| a.path != path);
                        self.icons.remove(&path);
                        self.selected = None;
                        if let Some(best) = self
                            .apps
                            .iter()
                            .enumerate()
                            .max_by_key(|(_, a)| a.size)
                            .map(|(i, _)| i)
                        {
                            self.select(ctx, best);
                        }
                    }
                    Err(e) => toasts.push(Toast::error(format!("卸载失败：{e}"))),
                }
                self.uninstall_rx = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
        }
    }

    fn icon_texture(&mut self, ctx: &egui::Context, app: &AppInfo) -> Option<TextureHandle> {
        if let Some(cached) = self.icons.get(&app.path) {
            return cached.clone();
        }
        let handle = app.icon.as_ref().and_then(|icon| {
            if icon.width == 0 || icon.height == 0 {
                return None;
            }
            let expected = (icon.width * icon.height * 4) as usize;
            if icon.rgba.len() < expected {
                return None;
            }
            let img = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            Some(ctx.load_texture(
                format!("app-icon-{}", app.path.display()),
                img,
                egui::TextureOptions::LINEAR,
            ))
        });
        self.icons.insert(app.path.clone(), handle.clone());
        handle
    }

    pub fn show(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context, toasts: &mut Vec<Toast>) {
        if self.apps.is_empty() && !self.scanning {
            self.start_scan(ctx);
        }

        let total_w = ui.available_width();
        let list_w = 330.0_f32.min(total_w * 0.42);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;

            // ---------------- 左：应用列表 ----------------
            ui.allocate_ui_with_layout(
                Vec2::new(list_w, ui.available_height()),
                Layout::top_down(egui::Align::Min),
                |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let edit = egui::TextEdit::singleline(&mut self.query)
                            .hint_text("搜索应用…")
                            .desired_width(ui.available_width() - 4.0);
                        ui.add(edit);
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("排序").size(11.5).color(pal.faint));
                        for (mode, label) in [(SortBy::Size, "体积"), (SortBy::Name, "名称")] {
                            let on = self.sort == mode;
                            let btn = egui::Button::new(
                                RichText::new(label).size(11.5).color(if on {
                                    pal.accent
                                } else {
                                    pal.muted
                                }),
                            )
                            .fill(if on { pal.accent_soft } else { Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(38.0, 22.0));
                            if ui.add(btn).clicked() {
                                self.sort = mode;
                            }
                        }
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} 个", self.filtered().len()))
                                    .size(11.0)
                                    .color(pal.faint),
                            );
                        });
                    });
                    ui.add_space(6.0);

                    if self.scanning {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                            ui.add_space(6.0);
                            ui.label(RichText::new("正在扫描应用…").size(12.0).color(pal.muted));
                        });
                        return;
                    }

                    let filtered = self.filtered();
                    // 先把图标纹理准备好，避免在列表闭包里同时可变/不可变借用 self
                    let mut rows: Vec<(usize, String, PathBuf, u64, Option<TextureHandle>)> =
                        Vec::with_capacity(filtered.len());
                    for i in &filtered {
                        let app = self.apps[*i].clone();
                        let tex = self.icon_texture(ctx, &app);
                        rows.push((*i, app.name, app.path, app.size, tex));
                    }
                    let selected_now = self.selected;
                    let mut pick: Option<usize> = None;

                    egui::ScrollArea::vertical()
                        .id_salt("app-list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (idx, name, path, size, tex) in &rows {
                                let selected = selected_now == Some(*idx);
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 54.0),
                                    Sense::click(),
                                );
                                if selected {
                                    ui.painter().rect_filled(
                                        rect,
                                        CornerRadius::same(9),
                                        pal.accent_soft,
                                    );
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        CornerRadius::same(9),
                                        pal.card_hover,
                                    );
                                }

                                let icon_rect = egui::Rect::from_center_size(
                                    rect.left_center() + Vec2::new(28.0, 0.0),
                                    Vec2::splat(30.0),
                                );
                                match tex {
                                    Some(t) => {
                                        ui.painter().image(
                                            t.id(),
                                            icon_rect,
                                            egui::Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            Color32::WHITE,
                                        );
                                    }
                                    None => {
                                        ui.painter().rect_filled(
                                            icon_rect,
                                            CornerRadius::same(7),
                                            pal.tint(pal.accent, 0.35),
                                        );
                                        let initial: String =
                                            name.chars().take(1).collect();
                                        ui.painter().text(
                                            icon_rect.center(),
                                            Align2::CENTER_CENTER,
                                            initial,
                                            FontId::proportional(15.0),
                                            pal.accent,
                                        );
                                    }
                                }

                                ui.painter().text(
                                    rect.left_top() + Vec2::new(52.0, 12.0),
                                    Align2::LEFT_TOP,
                                    name,
                                    FontId::proportional(13.0),
                                    pal.text,
                                );
                                ui.painter().text(
                                    rect.left_top() + Vec2::new(52.0, 31.0),
                                    Align2::LEFT_TOP,
                                    ui::truncate_path(path, 30),
                                    FontId::new(10.0, FontFamily::Monospace),
                                    pal.faint,
                                );
                                ui.painter().text(
                                    rect.right_center() + Vec2::new(-10.0, 0.0),
                                    Align2::RIGHT_CENTER,
                                    human_size(*size),
                                    FontId::new(11.5, FontFamily::Monospace),
                                    pal.muted,
                                );

                                if resp.clicked() {
                                    pick = Some(*idx);
                                }
                            }
                        });

                    if let Some(i) = pick {
                        self.select(ctx, i);
                    }
                });
            });

            // ---------------- 右：详情 ----------------
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), ui.available_height()),
                Layout::top_down(egui::Align::Min),
                |ui| {
                let Some(idx) = self.selected else {
                    card(pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add_space(60.0);
                            ui.label(
                                RichText::new("从左侧选择一个应用")
                                    .size(13.0)
                                    .color(pal.muted),
                            );
                            ui.add_space(60.0);
                        });
                    });
                    return;
                };
                if idx >= self.apps.len() {
                    return;
                }
                self.detail(ui, pal, ctx, idx, toasts);
            });
        });
    }

    fn filtered(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let mut idxs: Vec<usize> = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                q.is_empty()
                    || a.name.to_lowercase().contains(&q)
                    || a.bundle_id.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        match self.sort {
            SortBy::Name => idxs.sort_by_key(|i| self.apps[*i].name.to_lowercase()),
            SortBy::Size => idxs.sort_by(|a, b| self.apps[*b].size.cmp(&self.apps[*a].size)),
        }
        idxs
    }

    fn detail(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        ctx: &egui::Context,
        idx: usize,
        toasts: &mut Vec<Toast>,
    ) {
        let busy = self.uninstall_rx.is_some();
        let mut do_uninstall = false;
        let mut kill = false;
        let mut reveal: Option<PathBuf> = None;
        let mut toggle_residue: Option<usize> = None;
        let mut set_all: Option<bool> = None;
        let mut keep_prefs = false;

        card(pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let app = &self.apps[idx];

            // 头部
            ui.horizontal(|ui| {
                let (icon_rect, _) =
                    ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                let tex = self.icons.get(&app.path).cloned().flatten();
                match tex {
                    Some(t) => {
                        ui.painter().image(
                            t.id(),
                            icon_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        ui.painter().rect_filled(
                            icon_rect,
                            CornerRadius::same(12),
                            pal.tint(pal.accent, 0.3),
                        );
                    }
                }
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&app.name).size(17.0).color(pal.text).strong());
                        if !app.version.is_empty() {
                            ui::pill(ui, pal, &format!("v{}", app.version), pal.blue);
                        }
                        if app.running {
                            ui::pill(ui, pal, "运行中", pal.green);
                        }
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(if app.bundle_id.is_empty() {
                            "无 Bundle ID"
                        } else {
                            &app.bundle_id
                        })
                        .size(11.0)
                        .family(FontFamily::Monospace)
                        .color(pal.faint),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(ui::truncate_path(&app.path, 62))
                            .size(10.5)
                            .family(FontFamily::Monospace)
                            .color(pal.faint),
                    );
                });
            });

            ui.add_space(14.0);
            ui::divider(ui, pal);
            ui.add_space(12.0);

            // 主程序
            ui.horizontal(|ui| {
                ui.label(RichText::new("主程序").size(12.0).color(pal.muted).strong());
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(human_size(app.size))
                            .size(12.0)
                            .family(FontFamily::Monospace)
                            .color(pal.text),
                    );
                });
            });
            ui.add_space(2.0);
            ui.label(
                RichText::new(ui::truncate_path(&app.path, 70))
                    .size(10.5)
                    .family(FontFamily::Monospace)
                    .color(pal.faint),
            );

            ui.add_space(14.0);

            // 残余文件
            ui.horizontal(|ui| {
                ui.label(RichText::new("关联残余").size(12.0).color(pal.muted).strong());
                let n = app.residues.len();
                ui.label(
                    RichText::new(format!("{n} 项"))
                        .size(11.0)
                        .color(pal.faint),
                );
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if n > 0 {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("保留配置").size(11.0).color(pal.muted),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(egui::Stroke::NONE),
                            )
                            .on_hover_text("只取消勾选偏好设置、容器与应用数据，缓存仍会清理")
                            .clicked()
                        {
                            keep_prefs = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("全选").size(11.0).color(pal.muted),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(egui::Stroke::NONE),
                            )
                            .clicked()
                        {
                            set_all = Some(true);
                        }
                    }
                });
            });
            ui.add_space(6.0);

            if self.residue_loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("正在检索关联文件…").size(11.5).color(pal.muted));
                });
            } else if app.residues.is_empty() {
                ui.label(
                    RichText::new("没有找到残留文件，可以干净地删除。")
                        .size(11.5)
                        .color(pal.faint),
                );
            } else {
                let h = (ui.available_height() - 90.0).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("residue-list")
                    .max_height(h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, r) in app.residues.iter().enumerate() {
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 34.0),
                                Sense::click(),
                            );
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(7),
                                    pal.card_hover,
                                );
                            }
                            let cb = egui::Rect::from_center_size(
                                rect.left_center() + Vec2::new(16.0, 0.0),
                                Vec2::splat(15.0),
                            );
                            paint_check(ui.painter(), pal, cb, r.selected, resp.hovered());
                            ui.painter().text(
                                rect.left_top() + Vec2::new(34.0, 7.0),
                                Align2::LEFT_TOP,
                                &r.label,
                                FontId::proportional(12.0),
                                pal.text,
                            );
                            ui.painter().text(
                                rect.left_top() + Vec2::new(34.0, 21.0),
                                Align2::LEFT_TOP,
                                ui::truncate_path(&r.path, 62),
                                FontId::new(9.5, FontFamily::Monospace),
                                pal.faint,
                            );
                            ui.painter().text(
                                rect.right_center() + Vec2::new(-8.0, 0.0),
                                Align2::RIGHT_CENTER,
                                human_size(r.size),
                                FontId::new(11.0, FontFamily::Monospace),
                                pal.muted,
                            );
                            if resp.clicked() {
                                toggle_residue = Some(i);
                            }
                        }
                    });
            }

            ui.add_space(10.0);
            ui::divider(ui, pal);
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                let total = app.uninstall_total();
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("完整卸载可释放")
                            .size(10.5)
                            .color(pal.faint),
                    );
                    ui.label(
                        RichText::new(human_size(total))
                            .size(15.0)
                            .color(pal.text)
                            .family(FontFamily::Monospace),
                    );
                });
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui::danger_button(ui, pal, "卸载").clicked() {
                            do_uninstall = true;
                        }
                    });
                    ui.add_space(6.0);
                    if ui::ghost_button(ui, pal, "在 Finder 中显示").clicked() {
                        reveal = Some(app.path.clone());
                    }
                    if app.running {
                        ui.add_space(6.0);
                        if ui::ghost_button(ui, pal, "结束进程").clicked() {
                            kill = true;
                        }
                    }
                });
            });
        });

        // ---- 应用交互结果 ----
        if let Some(v) = set_all {
            for r in &mut self.apps[idx].residues {
                r.selected = v;
            }
        }
        if keep_prefs {
            let app = &mut self.apps[idx];
            let keep: Vec<bool> = app.residues.iter().map(|r| app.is_preference(r)).collect();
            for (r, keep) in app.residues.iter_mut().zip(keep) {
                if keep {
                    r.selected = false;
                }
            }
        }
        if let Some(i) = toggle_residue {
            if let Some(r) = self.apps[idx].residues.get_mut(i) {
                r.selected = !r.selected;
            }
        }
        if let Some(p) = reveal {
            crate::platform::macos_priv::reveal_in_finder(&p);
        }
        if kill {
            let app = self.apps[idx].clone();
            if let Err(e) = crate::platform::macos_priv::kill_process_by_name(&app.name) {
                toasts.push(Toast::error(e));
            } else {
                self.apps[idx].running = false;
                toasts.push(Toast::success("已结束进程"));
            }
        }
        if do_uninstall {
            let app = self.apps[idx].clone();
            let residue_total = app.residue_total();
            self.confirm = Some(Confirm {
                title: format!("卸载 {}", app.name),
                body: "主程序与勾选的关联文件将被移入废纸篓，可从废纸篓恢复。".into(),
                detail: Some(format!(
                    "主程序 {}\n关联文件 {}\n合计 {}",
                    human_size(app.size),
                    human_size(residue_total),
                    human_size(app.size + residue_total)
                )),
                confirm_label: "移入废纸篓".into(),
                danger: true,
            });
        }

        if let Some(true) = ui::confirm_modal(ctx, pal, &mut self.confirm) {
            let Some(idx) = self.selected else { return };
            if idx >= self.apps.len() {
                return;
            }
            let app = self.apps[idx].clone();
            let mut paths: Vec<PathBuf> = vec![app.path.clone()];
            paths.extend(app.residues.iter().filter(|r| r.selected).map(|r| r.path.clone()));
            let admin: Vec<PathBuf> = app
                .residues
                .iter()
                .filter(|r| r.selected && r.needs_admin)
                .map(|r| r.path.clone())
                .collect();
            let user: Vec<PathBuf> = paths
                .into_iter()
                .filter(|p| !admin.contains(p))
                .collect();

            let (tx, rx) = crossbeam_channel::unbounded();
            let key = app.path.clone();
            std::thread::spawn(move || {
                let mut report = delete_many(&user, DeleteMode::Trash);
                let admin_result = if admin.is_empty() {
                    Ok(())
                } else {
                    admin_delete_many(&admin)
                };
                let result = match admin_result {
                    Ok(()) => {
                        for p in &admin {
                            let (s, _) = crate::core::walk_size(p);
                            report.freed += s;
                            report.removed += 1;
                        }
                        Ok(report)
                    }
                    Err(e) => Err(e),
                };
                let _ = tx.send((key, result));
            });
            self.uninstall_rx = Some(rx);
            ctx.request_repaint();
        }
    }
}
