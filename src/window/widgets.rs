//! Элементы окна: карточка, строка настройки, переключатель, выбор варианта, число со стрелками, список программ, кнопки.

use crate::theme::{self, Pal};
use dualmode::config::has;
use dualmode::lang::t;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Pos2, Rect, Response, RichText, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

/// Значки Segoe MDL2 Assets.
pub mod ic {
    pub const MONITOR: char = '\u{E7F4}';
    pub const SETTINGS: char = '\u{E713}';
    pub const HISTORY: char = '\u{E81C}';
    pub const MOON: char = '\u{E708}';
    pub const SUN: char = '\u{E706}';
    pub const SYSTEM: char = '\u{E770}';
    pub const INFO: char = '\u{E946}';
    pub const WARN: char = '\u{E7BA}';
    pub const ERROR: char = '\u{E783}';
    pub const CHECK: char = '\u{E73E}';
    pub const MINUS: char = '\u{E738}';
    pub const PLUS: char = '\u{E710}';
    pub const CLOSE: char = '\u{E711}';
    pub const FOLDER: char = '\u{ED25}';
    pub const TRASH: char = '\u{E74D}';
    pub const COPY: char = '\u{E8C8}';
    pub const RESET: char = '\u{E7A7}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub const PLAY: char = '\u{E768}';
}

const ROW_H: f32 = 36.0;

pub trait Tip {
    /// Подсказка у элемента, и у отключённого тоже; пустая - без подсказки.
    fn tip(self, text: &str) -> Self;
}

impl Tip for Response {
    fn tip(self, text: &str) -> Self {
        if text.is_empty() {
            return self;
        }
        let shown = || RichText::new(text).size(12.0);
        self.on_hover_text(shown()).on_disabled_hover_text(shown())
    }
}

pub fn icon(painter: &egui::Painter, c: Pos2, code: char, size: f32, color: Color32) {
    painter.text(c, Align2::CENTER_CENTER, code, FontId::new(size, theme::icons()), color);
}

pub fn heavy(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, theme::semibold())).color(color)
}

/// Время хода: виджет видели и прошлым кадром - `secs`, иначе 0, чтобы в первом кадре он сразу стоял на своём месте.
fn anim_secs(ui: &Ui, id: egui::Id, secs: f32) -> f32 {
    let pass = ui.ctx().cumulative_pass_nr();
    let key = id.with("drawn");
    let last = ui.data(|d| d.get_temp::<u64>(key));
    ui.data_mut(|d| d.insert_temp(key, pass));
    if last.is_some_and(|n| n + 1 >= pass) { secs } else { 0.0 }
}

pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = theme::pal(ui);
    let out = egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 12 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(heavy(title, 14.5, p.text));
                ui.add_space(4.0);
            }
            add(ui)
        });
    ui.add_space(12.0);
    out.inner
}

/// Строка настройки: слева название и пояснение, справа элемент. Возвращает отклик названия и то, что вернул `add`.
pub fn row<R>(ui: &mut Ui, label: &str, hint: &str, add: impl FnOnce(&mut Ui) -> R) -> (Response, R) {
    let p = theme::pal(ui);
    let h = if hint.is_empty() { ROW_H } else { ROW_H + 12.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let mut line = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
    let out = add(&mut line);
    let right = line.min_rect().left() - 12.0;
    let mut write = |dy: f32, text: RichText| {
        let y = rect.center().y + dy;
        let at = Rect::from_min_max(pos2(rect.left(), y - 10.0), pos2(right, y + 10.0));
        let mut line = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)));
        line.add(egui::Label::new(text).truncate().sense(Sense::click()))
    };
    let mut name = write(if hint.is_empty() { 0.0 } else { -8.5 }, RichText::new(label).color(p.text));
    if !hint.is_empty() {
        name |= write(8.5, RichText::new(hint).size(11.5).color(p.text3));
    }
    (name, out)
}

/// Строка с переключателем; щелчок по названию тоже переключает. `true` - переключили.
pub fn switch_row(ui: &mut Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    let (name, t) = row(ui, label, hint, |ui| toggle(ui, on));
    if name.clicked() {
        *on = !*on;
    }
    t.changed() || name.clicked()
}

