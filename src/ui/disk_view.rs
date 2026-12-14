//! 空间分析：目录下钻 + 占比条。

use crate::core::disk_analyzer::{self, DiskMsg, Node};
use crate::core::human_size;
use crate::platform::macos_priv::{open_path, reveal_in_finder};
use crate::platform::trash::{delete_path, DeleteMode};
use crate::theme::Palette;
use crate::ui::{self, card, draw_icon, Confirm, Icon, Toast};
use crossbeam_channel::Receiver;
use egui::{Align2, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense, Ui, Vec2};
use std::path::PathBuf;

pub struct DiskState {
    pub current: PathBuf,
    pub entries: Vec<Node>,
    pub scanning: bool,
    pub rx: Option<Receiver<DiskMsg>>,
    pub progress: (usize, usize),
    pub elapsed_ms: u128,
    pub confirm: Option<Confirm>,
    pub pending_delete: Option<PathBuf>,
}

impl Default for DiskState {
    fn default() -> Self {
        let current = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        Self {
            current,
            entries: Vec::new(),
            scanning: false,
            rx: None,
            progress: (0, 0),
            elapsed_ms: 0,
            confirm: None,
            pending_delete: None,
        }
    }
}

impl DiskState {
    pub fn navigate(&mut self, path: PathBuf, ctx: &egui::Context) {
        if !path.is_dir() {
            return;
        }
        self.current = path;
        self.start_scan(ctx);
    }

    pub fn start_scan(&mut self, ctx: &egui::Context) {
        self.scanning = true;
        self.entries.clear();
        self.progress = (0, 0);
        self.rx = Some(disk_analyzer::spawn_scan(self.current.clone()));
        ctx.request_repaint();
    }

