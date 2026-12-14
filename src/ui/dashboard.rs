//! 概览监控：CPU / 内存 / 磁盘 / 网络 + 系统概况 + 进程榜。

use crate::core::{human_size, split_size};
use crate::platform::macos_priv::kill_process;
use crate::platform::sys_info::{human_rate, human_uptime, HostInfo, Snapshot};
use crate::theme::Palette;
use crate::ui::{self, bar, card, load_color, Toast};
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Pos2, RichText, Sense, Vec2,
};

#[derive(Default)]
pub struct DashboardState {
    pub tick: u64,
}

fn stat_card(
    ui: &mut egui::Ui,
    pal: &Palette,
    w: f32,
    label: &str,
    value: &str,
    unit: &str,
    sub: &str,
    ratio: f32,
    color: Color32,
) {
    ui.allocate_ui_with_layout(
        Vec2::new(w, 100.0),
        Layout::top_down(Align::Min),
        |ui| {
            card(pal).show(ui, |ui| {
                let cw = w - 32.0;
                ui.set_width(cw);

                ui.label(RichText::new(label).size(11.5).color(pal.muted));
                ui.add_space(4.0);

                // 数值 + 单位：手工排版，基线与字号比例可控
                let (rect, _) = ui.allocate_exact_size(Vec2::new(cw, 30.0), Sense::hover());
                let vfont = FontId::new(25.0, FontFamily::Proportional);
                let ufont = FontId::new(11.5, FontFamily::Proportional);
                let vg = ui
                    .painter()
                    .layout_no_wrap(value.to_string(), vfont, pal.text);
                let ug = ui
                    .painter()
                    .layout_no_wrap(unit.to_string(), ufont, pal.muted);
                let vw = vg.size().x;
                let vh = vg.size().y;
                let origin = Pos2::new(rect.left(), rect.bottom() - vh);
                ui.painter().galley(origin, vg, pal.text);
                if !unit.is_empty() {
                    let upos = Pos2::new(origin.x + vw + 3.0, rect.bottom() - ug.size().y - 2.0);
                    ui.painter().galley(upos, ug, pal.muted);
                }

                ui.add_space(6.0);
                bar(ui, pal, ratio, color, 4.0);
                ui.add_space(6.0);
                ui.label(RichText::new(sub).size(11.0).color(pal.faint));
            });
        },
    );
}

fn health_score(snap: &Snapshot) -> (u32, &'static str) {
    let cpu = snap.cpu as f64 / 100.0;
    let mem = snap.mem_ratio() as f64;
    let disk = snap.root_disk().map(|d| d.ratio() as f64).unwrap_or(0.0);

    let mut score = 100.0;
    score -= (cpu * 30.0).min(30.0);
    score -= ((mem - 0.55).max(0.0) * 60.0).min(35.0);
    score -= ((disk - 0.75).max(0.0) * 120.0).min(35.0);
    let score = score.clamp(0.0, 100.0) as u32;

    let label = if score >= 85 {
        "状态优秀"
    } else if score >= 70 {
        "状态良好"
    } else if score >= 50 {
        "略有压力"
    } else {
        "需要清理"
    };
    (score, label)
}