pub fn separator(ui: &mut Ui) {
    let p = theme::pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.border));
}

pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let p = theme::pal(ui);
    let t = ui.ctx().animate_bool_with_time(r.id, *on, anim_secs(ui, r.id, 0.12));
    let off = if r.hovered() { p.hover } else { p.track };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), off.lerp_to_gamma(p.accent, t));
    let c = pos2(egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t), rect.center().y);
    let rad = if r.hovered() { 7.5 } else { 7.0 };
    painter.circle_filled(c + vec2(0.0, 0.7), rad + 0.6, Color32::from_black_alpha(45));
    painter.circle_filled(c, rad, p.knob);
    r
}

/// Выбор одного варианта; `paint` рисует содержимое ячейки.
fn segments(ui: &mut Ui, sel: &mut u32, n: u32, w: f32, paint: impl Fn(&egui::Painter, Rect, u32, Color32)) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(w * n as f32 + 4.0, 28.0), Sense::click());
    let inner = rect.shrink(2.0);
    let hover = r.hover_pos().map(|p| (((p.x - inner.left()) / w).max(0.0) as u32).min(n - 1));
    if let Some(i) = hover.filter(|i| r.clicked() && i != sel) {
        *sel = i;
        r.mark_changed();
    }
    let p = theme::pal(ui);
    let painter = ui.painter();
    let at = |i: f32| Rect::from_min_size(pos2(inner.left() + w * i, inner.top()), vec2(w, inner.height()));
    painter.rect_filled(rect, CornerRadius::same(8), p.field);
    let x = ui.ctx().animate_value_with_time(r.id.with("x"), *sel as f32, anim_secs(ui, r.id, 0.14));
    let (fill, stroke) = if p.dark { (p.raised, Stroke::NONE) } else { (p.card, Stroke::new(1.0, p.border)) };
    painter.rect(at(x), CornerRadius::same(6), fill, stroke, StrokeKind::Inside);
    for i in 0..n {
        paint(painter, at(i as f32), i, if i == *sel || hover == Some(i) { p.text } else { p.text2 });
    }
    r
}

/// Выбор словами; `pad` - поля вокруг самого длинного.
pub fn choice_with(ui: &mut Ui, sel: &mut u32, items: &[&str], pad: f32) -> Response {
    let font = FontId::proportional(12.5);
    let width = |t: &&str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x;
    let widest = items.iter().map(width).fold(0.0, f32::max);
    segments(ui, sel, items.len() as u32, widest + pad, |painter, rect, i, col| {
        painter.text(rect.center(), Align2::CENTER_CENTER, items[i as usize], font.clone(), col);
    })
}

pub fn choice(ui: &mut Ui, sel: &mut u32, items: &[&str]) -> Response {
    choice_with(ui, sel, items, 22.0)
}

pub fn icon_choice(ui: &mut Ui, sel: &mut u32, items: &[(char, &str)]) -> Response {
    let r = segments(ui, sel, items.len() as u32, 29.0, |painter, rect, i, col| {
        icon(painter, rect.center(), items[i as usize].0, 13.0, col);
    });
    let cell = r.hover_pos().map(|p| ((p.x - r.rect.left()) / r.rect.width() * items.len() as f32) as usize);
    r.tip(cell.and_then(|i| items.get(i)).map_or("", |i| i.1))
}