    pub fn poll(&mut self, ctx: &egui::Context, toasts: &mut Vec<Toast>) {
        let Some(rx) = &self.rx else { return };
        let mut finished = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                DiskMsg::Progress { done, total } => self.progress = (done, total),
                DiskMsg::Item(node) => self.entries.push(node),
                DiskMsg::Done { elapsed_ms } => {
                    self.entries.sort_by(|a, b| b.size.cmp(&a.size));
                    self.elapsed_ms = elapsed_ms;
                    self.scanning = false;
                    finished = true;
                    let n = self.entries.len();
                    toasts.push(Toast::info(format!("已分析 {n} 项，用时 {elapsed_ms} ms")));
                }
            }
        }
        if finished {
            self.rx = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(90));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, pal: &Palette, ctx: &egui::Context, toasts: &mut Vec<Toast>) {
        if self.entries.is_empty() && !self.scanning {
            self.start_scan(ctx);
        }

        let mut go: Option<PathBuf> = None;
        let mut rescan = false;

        // ---------------- 面包屑 ----------------
        ui.horizontal(|ui| {
            let crumbs = disk_analyzer::breadcrumb(&self.current);
            let mut shown = 0usize;
            for (i, (name, path)) in crumbs.iter().enumerate() {
                // 太长时只显示后 3 级
                if crumbs.len() > 4 && i + 3 < crumbs.len() {
                    continue;
                }
                if shown > 0 {
                    ui.label(RichText::new("›").size(11.0).color(pal.faint));
                }
                let last = i == crumbs.len() - 1;
                let btn = egui::Button::new(
                    RichText::new(name)
                        .size(12.0)
                        .color(if last { pal.text } else { pal.muted }),
                )
                .fill(egui::Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE)
                .corner_radius(CornerRadius::same(5));
                if ui.add(btn).clicked() && !last {
                    go = Some(path.clone());
                }
                shown += 1;
            }

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::ghost_button(ui, pal, "重新分析").clicked() {
                    rescan = true;
                }
                ui.add_space(4.0);
                if ui::ghost_button(ui, pal, "在 Finder 中打开").clicked() {
                    open_path(&self.current);
                }
                ui.add_space(4.0);
                if ui::icon_button(ui, pal, Icon::ChevronRight, "返回上级").clicked() {
                    if let Some(p) = self.current.parent() {
                        go = Some(p.to_path_buf());
                    }
                }
            });
        });

        ui.add_space(8.0);

        // ---------------- 汇总 ----------------
        let total: u64 = self.entries.iter().map(|e| e.size).sum();
        let max = self.entries.first().map(|e| e.size).unwrap_or(1).max(1);
        let files: u64 = self.entries.iter().map(|e| e.files).sum();

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} · {} 项 · {} 个文件",
                    human_size(total),
                    self.entries.len(),
                    files
                ))
                .size(12.0)
                .color(pal.muted),
            );
            if self.scanning {
                ui.add_space(8.0);
                ui.spinner();
                ui.label(
                    RichText::new(format!("分析中 {}/{}", self.progress.0, self.progress.1))
                        .size(11.0)
                        .color(pal.faint),
                );
            } else if self.elapsed_ms > 0 {
                ui.label(
                    RichText::new(format!("用时 {} ms", self.elapsed_ms))
                        .size(11.0)
                        .color(pal.faint),
                );
            }
        });

        ui.add_space(10.0);

        // ---------------- 列表 ----------------
        let mut enter: Option<PathBuf> = None;
        let mut del: Option<PathBuf> = None;
        let mut reveal: Option<PathBuf> = None;

        let mut rows = self.entries.clone();
        if self.scanning {
            rows.sort_by(|a, b| b.size.cmp(&a.size));
        }
        let series = [pal.accent, pal.blue, pal.green, pal.amber];

        card(pal).show(ui, |ui| {
            // 卡片内容区矩形：进滚动区之前先固定下来。
            // 滚动区内部拿到的 available_width 会被父容器撑大，
            // 直接用会让行背景与占比条越过卡片右边界。
            let inner = ui.max_rect();
            let row_w = inner.width();
            let h = ui.available_height().max(160.0);
            egui::ScrollArea::vertical()
                .id_salt("disk-list")
                .max_height(h)
                .max_width(row_w)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // 双保险：绘制一律裁到卡片内容区，绝不越界。
                    ui.set_clip_rect(inner.intersect(ui.clip_rect()));
                    for (i, node) in rows.iter().enumerate() {
                        let w = ui.available_width().min(row_w);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
                        let ratio = node.size as f32 / max as f32;

                        // 占比背景
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(7),
                            if resp.hovered() {
                                pal.card_hover
                            } else {
                                pal.tint(pal.border, 0.28)
                            },
                        );
                        let color = series[i % series.len()];
                        let bar_w = (rect.width() * ratio).max(2.0);
                        let bar = Rect::from_min_size(rect.min, Vec2::new(bar_w, rect.height()));
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(7), pal.alpha(color, 34));

                        let icon_rect = Rect::from_center_size(
                            rect.left_center() + Vec2::new(20.0, 0.0),
                            Vec2::splat(14.0),
                        );
                        draw_icon(
                            ui.painter(),
                            icon_rect,
                            if node.is_dir { Icon::Folder } else { Icon::File },
                            pal.muted,
                        );

                        ui.painter().text(
                            rect.left_center() + Vec2::new(36.0, 0.0),
                            Align2::LEFT_CENTER,
                            &node.name,
                            FontId::proportional(12.5),
                            pal.text,
                        );

                        // 右侧操作（悬停显示）
                        let x = rect.right_center() - Vec2::new(10.0, 0.0);
                        ui.painter().text(
                            x,
                            Align2::RIGHT_CENTER,
                            human_size(node.size),
                            FontId::new(12.0, FontFamily::Monospace),
                            pal.text,
                        );

                        if resp.hovered() {
                            let btn = Rect::from_center_size(
                                rect.right_center() - Vec2::new(160.0, 0.0),
                                Vec2::splat(22.0),
                            );
                            let sub = ui.interact(
                                btn,
                                egui::Id::unique(("disk-del", i)),
                                Sense::click(),
                            );
                            ui.painter().rect_filled(
                                btn,
                                CornerRadius::same(6),
                                if sub.hovered() {
                                    pal.alpha(pal.red, 40)
                                } else {
                                    pal.alpha(pal.red, 18)
                                },
                            );
                            draw_icon(
                                ui.painter(),
                                Rect::from_center_size(btn.center(), Vec2::splat(11.0)),
                                Icon::Trash,
                                pal.red,
                            );
                            if sub.clicked() {
                                del = Some(node.path.clone());
                            }

                            let btn2 = Rect::from_center_size(
                                rect.right_center() - Vec2::new(186.0, 0.0),
                                Vec2::splat(22.0),
                            );
                            let sub2 = ui.interact(
                                btn2,
                                egui::Id::unique(("disk-reveal", i)),
                                Sense::click(),
                            );
                            ui.painter().rect_filled(
                                btn2,
                                CornerRadius::same(6),
                                if sub2.hovered() {
                                    pal.alpha(pal.blue, 40)
                                } else {
                                    pal.alpha(pal.blue, 16)
                                },
                            );
                            draw_icon(
                                ui.painter(),
                                Rect::from_center_size(btn2.center(), Vec2::splat(11.0)),
                                Icon::Lens,
                                pal.blue,
                            );
                            if sub2.clicked() {
                                reveal = Some(node.path.clone());
                            }
                        }

                        if node.is_dir && resp.clicked() && del.is_none() && reveal.is_none() {
                            enter = Some(node.path.clone());
                        }
                    }

                    if rows.is_empty() && !self.scanning {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("这个目录是空的，或没有读取权限")
                                    .size(12.0)
                                    .color(pal.faint),
                            );
                        });
                    }
                });
        });

        if let Some(p) = enter {
            self.navigate(p, ctx);
        }
        if let Some(p) = reveal {
            reveal_in_finder(&p);
        }
        if let Some(p) = del {
            self.pending_delete = Some(p.clone());
            self.confirm = Some(Confirm {
                title: "移入废纸篓".into(),
                body: "该项目会移入废纸篓，可以随时恢复。".into(),
                detail: Some(p.to_string_lossy().to_string()),
                confirm_label: "移入废纸篓".into(),
                danger: true,
            });
        }

        if let Some(true) = ui::confirm_modal(ctx, pal, &mut self.confirm) {
            if let Some(p) = self.pending_delete.take() {
                match delete_path(&p, DeleteMode::Trash) {
                    Ok(size) => {
                        toasts.push(Toast::success(format!("已释放 {}", human_size(size))));
                        self.start_scan(ctx);
                    }
                    Err(e) => toasts.push(Toast::error(e)),
                }
            }
        }
    }
}
