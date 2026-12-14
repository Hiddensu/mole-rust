//! 应用外壳：侧边导航 + 页面路由 + 主题/权限/采样调度。

use crate::platform::macos_priv;
use crate::platform::upstream::{self, SyncStatus, UpstreamInfo};
use crate::platform::sys_info::{Sampler, Snapshot};
use crate::theme::{self, Palette, ThemeMode};
use crate::ui::dashboard::DashboardState;
use crate::ui::disk_view::DiskState;
use crate::ui::optimize_view::OptimizeState;
use crate::ui::uninstall_view::UninstallState;
use crate::ui::{clean_view, dashboard, draw_icon};
use crate::ui::clean_view::CleanState;
use crate::ui::{Icon, Toast};
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, RichText,
    Sense, Stroke, Vec2,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    Clean,
    Uninstall,
    Disk,
    Optimize,
}

impl Page {
    const ALL: [Page; 5] = [
        Page::Dashboard,
        Page::Clean,
        Page::Uninstall,
        Page::Disk,
        Page::Optimize,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "概览监控",
            Self::Clean => "深度清理",
            Self::Uninstall => "应用卸载",
            Self::Disk => "空间分析",
            Self::Optimize => "系统优化",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Dashboard => Icon::Dashboard,
            Self::Clean => Icon::Clean,
            Self::Uninstall => Icon::Uninstall,
            Self::Disk => Icon::Lens,
            Self::Optimize => Icon::Gear,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Dashboard => "概览监控",
            Self::Clean => "深度清理",
            Self::Uninstall => "应用卸载",
            Self::Disk => "空间分析",
            Self::Optimize => "系统优化",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Dashboard => "实时掌握 CPU、内存、磁盘与网络状态",
            Self::Clean => "扫描可再生的缓存与日志，安全释放磁盘空间",
            Self::Uninstall => "连配置、缓存、容器与启动项一并清除",
            Self::Disk => "逐层下钻，看清每一 GB 去了哪里",
            Self::Optimize => "DNS、索引、缓存数据库的一键维护",
        }
    }
}

pub struct MoleApp {
    page: Page,
    theme_mode: ThemeMode,
    resolved_dark: bool,
    pal: Palette,
    sampler: Sampler,
    snap: Snapshot,
    last_sample: Instant,
    fda: bool,
    fda_checked: Instant,
    dash: DashboardState,
    clean: CleanState,
    uninstall: UninstallState,
    disk: DiskState,
    optimize: OptimizeState,
    toasts: Vec<Toast>,
    upstream: Option<UpstreamInfo>,
    upstream_rx: Option<crossbeam_channel::Receiver<Result<UpstreamInfo, String>>>,
    upstream_err: Option<String>,
}