/// Число с кнопками "-" и "+"; зажатая кнопка повторяет.
pub fn stepper(ui: &mut Ui, v: &mut u32, lo: u32, hi: u32, suffix: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(112.0, 28.0), Sense::hover());
    let p = theme::pal(ui);
    let painter = ui.painter().clone();
    painter.rect(rect, CornerRadius::same(7), p.field, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let before = *v;
    let side = vec2(28.0, 28.0);
    let minus = Rect::from_min_size(rect.min, side);
    let plus = Rect::from_min_size(pos2(rect.right() - side.x, rect.top()), side);
    for (cell, up, code) in [(minus, false, ic::MINUS), (plus, true, ic::PLUS)] {
        let id = r.id.with(up);
        let b = ui.interact(cell, id, Sense::click());
        let can = if up { *v < hi } else { *v > lo };
        if b.hovered() && can {
            painter.rect_filled(cell.shrink(3.0), CornerRadius::same(5), p.hover);
        }
        icon(&painter, cell.center(), code, 10.0, if can { p.text2 } else { p.border });
        let key = id.with("next");
        if !(b.is_pointer_button_down_on() && can) {
            ui.data_mut(|d| d.remove::<f64>(key));
            continue;
        }
        let now = ui.input(|i| i.time);
        let next = ui.data(|d| d.get_temp::<f64>(key));
        if next.is_none_or(|t| now >= t) {
            *v = if up { *v + 1 } else { *v - 1 };
            ui.data_mut(|d| d.insert_temp(key, now + if next.is_none() { 0.45 } else { 0.07 }));
        }
        ui.ctx().request_repaint();
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, format!("{v}{suffix}"), FontId::proportional(13.0), p.text);
    *v != before
}

pub fn button(ui: &mut Ui, code: Option<char>, text: &str, accent: bool) -> Response {
    let p = theme::pal(ui);
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.0), p.text);
    let shift = if code.is_some() { 20.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + shift + 24.0, 28.0), Sense::click());
    let hot = r.hovered();
    let (fill, fg, stroke) = if accent {
        (if hot { p.accent.gamma_multiply(1.12) } else { p.accent }, Color32::WHITE, Stroke::NONE)
    } else {
        (if hot { p.hover } else { p.raised }, p.text, Stroke::new(1.0, if hot { p.hover } else { p.border }))
    };
    let fill = if r.is_pointer_button_down_on() { fill.gamma_multiply(0.9) } else { fill };
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(7), fill, stroke, StrokeKind::Inside);
    let x = rect.left() + 12.0;
    if let Some(c) = code {
        icon(painter, pos2(x + 6.0, rect.center().y), c, 12.0, fg);
    }
    painter.galley_with_override_text_color(pos2(x + shift, rect.center().y - g.size().y / 2.0), g, fg);
    r
}

pub fn icon_button(ui: &mut Ui, code: char, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let p = theme::pal(ui);
    if r.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(7), p.hover);
    }
    icon(ui.painter(), rect.center(), code, 14.0, if r.hovered() { p.text } else { p.text2 });
    r.tip(tip)
}

#[derive(Clone, Copy)]
pub enum Level {
    Warn,
    Err,
}

pub fn banner(ui: &mut Ui, level: Level, text: &str, add: impl FnOnce(&mut Ui)) {
    let p = theme::pal(ui);
    let (col, code) = match level {
        Level::Warn => (p.warn, ic::WARN),
        Level::Err => (p.err, ic::ERROR),
    };
    egui::Frame::new()
        .fill(col.gamma_multiply(if p.dark { 0.13 } else { 0.09 }))
        .stroke(Stroke::new(1.0, col.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                ui.label(RichText::new(code).font(FontId::new(14.0, theme::icons())).color(col));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    add(ui);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
                    });
                });
            });
        });
    ui.add_space(12.0);
}

/// Пункт боковой панели; `dot` - точка внимания справа.
pub fn nav_item(ui: &mut Ui, code: char, label: &str, selected: bool, dot: Option<Color32>) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let p = theme::pal(ui);
    let painter = ui.painter();
    let (sel, hov) = if p.dark {
        (Color32::from_rgb(44, 46, 51), Color32::from_rgb(36, 37, 41))
    } else {
        (Color32::WHITE, Color32::from_rgb(224, 227, 232))
    };
    if selected {
        painter.rect_filled(rect, CornerRadius::same(6), sel);
        let bar = Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), vec2(3.0, 16.0));
        painter.rect_filled(bar, CornerRadius::same(2), p.accent);
    } else if r.hovered() {
        painter.rect_filled(rect, CornerRadius::same(6), hov);
    }
    let y = rect.center().y;
    icon(painter, pos2(rect.left() + 20.0, y), code, 15.0, if selected { p.accent } else { p.text2 });
    let col = if selected || r.hovered() { p.text } else { p.text2 };
    painter.text(pos2(rect.left() + 40.0, y), Align2::LEFT_CENTER, label, FontId::proportional(13.5), col);
    if let Some(c) = dot {
        painter.circle_filled(pos2(rect.right() - 12.0, y), 3.5, c);
    }
    r
}

