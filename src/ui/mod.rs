//! UI 公共组件：图标、卡片、按钮、进度条、Toast、确认弹窗。

pub mod clean_view;
pub mod dashboard;
pub mod disk_view;
pub mod optimize_view;
pub mod uninstall_view;

use crate::theme::Palette;
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Painter, Pos2, Rect, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::time::Instant;

// ---------------------------------------------------------------- 图标

/// 图标词汇表：部分图标暂未使用，保留以便扩展
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Dashboard,
    Clean,
    Uninstall,
    Lens,
    Gear,
    Refresh,
    Search,
    Folder,
    File,
    Close,
    Play,
    ChevronRight,
    Trash,
}

fn arc(p: &Painter, c: Pos2, r: f32, a0: f32, a1: f32, stroke: Stroke) {
    let n = 28;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let t = a0 + (a1 - a0) * i as f32 / n as f32;
            c + Vec2::new(r * t.cos(), r * t.sin())
        })
        .collect();
    p.add(Shape::line(pts, stroke));
}

pub fn draw_icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let pt = |x: f32, y: f32| rect.min + Vec2::new(s * x, s * y);
    let w = (s * 0.085).clamp(1.1, 2.0);
    let st = Stroke::new(w, color);
    let r = CornerRadius::same((s * 0.12) as u8);

    match icon {
        Icon::Dashboard => {
            // 注意：pt() 接收的是归一化坐标（0..1），不能传像素值
            let pad = 0.07;
            let cell = (1.0 - pad * 3.0) / 2.0;
            for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let x = pad + i as f32 * (cell + pad);
                let y = pad + j as f32 * (cell + pad);
                p.rect_filled(
                    Rect::from_min_size(pt(x, y), Vec2::splat(s * cell)),
                    CornerRadius::same((s * 0.08) as u8),
                    color,
                );
            }
        }
        Icon::Clean => {
            // 四角星 + 小星
            p.line_segment([pt(0.36, 0.10), pt(0.36, 0.66)], st);
            p.line_segment([pt(0.08, 0.38), pt(0.64, 0.38)], st);
            p.line_segment([pt(0.72, 0.52), pt(0.72, 0.92)], Stroke::new(w * 0.85, color));
            p.line_segment([pt(0.52, 0.72), pt(0.92, 0.72)], Stroke::new(w * 0.85, color));
        }
        Icon::Uninstall | Icon::Trash => {
            p.line_segment([pt(0.14, 0.26), pt(0.86, 0.26)], st);
            p.line_segment([pt(0.38, 0.26), pt(0.40, 0.14)], st);
            p.line_segment([pt(0.62, 0.26), pt(0.60, 0.14)], st);
            p.line_segment([pt(0.40, 0.14), pt(0.60, 0.14)], st);
            let body = Rect::from_min_max(pt(0.22, 0.32), pt(0.78, 0.88));
            p.rect_stroke(body, r, st, StrokeKind::Middle);
            p.line_segment([pt(0.42, 0.46), pt(0.42, 0.74)], Stroke::new(w * 0.8, color));
            p.line_segment([pt(0.58, 0.46), pt(0.58, 0.74)], Stroke::new(w * 0.8, color));
        }
        Icon::Lens | Icon::Search => {
            p.circle_stroke(pt(0.44, 0.44), s * 0.28, st);
            p.line_segment([pt(0.65, 0.65), pt(0.88, 0.88)], Stroke::new(w * 1.15, color));
        }
        Icon::Gear => {
            p.circle_stroke(pt(0.5, 0.5), s * 0.22, st);
            for i in 0..8 {
                let a = std::f32::consts::TAU * i as f32 / 8.0;
                let c = pt(0.5, 0.5);
                p.line_segment(
                    [
                        c + Vec2::new(s * 0.31 * a.cos(), s * 0.31 * a.sin()),
                        c + Vec2::new(s * 0.42 * a.cos(), s * 0.42 * a.sin()),
                    ],
                    Stroke::new(w * 1.1, color),
                );
            }
        }
        Icon::Refresh => {
            let c = pt(0.5, 0.5);
            arc(p, c, s * 0.32, 0.6, 5.2, st);
            let tip = c + Vec2::new(s * 0.32 * 0.6f32.cos(), s * 0.32 * 0.6f32.sin());
            p.line_segment([tip, tip + Vec2::new(s * 0.02, -s * 0.16)], Stroke::new(w * 1.1, color));
            p.line_segment([tip, tip + Vec2::new(s * 0.16, s * 0.06)], Stroke::new(w * 1.1, color));
        }
        Icon::Folder => {
            let body = Rect::from_min_max(pt(0.08, 0.26), pt(0.92, 0.82));
            p.rect_stroke(body, r, st, StrokeKind::Middle);
            p.line_segment([pt(0.08, 0.36), pt(0.42, 0.36)], st);
            p.line_segment([pt(0.42, 0.36), pt(0.48, 0.26)], st);
            p.line_segment([pt(0.48, 0.26), pt(0.08, 0.26)], st);
        }
        Icon::File => {
            let body = Rect::from_min_max(pt(0.22, 0.10), pt(0.78, 0.90));
            p.rect_stroke(body, r, st, StrokeKind::Middle);
            p.line_segment([pt(0.36, 0.42), pt(0.64, 0.42)], Stroke::new(w * 0.8, color));
            p.line_segment([pt(0.36, 0.58), pt(0.64, 0.58)], Stroke::new(w * 0.8, color));
        }
        Icon::Close => {
            p.line_segment([pt(0.22, 0.22), pt(0.78, 0.78)], st);
            p.line_segment([pt(0.78, 0.22), pt(0.22, 0.78)], st);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![pt(0.30, 0.18), pt(0.82, 0.50), pt(0.30, 0.82)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::ChevronRight => {
            p.line_segment([pt(0.36, 0.20), pt(0.66, 0.50)], st);
            p.line_segment([pt(0.66, 0.50), pt(0.36, 0.80)], st);
        }
    }
}