impl MoleApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);

        let theme_mode = load_settings();
        let sys_dark = cc
            .egui_ctx
            .input(|i| i.raw.system_theme)
            .map(|t| t == egui::Theme::Dark)
            .unwrap_or(true);
        let dark = match theme_mode {
            ThemeMode::System => sys_dark,
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
        };
        let pal = if dark { Palette::dark() } else { Palette::light() };
        theme::apply(&cc.egui_ctx, &pal);

        let mut sampler = Sampler::new();
        let snap = sampler.sample();

        // 起始页面：优先命令行参数（mole clean），其次 MOLE_PAGE 环境变量，
        // 两者都便于截图与调试。
        let arg_page = std::env::args().nth(1).unwrap_or_default();
        let env_page = std::env::var("MOLE_PAGE").unwrap_or_default();
        let start = if arg_page.is_empty() { env_page } else { arg_page };
        let page = match start.as_str() {
            "clean" => Page::Clean,
            "uninstall" => Page::Uninstall,
            "disk" | "analyze" => Page::Disk,
            "optimize" => Page::Optimize,
            _ => Page::Dashboard,
        };

        Self {
            page,
            theme_mode,
            resolved_dark: dark,
            pal,
            sampler,
            snap,
            last_sample: Instant::now(),
            fda: macos_priv::has_full_disk_access(),
            fda_checked: Instant::now(),
            dash: DashboardState::default(),
            clean: CleanState::default(),
            uninstall: UninstallState::default(),
            disk: DiskState::default(),
            optimize: OptimizeState::default(),
            toasts: Vec::new(),
            upstream: None,
            upstream_rx: None,
            upstream_err: None,
        }
    }

    /// 后台查一次上游最新 release。
    fn check_upstream(&mut self, ctx: &egui::Context) {
        if self.upstream_rx.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            let _ = tx.send(upstream::check_latest());
        });
        self.upstream_rx = Some(rx);
        ctx.request_repaint();
    }

    fn poll_upstream(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.upstream_rx else { return };
        match rx.try_recv() {
            Ok(Ok(info)) => {
                if info.compare() == SyncStatus::Behind {
                    self.toasts.push(Toast::info(format!(
                        "上游已发布 {}，可在侧边栏查看",
                        info.tag
                    )));
                }
                self.upstream = Some(info);
                self.upstream_err = None;
                self.upstream_rx = None;
            }
            Ok(Err(e)) => {
                self.upstream_err = Some(e);
                self.upstream_rx = None;
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            Err(_) => {
                self.upstream_rx = None;
            }
        }
    }

    fn sync_status(&self) -> SyncStatus {
        match &self.upstream {
            Some(info) => info.compare(),
            None => SyncStatus::Unknown,
        }
    }

    fn set_theme_mode(&mut self, ctx: &egui::Context, mode: ThemeMode) {
        self.theme_mode = mode;
        save_settings(mode);
        let sys_dark = ctx
            .input(|i| i.raw.system_theme)
            .map(|t| t == egui::Theme::Dark)
            .unwrap_or(true);
        let dark = match mode {
            ThemeMode::System => sys_dark,
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
        };
        self.resolved_dark = dark;
        self.pal = if dark { Palette::dark() } else { Palette::light() };
        theme::apply(ctx, &self.pal);
    }

    fn sidebar(&mut self, root: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal;
        egui::Panel::left("sidebar")
            .exact_size(206.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(pal.sidebar).inner_margin(Margin::same(0)))
            .show(root, |ui| {
                // 顶部留出红绿灯位置，并作为窗口拖拽区
                let (drag_rect, drag_resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::drag());
                if drag_resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                let _ = drag_rect;

                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.add_space(2.0);

                        // 品牌
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            let (logo, _) =
                                ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                            ui.painter().rect_filled(
                                logo,
                                CornerRadius::same(8),
                                pal.accent,
                            );
                            // 简笔小鼹鼠：两只眼睛 + 鼻头
                            let c = logo.center();
                            ui.painter().circle_filled(
                                c + Vec2::new(-5.0, -3.0),
                                1.9,
                                Color32::from_rgb(0x1A, 0x14, 0x08),
                            );
                            ui.painter().circle_filled(
                                c + Vec2::new(5.0, -3.0),
                                1.9,
                                Color32::from_rgb(0x1A, 0x14, 0x08),
                            );
                            ui.painter().circle_filled(
                                c + Vec2::new(0.0, 2.0),
                                2.6,
                                Color32::from_rgb(0x1A, 0x14, 0x08),
                            );

                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.add_space(1.0);
                                ui.label(
                                    RichText::new("Mole")
                                        .size(15.0)
                                        .color(pal.text)
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new("for Mac")
                                        .size(9.5)
                                        .color(pal.faint),
                                );
                            });
                        });

                        ui.add_space(22.0);

                        let mut picked = None;
                        for page in Page::ALL {
                            let resp = nav_item(ui, &pal, self.page == page, page.icon(), page.label());
                            if resp.clicked() {
                                picked = Some(page);
                            }
                        }
                        if let Some(p) = picked {
                            self.page = p;
                        }

                        // 底部
                        let footer_h = 132.0;
                        let h = ui.available_height();
                        if h > footer_h {
                            ui.add_space(h - footer_h);
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new("外观")
                                    .size(10.0)
                                    .color(pal.faint),
                            );
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for mode in [ThemeMode::System, ThemeMode::Dark, ThemeMode::Light] {
                                let on = self.theme_mode == mode;
                                let btn = egui::Button::new(
                                    RichText::new(mode.label())
                                        .size(10.5)
                                        .color(if on { pal.text } else { pal.faint }),
                                )
                                .fill(if on { pal.card } else { Color32::TRANSPARENT })
                                .stroke(if on {
                                    Stroke::new(1.0, pal.border)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(0.0, 22.0));
                                if ui.add(btn).clicked() {
                                    self.set_theme_mode(ctx, mode);
                                }
                            }
                        });

                        ui.add_space(10.0);
                        crate::ui::divider(ui, &pal);
                        ui.add_space(8.0);

                        // ---- 上游同步状态 ----
                        let status = self.sync_status();
                        let (dot, label) = match status {
                            SyncStatus::Aligned => (
                                pal.green,
                                format!("上游 V{} 已对齐", upstream::SYNCED_UPSTREAM),
                            ),
                            SyncStatus::Behind => (
                                pal.amber,
                                format!(
                                    "上游 {} 可更新",
                                    self.upstream
                                        .as_ref()
                                        .map(|u| u.version.clone())
                                        .unwrap_or_default()
                                ),
                            ),
                            SyncStatus::Ahead => (
                                pal.blue,
                                format!("本地领先 V{}", upstream::SYNCED_UPSTREAM),
                            ),
                            SyncStatus::Unknown => {
                                if self.upstream_rx.is_some() {
                                    (pal.faint, "正在检查上游…".to_string())
                                } else if self.upstream_err.is_some() {
                                    (pal.faint, "上游检查失败".to_string())
                                } else {
                                    (pal.faint, "点击检查上游".to_string())
                                }
                            }
                        };

                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 22.0),
                            Sense::click(),
                        );
                        if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(6),
                                pal.card_hover,
                            );
                        }
                        ui.painter().circle_filled(
                            rect.left_center() + Vec2::new(18.0, 0.0),
                            3.0,
                            dot,
                        );
                        ui.painter().text(
                            rect.left_center() + Vec2::new(27.0, 0.0),
                            Align2::LEFT_CENTER,
                            &label,
                            FontId::proportional(9.5),
                            pal.muted,
                        );

                        if resp.clicked() {
                            match &self.upstream {
                                Some(u) => crate::platform::open_url(&u.url),
                                None => {
                                    // 没有拿到 release 信息时：先重试，再退到仓库首页
                                    if self.upstream_err.is_some() {
                                        self.upstream_err = None;
                                        self.check_upstream(ctx);
                                    } else {
                                        upstream::open_repo();
                                    }
                                }
                            }
                        }

                        let tip = match &self.upstream {
                            Some(u) => {
                                let mut t = format!(
                                    "{} · {} · 发布于 {}\n",
                                    u.tag,
                                    u.compare().label(),
                                    u.published
                                );
                                for h in &u.highlights {
                                    t.push_str(&format!("· {h}\n"));
                                }
                                t.push_str("\n点击打开 release 页面");
                                t
                            }
                            None => match &self.upstream_err {
                                Some(e) => format!("{e}\n点击重试"),
                                None => "检查 tw93/mole 的最新 release".to_string(),
                            },
                        };
                        let _ = resp.on_hover_text(RichText::new(tip).size(10.5));

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            let source = crate::core::rules::source();
                            let mark = if crate::core::rules::using_user_override() {
                                " · 已覆盖"
                            } else {
                                ""
                            };
                            ui.label(
                                RichText::new(format!(
                                    "v{} · 规则 {}{}",
                                    env!("CARGO_PKG_VERSION"),
                                    crate::core::rules::get().version,
                                    mark
                                ))
                                .size(9.5)
                                .color(pal.faint),
                            )
                            .on_hover_text(
                                RichText::new(format!(
                                    "规则来源：{}\n改这个文件即可生效，不必重新编译",
                                    source
                                ))
                                .size(10.5),
                            );
                        });
                        ui.add_space(12.0);
                    },
                );
            });
    }

    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal;

        // 窗口拖拽条（fullsize content view 下自己实现）。
        // 高度必须盖过 macOS 交通灯所在标题栏（约 28px），否则第一行标题
        // 会被标题栏区域裁掉上半部分。
        let (_, drag) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.add_space(2.0);

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(self.page.title())
                        .size(21.0)
                        .color(pal.text)
                        .strong(),
                );
                ui.add_space(1.0);
                ui.label(
                    RichText::new(self.page.subtitle())
                        .size(11.5)
                        .color(pal.muted),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // 权限状态
                let (dot, text) = if self.fda {
                    (pal.green, "完全磁盘访问已授权")
                } else {
                    (pal.amber, "权限受限")
                };
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(140.0, 22.0), Sense::hover());
                ui.painter().circle_filled(
                    rect.right_center() - Vec2::new(134.0, 0.0),
                    3.2,
                    dot,
                );
                ui.painter().text(
                    rect.right_center() - Vec2::new(126.0, 0.0),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(10.5),
                    pal.muted,
                );
                let _ = resp;

                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("重新采样")
                                .size(11.0)
                                .color(pal.muted),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0, pal.border))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(0.0, 24.0)),
                    )
                    .clicked()
                {
                    self.snap = self.sampler.sample();
                    self.last_sample = Instant::now();
                }
            });
        });
    }

    fn fda_banner(&mut self, ui: &mut egui::Ui) {
        if self.fda {
            return;
        }
        let pal = self.pal;
        Frame::NONE
            .fill(pal.alpha(pal.amber, if pal.dark { 22 } else { 18 }))
            .stroke(Stroke::new(1.0, pal.alpha(pal.amber, 70)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("未获得「完全磁盘访问权限」，部分缓存与容器目录无法读取，扫描结果会不完整。")
                            .size(11.5)
                            .color(pal.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("打开系统设置")
                                        .size(11.0)
                                        .color(Color32::BLACK),
                                )
                                .fill(pal.amber)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(0.0, 22.0)),
                            )
                            .clicked()
                        {
                            macos_priv::open_fda_settings();
                        }
                        ui.add_space(4.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("重新检测").size(11.0).color(pal.muted),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::new(1.0, pal.alpha(pal.amber, 90)))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(0.0, 22.0)),
                            )
                            .clicked()
                        {
                            self.fda = macos_priv::has_full_disk_access();
                            self.fda_checked = Instant::now();
                        }
                    });
                });
            });
        ui.add_space(10.0);
    }
}

