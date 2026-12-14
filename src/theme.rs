//! 全局主题：调色板、字体、样式。
//!
//! 设计取向：低饱和中性底色 + 单一琥珀色强调色，圆角卡片、1px 柔和描边，
//! 尽量贴近 macOS 原生设置面板的质感。

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, Style, TextStyle, Visuals};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::Dark => "深色",
            Self::Light => "浅色",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub inset: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub green: Color32,
    pub red: Color32,
    pub amber: Color32,
    pub blue: Color32,
}

fn c(rgb: u32) -> Color32 {
    Color32::from_rgb(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}

fn a(rgb: u32, alpha: u8) -> Color32 {
    let base = c(rgb);
    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha)
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: c(0x0F_1115),
            sidebar: c(0x12_151A),
            card: c(0x17_1B21),
            card_hover: c(0x1E_232B),
            inset: c(0x0B_0D11),
            border: c(0x23_2A33),
            border_strong: c(0x2F_3843),
            text: c(0xE7_EAF0),
            muted: c(0x8A_93A1),
            faint: c(0x5A_6371),
            accent: c(0xF2_A33C),
            accent_soft: a(0xF2_A33C, 0x26),
            green: c(0x4E_D2A4),
            red: c(0xF0_615C),
            amber: c(0xF2_B33C),
            blue: c(0x6F_A8FF),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: c(0xF4_F5F7),
            sidebar: c(0xEB_EDF0),
            card: c(0xFF_FFFF),
            card_hover: c(0xF6_F7F9),
            inset: c(0xEC_EEF2),
            border: c(0xDF_E3E8),
            border_strong: c(0xCB_D1D9),
            text: c(0x1A_1D22),
            muted: c(0x6B_7380),
            faint: c(0x98_A0AC),
            accent: c(0xD9_7F_14),
            accent_soft: a(0xD9_7F_14, 0x1F),
            green: c(0x12_9A_6B),
            red: c(0xD2_3B_33),
            amber: c(0xB9_7C_0F),
            blue: c(0x2C_6B_DA),
        }
    }

    /// 给任意颜色套一个透明度，用于柔和底色。
    pub fn alpha(&self, color: Color32, alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    }

    /// 在 bg 上叠一层极淡的强调色，用作选中态背景。
    pub fn tint(&self, color: Color32, factor: f32) -> Color32 {
        let f = factor.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (a as f32 * (1.0 - f) + b as f32 * f) as u8;
        Color32::from_rgb(
            mix(self.card.r(), color.r()),
            mix(self.card.g(), color.g()),
            mix(self.card.b(), color.b()),
        )
    }
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    ctx.set_theme(if p.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });

    let mut style = Style::default();
    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.dark_mode = p.dark;
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = p.inset;
    v.faint_bg_color = p.tint(p.border, 0.5);
    v.override_text_color = Some(p.text);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.amber;
    v.error_fg_color = p.red;

    v.widgets.noninteractive.bg_fill = p.card;
    v.widgets.noninteractive.weak_bg_fill = p.card;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    v.widgets.inactive.bg_fill = p.card;
    v.widgets.inactive.weak_bg_fill = p.card;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    v.widgets.hovered.bg_fill = p.card_hover;
    v.widgets.hovered.weak_bg_fill = p.card_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    v.widgets.hovered.fg_stroke = Stroke::new(1.2, p.text);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);

    v.widgets.active.bg_fill = p.card_hover;
    v.widgets.active.weak_bg_fill = p.card_hover;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.2, p.text);
    v.widgets.active.corner_radius = CornerRadius::same(8);

    v.widgets.open.bg_fill = p.card_hover;
    v.widgets.open.weak_bg_fill = p.card_hover;
    v.widgets.open.bg_stroke = Stroke::new(1.0, p.border_strong);
    v.widgets.open.corner_radius = CornerRadius::same(8);

    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;
    style.animation_time = 0.10;

    style.text_styles = [
        (TextStyle::Heading, FontId::new(21.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
    ]
    .into();

    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

/// 用 mmap 读字体：只驻留真正被光栅化到的页，避免把 25MB 的
/// 中文字库整个读进堆（这对常驻内存影响很大）。
fn map_font(path: &str) -> Option<egui::FontData> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: 系统字体文件在进程生命周期内不会被修改
    let mmap = unsafe { memmap2::Mmap::map(&file).ok()? };
    Some(egui::FontData::from_blob(std::sync::Arc::new(mmap), 0))
}

/// 加载系统中文字体。macOS 自带字体不打包进二进制，启动时按需映射。
pub fn install_fonts(ctx: &egui::Context) {
    use std::sync::Arc;

    let mut fonts = egui::FontDefinitions::default();
    let mut has_ui = false;

    // 界面主字体：SF Pro（可变字重，默认 400 观感最接近系统 UI）
    for path in ["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/SFNSDisplay.ttf"] {
        if let Some(data) = map_font(path) {
            fonts.font_data.insert("sf-pro".to_owned(), Arc::new(data));
            has_ui = true;
            break;
        }
    }

    // 中文字体：冬青黑体（Hiragino Sans GB）字形最干净；退到黑体-简
    for (name, path, index) in [
        ("cjk-hiragino", "/System/Library/Fonts/Hiragino Sans GB.ttc", 0u32),
        ("cjk-heiti", "/System/Library/Fonts/STHeiti Light.ttc", 0u32),
        ("cjk-pingfang", "/System/Library/Fonts/PingFang.ttc", 0u32),
    ] {
        if let Some(mut data) = map_font(path) {
            data.index = index;
            fonts.font_data.insert(name.to_owned(), Arc::new(data));
            if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                let pos = if has_ui { 1 } else { 0 };
                list.insert(pos.min(list.len()), name.to_owned());
            }
            if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
                list.insert(0, name.to_owned());
            }
            break;
        }
    }

    // 等宽字体：Menlo，用于路径与日志
    if let Some(data) = map_font("/System/Library/Fonts/Menlo.ttc") {
        fonts.font_data.insert("menlo".to_owned(), Arc::new(data));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "menlo".to_owned());
        }
    }

    if has_ui {
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "sf-pro".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}