// ---------------------------------------------------------------- 容器

pub fn card(pal: &Palette) -> Frame {
    Frame::NONE
        .fill(pal.card)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
}

pub fn inset(pal: &Palette) -> Frame {
    Frame::NONE
        .fill(pal.inset)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
}

pub fn divider(ui: &mut Ui, pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, pal.border);
}


// ---------------------------------------------------------------- 文本




pub fn section_header(ui: &mut Ui, pal: &Palette, text: &str, right: Option<String>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).size(13.0).color(pal.muted).strong());
        if let Some(r) = right {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(r).size(12.0).color(pal.faint));
            });
        }
    });
}

// ---------------------------------------------------------------- 按钮

pub fn primary_button(ui: &mut Ui, pal: &Palette, text: &str) -> Response {
    let btn = egui::Button::new(RichText::new(text).size(13.0).color(Color32::BLACK).strong())
        .fill(pal.accent)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn)
}

pub fn ghost_button(ui: &mut Ui, pal: &Palette, text: &str) -> Response {
    let btn = egui::Button::new(RichText::new(text).size(13.0).color(pal.text))
        .fill(pal.card)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn)
}

pub fn danger_button(ui: &mut Ui, pal: &Palette, text: &str) -> Response {
    let btn = egui::Button::new(RichText::new(text).size(13.0).color(Color32::WHITE).strong())
        .fill(pal.red)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn)
}

pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, tip: &str) -> Response {
    let size = Vec2::splat(28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if resp.hovered() {
        pal.card_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    let c = if resp.hovered() { pal.text } else { pal.muted };
    draw_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(14.0)),
        icon,
        c,
    );
    resp.on_hover_text(RichText::new(tip).size(11.5))
}

// ---------------------------------------------------------------- 勾选框

pub fn paint_check(p: &Painter, pal: &Palette, rect: Rect, checked: bool, hovered: bool) {
    let cr = CornerRadius::same(4);
    if checked {
        p.rect_filled(rect, cr, pal.accent);
        let c = rect.center();
        p.line_segment(
            [c + Vec2::new(-4.0, 0.0), c + Vec2::new(-1.2, 3.0)],
            Stroke::new(1.6, Color32::BLACK),
        );
        p.line_segment(
            [c + Vec2::new(-1.2, 3.0), c + Vec2::new(4.2, -3.2)],
            Stroke::new(1.6, Color32::BLACK),
        );
    } else {
        p.rect_filled(rect, cr, pal.inset);
        p.rect_stroke(
            rect,
            cr,
            Stroke::new(
                1.0,
                if hovered {
                    pal.border_strong
                } else {
                    pal.border
                },
            ),
            StrokeKind::Inside,
        );
    }
}

pub fn check_box(ui: &mut Ui, pal: &Palette, checked: &mut bool) -> Response {
    let size = 16.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    paint_check(ui.painter(), pal, rect, *checked, resp.hovered());
    resp
}

// ---------------------------------------------------------------- 进度条

pub fn bar(ui: &mut Ui, pal: &Palette, ratio: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let cr = CornerRadius::same((height / 2.0) as u8);
    p.rect_filled(rect, cr, pal.inset);
    let w = (rect.width() * ratio.clamp(0.0, 1.0)).max(if ratio > 0.0 { height } else { 0.0 });
    if w > 0.0 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(w, height));
        p.rect_filled(fill, cr, color);
    }
}

/// 按占用率取色：绿 → 琥珀 → 红
pub fn load_color(pal: &Palette, ratio: f32) -> Color32 {
    if ratio < 0.6 {
        pal.green
    } else if ratio < 0.85 {
        pal.amber
    } else {
        pal.red
    }
}