impl eframe::App for MoleApp {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        // --- 主题跟随系统 ---
        let sys_dark = ctx
            .input(|i| i.raw.system_theme)
            .map(|t| t == egui::Theme::Dark)
            .unwrap_or(self.resolved_dark);
        let want_dark = match self.theme_mode {
            ThemeMode::System => sys_dark,
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
        };
        if want_dark != self.resolved_dark {
            self.resolved_dark = want_dark;
            self.pal = if want_dark {
                Palette::dark()
            } else {
                Palette::light()
            };
            theme::apply(ctx, &self.pal);
        }

        // --- 采样 ---
        if self.last_sample.elapsed() >= Duration::from_millis(1500) {
            self.snap = self.sampler.sample();
            self.last_sample = Instant::now();
        }
        // --- 权限复查（30s 一次，用户可能刚去开了权限）---
        if self.fda_checked.elapsed() >= Duration::from_secs(30) {
            self.fda = macos_priv::has_full_disk_access();
            self.fda_checked = Instant::now();
        }

        // --- 后台任务轮询 ---
        self.clean.poll(ctx, &mut self.toasts);
        self.uninstall.poll(ctx, &mut self.toasts);
        self.disk.poll(ctx, &mut self.toasts);
        self.optimize.poll(ctx, &mut self.toasts);
        self.poll_upstream(ctx);