/// Имя программы плашкой с крестиком; `true` - крестик нажали.
fn chip(ui: &mut Ui, p: &Pal, text: &str) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.5), p.text);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 38.0, 28.0), Sense::hover());
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(14), p.field, Stroke::new(1.0, p.border), StrokeKind::Inside);
    painter.galley(pos2(rect.left() + 12.0, rect.center().y - g.size().y / 2.0), g, p.text);
    let cross = Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(18.0, 18.0));
    let id = ui.scope_id().with(("cross", text));
    let r = ui.interact(cross, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if r.hovered() {
        ui.painter().circle_filled(cross.center(), 9.0, p.hover);
    }
    icon(ui.painter(), cross.center(), ic::CLOSE, 8.0, if r.hovered() { p.err } else { p.text3 });
    r.clicked()
}

/// Что предлагает кнопка "Добавить": разделы, в них имена exe и человеческие названия.
pub type Offer = Vec<(&'static str, Vec<(String, String)>)>;

/// Пункт меню во всю ширину: имя и название серым, лишнее обрезается.
fn menu_item(ui: &mut Ui, text: &str, about: &str) -> bool {
    let p = theme::pal(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.hover);
    }
    let mut x = rect.left() + 8.0;
    for (text, size, col) in [(text, 13.0, p.text), (about, 11.5, p.text3)] {
        let text = egui::WidgetText::from(RichText::new(text).size(size).color(col));
        let room = (rect.right() - 8.0 - x).max(0.0);
        let g = text.into_galley(ui, Some(egui::TextWrapMode::Truncate), room, egui::TextStyle::Body);
        let (w, y) = (g.size().x, rect.center().y - g.size().y / 2.0);
        ui.painter().galley(pos2(x, y), g, col);
        x += w + 10.0;
    }
    r.clicked()
}

/// Список программ: плашки и кнопка "Добавить". Её меню собирает `offer`, один раз при открытии, а последний пункт
/// выбирает файл через `browse`. `true` - список изменился.
pub fn programs(
    ui: &mut Ui,
    id: &str,
    list: &mut Vec<String>,
    offer: impl FnOnce() -> Offer,
    browse: impl FnOnce() -> Option<String>,
) -> bool {
    let p = theme::pal(ui);
    let mut gone = None;
    let mut added = None;
    let mut pick = false;
    let new = |exe: &str| !has(list, exe);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.push_id(id, |ui| {
            for (i, exe) in list.iter().enumerate() {
                if chip(ui, p, exe) {
                    gone = Some(i);
                }
            }
            let add = button(ui, Some(ic::PLUS), t("Add", "Добавить"), false);
            let found = add.id.with("found");
            let menu = egui::Popup::menu(&add).show(|ui| {
                let parts = ui.data_mut(|d| d.get_temp_mut_or_insert_with(found, offer).clone());
                ui.set_width(330.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for (title, all) in parts {
                        let mut all = all.into_iter().filter(|(exe, _)| new(exe)).peekable();
                        if all.peek().is_some() {
                            ui.label(RichText::new(title).size(11.5).color(p.text3));
                        }
                        for (exe, title) in all {
                            if menu_item(ui, &exe, &title) {
                                added = Some(exe);
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
                separator(ui);
                let about = t("if it is not in the list", "если программы нет в списке");
                pick = menu_item(ui, t("Choose a file...", "Выбрать файл..."), about);
            });
            if menu.is_none() {
                ui.data_mut(|d| d.remove::<Offer>(found));
            }
        });
    });
    if pick {
        added = browse().filter(|exe| new(exe));
    }
    let changed = gone.is_some() || added.is_some();
    if let Some(i) = gone {
        list.remove(i);
    }
    list.extend(added);
    changed
}