// ---------------------------------------------------------------- 标签

pub fn pill(ui: &mut Ui, pal: &Palette, text: &str, color: Color32) {
    let font = FontId::proportional(11.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let pad = Vec2::new(7.0, 2.5);
    let size = galley.size() + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(5),
        pal.alpha(color, if pal.dark { 34 } else { 28 }),
    );
    ui.painter()
        .galley(rect.min + pad, galley, color);
}

// ---------------------------------------------------------------- Toast

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born: Instant,
}

impl Toast {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: ToastKind::Info,
            born: Instant::now(),
        }
    }
    pub fn success(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: ToastKind::Success,
            born: Instant::now(),
        }
    }
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: ToastKind::Error,
            born: Instant::now(),
        }
    }
}

pub fn draw_toasts(ctx: &egui::Context, pal: &Palette, toasts: &mut Vec<Toast>) {
    toasts.retain(|t| t.born.elapsed().as_secs_f32() < 4.5);
    if toasts.is_empty() {
        return;
    }
    // 后台任务结束后界面不再重绘，必须自己排下一帧，
    // 否则 Toast 会一直停在屏幕上不淡出。
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    egui::Area::new(egui::Id::unique("toasts"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -80.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                for t in toasts.iter() {
                    let (fg, dot) = match t.kind {
                        ToastKind::Info => (pal.text, pal.blue),
                        ToastKind::Success => (pal.text, pal.green),
                        ToastKind::Error => (pal.text, pal.red),
                    };
                    let fade = {
                        let e = t.born.elapsed().as_secs_f32();
                        if e > 3.8 {
                            (1.0 - (e - 3.8) / 0.7).clamp(0.0, 1.0)
                        } else {
                            1.0
                        }
                    };
                    Frame::NONE
                        .fill(pal.card)
                        .stroke(Stroke::new(1.0, pal.border_strong))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::symmetric(12, 9))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 4],
                            blur: 16,
                            spread: 0,
                            color: Color32::from_black_alpha((70.0 * fade) as u8),
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(
                                    r.center(),
                                    3.5,
                                    pal.alpha(dot, (255.0 * fade) as u8),
                                );
                                ui.label(
                                    RichText::new(&t.text)
                                        .size(12.5)
                                        .color(pal.alpha(fg, (255.0 * fade) as u8)),
                                );
                            });
                        });
                    ui.add_space(6.0);
                }
            });
        });
}

// ---------------------------------------------------------------- 确认弹窗

pub struct Confirm {
    pub title: String,
    pub body: String,
    pub detail: Option<String>,
    pub confirm_label: String,
    pub danger: bool,
}

/// 返回 Some(true) 表示用户点了确认。
pub fn confirm_modal(
    ctx: &egui::Context,
    pal: &Palette,
    confirm: &mut Option<Confirm>,
) -> Option<bool> {
    let Some(c) = confirm.as_ref() else {
        return None;
    };
    let mut result = None;
    let mut open = true;

    let frame = Frame::NONE
        .fill(pal.card)
        .stroke(Stroke::new(1.0, pal.border_strong))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(22));

    let resp = egui::Modal::new(egui::Id::unique("confirm-modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(&c.title).size(16.0).color(pal.text).strong());
            ui.add_space(8.0);
            ui.label(RichText::new(&c.body).size(13.0).color(pal.muted));
            if let Some(d) = &c.detail {
                ui.add_space(10.0);
                inset(pal).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(d)
                            .size(11.5)
                            .family(egui::FontFamily::Monospace)
                            .color(pal.muted),
                    );
                });
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = if c.danger {
                        danger_button(ui, pal, &c.confirm_label)
                    } else {
                        primary_button(ui, pal, &c.confirm_label)
                    };
                    if ok.clicked() {
                        result = Some(true);
                    }
                    ui.add_space(6.0);
                    if ghost_button(ui, pal, "取消").clicked() {
                        result = Some(false);
                    }
                });
            });
        });

    if resp.backdrop_response.clicked() {
        result = Some(false);
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        result = Some(false);
    }
    if result.is_some() {
        open = false;
    }
    if !open {
        *confirm = None;
    }
    result
}

// ---------------------------------------------------------------- 小工具


pub fn truncate_path(path: &std::path::Path, max: usize) -> String {
    let s = path.to_string_lossy().to_string();
    let home = dirs::home_dir()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_default();
    let s = if !home.is_empty() && s.starts_with(&home) {
        format!("~{}", &s[home.len()..])
    } else {
        s
    };
    if s.chars().count() <= max {
        s
    } else {
        let tail: String = s
            .chars()
            .rev()
            .take(max.saturating_sub(2))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("…{tail}")
    }
}