        if self.upstream.is_none() && self.upstream_rx.is_none() && self.upstream_err.is_none() {
            self.check_upstream(ctx);
        }

        self.sidebar(root, ctx);

        let pal = self.pal;
        egui::CentralPanel::no_frame()
            .frame(
                Frame::NONE
                    .fill(pal.bg)
                    .inner_margin(Margin {
                        left: 22,
                        right: 22,
                        top: 0,
                        bottom: 18,
                    }),
            )
            .show(root, |ui| {
                self.header(ui, ctx);
                self.fda_banner(ui);

                match self.page {
                    Page::Dashboard => {
                        dashboard::show(
                            ui,
                            &pal,
                            &self.snap,
                            &self.sampler.host,
                            &mut self.dash,
                            &mut self.toasts,
                        );
                    }
                    Page::Clean => {
                        self.clean.show(ui, &pal, ctx, &mut self.toasts);
                    }
                    Page::Uninstall => {
                        self.uninstall.show(ui, &pal, ctx, &mut self.toasts);
                    }
                    Page::Disk => {
                        self.disk.show(ui, &pal, ctx, &mut self.toasts);
                    }
                    Page::Optimize => {
                        self.optimize.show(ui, &pal, ctx, &mut self.toasts);
                    }
                }
            });

        crate::ui::draw_toasts(ctx, &pal, &mut self.toasts);

