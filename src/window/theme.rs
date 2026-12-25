//! Вид окна: палитры тёмной и светлой темы, шрифты Segoe UI и значки Segoe MDL2 Assets.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Theme, ThemePreference, style,
};
use std::sync::Arc;

pub struct Pal {
    pub dark: bool,
    pub side: Color32,
    pub bg: Color32,
    pub card: Color32,
    pub field: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub accent: Color32,
    pub track: Color32,
    pub knob: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub popup: Color32,
}

pub const DARK: Pal = Pal {
    dark: true,
    side: Color32::from_rgb(26, 27, 30),
    bg: Color32::from_rgb(33, 34, 38),
    card: Color32::from_rgb(42, 44, 48),
    field: Color32::from_rgb(30, 31, 34),
    raised: Color32::from_rgb(56, 58, 64),
    hover: Color32::from_rgb(66, 69, 76),
    border: Color32::from_rgb(53, 55, 61),
    text: Color32::from_rgb(233, 234, 236),
    text2: Color32::from_rgb(168, 172, 180),
    text3: Color32::from_rgb(126, 130, 138),
    accent: Color32::from_rgb(82, 142, 255),
    track: Color32::from_rgb(72, 75, 82),
    knob: Color32::from_rgb(244, 245, 247),
    ok: Color32::from_rgb(67, 181, 129),
    warn: Color32::from_rgb(240, 178, 50),
    err: Color32::from_rgb(240, 78, 78),
    popup: Color32::from_rgb(47, 49, 54),
};

pub const LIGHT: Pal = Pal {
    dark: false,
    side: Color32::from_rgb(233, 235, 239),
    bg: Color32::from_rgb(244, 245, 247),
    card: Color32::from_rgb(255, 255, 255),
    field: Color32::from_rgb(241, 242, 245),
    raised: Color32::from_rgb(228, 230, 235),
    hover: Color32::from_rgb(218, 221, 227),
    border: Color32::from_rgb(222, 225, 230),
    text: Color32::from_rgb(29, 31, 35),
    text2: Color32::from_rgb(88, 94, 102),
    text3: Color32::from_rgb(134, 140, 148),
    accent: Color32::from_rgb(47, 111, 235),
    track: Color32::from_rgb(204, 209, 216),
    knob: Color32::from_rgb(255, 255, 255),
    ok: Color32::from_rgb(46, 159, 94),
    warn: Color32::from_rgb(199, 138, 18),
    err: Color32::from_rgb(217, 54, 62),
    popup: Color32::from_rgb(255, 255, 255),
};

pub fn pal(ui: &egui::Ui) -> &'static Pal {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// Шрифты из папки Windows; какого-то нет - вместо него шрифт egui.
fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let base = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut family = |file: &str, then: &[String]| {
        let mut chain = then.to_vec();
        if let Ok(bytes) = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
            f.font_data.insert(file.into(), Arc::new(egui::FontData::from_owned(bytes)));
            chain.insert(0, file.into());
        }
        chain
    };
    let body = family("segoeui.ttf", &base);
    let heavy = family("seguisb.ttf", &body);
    let glyphs = family("segmdl2.ttf", &base);
    let mono = family("consola.ttf", &base);
    f.families.insert(FontFamily::Proportional, body);
    f.families.insert(FontFamily::Monospace, mono);
    f.families.insert(semibold(), heavy);
    f.families.insert(icons(), glyphs);
    ctx.set_fonts(f);
}

fn style_of(s: &mut egui::Style, p: &Pal) {
    s.text_styles = [
        (TextStyle::Small, FontId::proportional(11.5)),
        (TextStyle::Body, FontId::proportional(13.0)),
        (TextStyle::Button, FontId::proportional(13.0)),
        (TextStyle::Heading, FontId::new(20.0, semibold())),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ]
    .into();
    let sp = &mut s.spacing;
    sp.item_spacing = egui::vec2(8.0, 6.0);
    sp.button_padding = egui::vec2(10.0, 4.0);
    sp.menu_margin = Margin::same(6);
    sp.tooltip_width = 420.0;
    sp.scroll = style::ScrollStyle::floating();
    s.interaction.tooltip_delay = 0.25;
    s.interaction.selectable_labels = false;
    let v = &mut s.visuals;
    *v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.popup;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.menu_corner_radius = CornerRadius::same(8);
    let shade = if p.dark { 120 } else { 38 };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(shade) };
    v.extreme_bg_color = p.field;
    v.selection.bg_fill = p.accent.gamma_multiply(if p.dark { 0.45 } else { 0.3 });
    v.disabled_alpha = 0.42;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (state, fill, stroke) in [
        (&mut w.inactive, p.raised, p.border),
        (&mut w.hovered, p.hover, p.hover),
        (&mut w.active, p.hover, p.accent),
        (&mut w.open, p.hover, p.hover),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = CornerRadius::same(7);
        state.expansion = 0.0;
    }
}

pub fn install(ctx: &egui::Context, choice: u32) {
    fonts(ctx);
    ctx.style_mut_of(Theme::Dark, |s| style_of(s, &DARK));
    ctx.style_mut_of(Theme::Light, |s| style_of(s, &LIGHT));
    apply(ctx, choice);
}

/// Тема egui и рамки окна Windows: 0 - как в Windows, 1 - тёмная, 2 - светлая.
pub fn apply(ctx: &egui::Context, choice: u32) {
    let (ours, frame) = match choice {
        1 => (ThemePreference::Dark, egui::SystemTheme::Dark),
        2 => (ThemePreference::Light, egui::SystemTheme::Light),
        _ => (ThemePreference::System, egui::SystemTheme::SystemDefault),
    };
    ctx.set_theme(ours);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(frame));
}