pub fn show(
    ui: &mut egui::Ui,
    pal: &Palette,
    snap: &Snapshot,
    host: &HostInfo,
    state: &mut DashboardState,
    toasts: &mut Vec<Toast>,
) {
    state.tick = state.tick.wrapping_add(1);

    egui::ScrollArea::vertical()
        .id_salt("dashboard")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let gap = 12.0;
            let avail = ui.available_width();
            let w = ((avail - gap * 3.0) / 4.0).max(120.0);

            let (mem_used, mem_unit) = split_size(snap.mem_used);
            let mem_total = human_size(snap.mem_total);
            let (disk_used, disk_unit) = snap
                .root_disk()
                .map(|d| split_size(d.used()))
                .unwrap_or((String::from("0"), String::from("B")));
            let disk_total = snap
                .root_disk()
                .map(|d| human_size(d.total))
                .unwrap_or_else(|| "—".into());

            // 顶部对齐：四张卡片结构相同，horizontal_top 保证上边缘严格齐平。
            // 用默认的 horizontal（垂直居中）会因卡片实际高度的微小差异错位成阶梯。
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                stat_card(
                    ui,
                    pal,
                    w,
                    "处理器",
                    &format!("{:.0}", snap.cpu),
                    "%",
                    &format!("{} 核 · 负载 {:.2}", snap.cores, snap.load1),
                    snap.cpu / 100.0,
                    load_color(pal, snap.cpu / 100.0),
                );

                stat_card(
                    ui,
                    pal,
                    w,
                    "内存",
                    &mem_used,
                    &mem_unit,
                    &format!("共 {} · {:.0}%", mem_total, snap.mem_ratio() * 100.0),
                    snap.mem_ratio(),
                    load_color(pal, snap.mem_ratio()),
                );

                stat_card(
                    ui,
                    pal,
                    w,
                    "磁盘",
                    &disk_used,
                    &disk_unit,
                    &format!("共 {} · 已用", disk_total),
                    snap.root_disk().map(|d| d.ratio()).unwrap_or(0.0),
                    load_color(pal, snap.root_disk().map(|d| d.ratio()).unwrap_or(0.0)),
                );

                let (net_rx_v, net_rx_u) = split_size(snap.net_rx);
                stat_card(
                    ui,
                    pal,
                    w,
                    "网络",
                    &net_rx_v,
                    &format!("{}/s", net_rx_u),
                    &format!("上传 {}", human_rate(snap.net_tx)),
                    (snap.net_rx as f32 / (20.0 * 1024.0 * 1024.0)).clamp(0.0, 1.0),
                    pal.blue,
                );
            });

            ui.add_space(14.0);

            // --- 第二行：系统概况 + 存储卷 ---
            let left_w = (avail - gap) * 0.5;
            let panel_h = 238.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, panel_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        card(pal).show(ui, |ui| {
                            ui.set_width(left_w - 32.0);
                            ui.set_min_height(panel_h - 34.0);
                            ui::section_header(ui, pal, "系统概况", None);
                            ui.add_space(10.0);

                            let (score, score_label) = health_score(snap);
                            let score_color = if score >= 85 {
                                pal.green
                            } else if score >= 70 {
                                pal.amber
                            } else {
                                pal.red
                            };

                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                                let c = rect.center();
                                let r = 23.0;
                                ui.painter()
                                    .circle_stroke(c, r, egui::Stroke::new(5.0, pal.inset));
                                let start = -std::f32::consts::FRAC_PI_2;
                                let end = start + std::f32::consts::TAU * (score as f32 / 100.0);
                                let n = 40;
                                let pts: Vec<Pos2> = (0..=n)
                                    .map(|i| {
                                        let t = start + (end - start) * i as f32 / n as f32;
                                        c + Vec2::new(r * t.cos(), r * t.sin())
                                    })
                                    .collect();
                                if pts.len() > 1 {
                                    ui.painter().add(egui::Shape::line(
                                        pts,
                                        egui::Stroke::new(5.0, score_color),
                                    ));
                                }
                                ui.painter().text(
                                    c,
                                    Align2::CENTER_CENTER,
                                    format!("{score}"),
                                    FontId::proportional(16.0),
                                    pal.text,
                                );

                                ui.add_space(12.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(score_label)
                                            .size(14.0)
                                            .color(score_color)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!("健康评分 {score}/100"))
                                            .size(11.0)
                                            .color(pal.faint),
                                    );
                                });
                            });

                            ui.add_space(14.0);
                            let rows = [
                                ("主机名", host.hostname.clone()),
                                ("机型", host.model.clone()),
                                ("芯片", host.friendly_chip()),
                                (
                                    "系统",
                                    if host.build.is_empty() {
                                        format!("macOS {}", host.os_version)
                                    } else {
                                        format!("macOS {} ({})", host.os_version, host.build)
                                    },
                                ),
                                ("运行时长", human_uptime(snap.uptime)),
                                ("进程数", format!("{}", snap.proc_count)),
                            ];
                            for (k, v) in rows {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(k).size(12.0).color(pal.muted));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(v)
                                                .size(12.0)
                                                .color(pal.text)
                                                .family(FontFamily::Proportional),
                                        );
                                    });
                                });
                                ui.add_space(3.0);
                            }
                        });
                    },
                );

                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, panel_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        card(pal).show(ui, |ui| {
                            ui.set_width(left_w - 32.0);
                            ui.set_min_height(panel_h - 34.0);

                            // APFS 会把同一块盘再挂到 /System/Volumes/Data，去重
                            let volumes: Vec<_> = snap
                                .disks
                                .iter()
                                .filter(|d| !d.mount.starts_with("/System/Volumes"))
                                .collect();

                            ui::section_header(
                                ui,
                                pal,
                                "存储卷",
                                Some(format!("{} 个", volumes.len())),
                            );
                            ui.add_space(10.0);

                            egui::ScrollArea::vertical()
                                .id_salt("volumes")
                                .max_height(140.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for d in &volumes {
                                        ui.horizontal(|ui| {
                                            let title = if !d.name.is_empty() {
                                                d.name.clone()
                                            } else if d.mount == "/" {
                                                "Macintosh HD".to_string()
                                            } else {
                                                d.mount.clone()
                                            };
                                            ui.label(
                                                RichText::new(title)
                                                    .size(12.5)
                                                    .color(pal.text),
                                            )
                                            .on_hover_text(format!(
                                                "{} · {}",
                                                d.mount, d.fs
                                            ));
                                            if d.removable {
                                                ui::pill(ui, pal, "外置", pal.blue);
                                            }
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} / {}",
                                                            human_size(d.used()),
                                                            human_size(d.total)
                                                        ))
                                                        .size(11.0)
                                                        .color(pal.muted)
                                                        .family(FontFamily::Monospace),
                                                    );
                                                },
                                            );
                                        });
                                        bar(ui, pal, d.ratio(), load_color(pal, d.ratio()), 4.0);
                                        ui.add_space(12.0);
                                    }
                                });

                            ui.add_space(6.0);
                            ui::divider(ui, pal);
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "交换 {} / {}",
                                        human_size(snap.swap_used),
                                        human_size(snap.swap_total)
                                    ))
                                    .size(10.5)
                                    .color(pal.faint),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "负载 {:.2} / {:.2} / {:.2}",
                                            snap.load1, snap.load5, snap.load15
                                        ))
                                        .size(10.5)
                                        .color(pal.faint),
                                    );
                                });
                            });
                        });
                    },
                );
            });

            ui.add_space(14.0);

            // --- 第三行：进程 ---
            card(pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui::section_header(
                    ui,
                    pal,
                    "内存占用最高的进程",
                    Some("可强制结束卡死进程".into()),
                );
                ui.add_space(8.0);

                egui::Grid::new("proc-grid")
                    .num_columns(5)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        for p in &snap.procs {
                            ui.label(
                                RichText::new(&p.name)
                                    .size(12.5)
                                    .color(pal.text)
                                    .family(FontFamily::Proportional),
                            );
                            ui.label(
                                RichText::new(format!("{}", p.pid))
                                    .size(11.0)
                                    .color(pal.faint)
                                    .family(FontFamily::Monospace),
                            );
                            ui.label(
                                RichText::new(format!("{:.0}%", p.cpu))
                                    .size(11.0)
                                    .color(pal.faint)
                                    .family(FontFamily::Monospace),
                            );
                            ui.label(
                                RichText::new(human_size(p.mem))
                                    .size(11.5)
                                    .color(pal.muted)
                                    .family(FontFamily::Monospace),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let btn =
                                    egui::Button::new(RichText::new("结束").size(11.0).color(pal.red))
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(egui::Stroke::new(1.0, pal.alpha(pal.red, 70)))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(46.0, 21.0));
                                if ui.add(btn).clicked() {
                                    match kill_process(p.pid) {
                                        Ok(_) => {
                                            toasts.push(Toast::success(format!("已结束 {}", p.name)))
                                        }
                                        Err(e) => toasts.push(Toast::error(e)),
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
            });

            ui.add_space(8.0);
        });
}