        // 概览页需要持续刷新进度条
        if self.page == Page::Dashboard {
            ctx.request_repaint_after(Duration::from_millis(400));
        }

        let _ = clean_view::summary(&self.clean);
    }
}

fn nav_item(ui: &mut egui::Ui, pal: &Palette, selected: bool, icon: Icon, label: &str) -> egui::Response {
    let h = 34.0;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width() - 20.0, h), Sense::click());

    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(8), pal.accent_soft);
        let bar = egui::Rect::from_min_size(
            rect.left_top() + Vec2::new(2.0, 9.0),
            Vec2::new(2.5, h - 18.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), pal.accent);
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), pal.card_hover);
    }

    let icon_rect =
        egui::Rect::from_center_size(rect.left_center() + Vec2::new(24.0, 0.0), Vec2::splat(15.0));
    draw_icon(
        p,
        icon_rect,
        icon,
        if selected { pal.accent } else { pal.muted },
    );
    p.text(
        rect.left_center() + Vec2::new(42.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if selected { pal.text } else { pal.muted },
    );
    resp
}

// ---------------------------------------------------------------- 设置持久化

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Settings {
    theme: Option<String>,
}

fn settings_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Library/Application Support/Mole/settings.json"))
}

fn load_settings() -> ThemeMode {
    let Some(path) = settings_path() else {
        return ThemeMode::System;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return ThemeMode::System;
    };
    let Ok(s) = serde_json::from_str::<Settings>(&text) else {
        return ThemeMode::System;
    };
    match s.theme.as_deref() {
        Some("dark") => ThemeMode::Dark,
        Some("light") => ThemeMode::Light,
        _ => ThemeMode::System,
    }
}

fn save_settings(mode: ThemeMode) {
    let Some(path) = settings_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let s = Settings {
        theme: Some(
            match mode {
                ThemeMode::Dark => "dark",
                ThemeMode::Light => "light",
                ThemeMode::System => "system",
            }
            .to_string(),
        ),
    };
    if let Ok(text) = serde_json::to_string_pretty(&s) {
        let _ = std::fs::write(path, text);
    }
}

// 保证 FontFamily 在未直接使用时也不产生未用导入警告
#[allow(unused)]
fn _font_guard() -> FontFamily {
    FontFamily::Proportional
}
