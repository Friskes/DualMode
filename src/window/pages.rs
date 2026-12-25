//! Страницы окна.

use crate::theme::{self, Pal};
use crate::widgets::{self, Level, Offer, ic};
use crate::{Page, Window, dialog};
use dualmode::config::{Config, DELAY_MAX, DELAY_MIN, has};
use dualmode::history::{Day, Entry, Mood, What, say};
use dualmode::lang::t;
use dualmode::layout::Mode;
use dualmode::monitors::{Dual, Setup};
use dualmode::{app, autostart, games, journal, tr, wins};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};

const PAGE_W: f32 = 760.0;
const PICTURE_H: f32 = 132.0;
const TILE_H: f32 = 84.0;
const EVENT_H: f32 = 36.0;
const MONTHS: [(&str, &str); 12] = [
    ("January", "января"),
    ("February", "февраля"),
    ("March", "марта"),
    ("April", "апреля"),
    ("May", "мая"),
    ("June", "июня"),
    ("July", "июля"),
    ("August", "августа"),
    ("September", "сентября"),
    ("October", "октября"),
    ("November", "ноября"),
    ("December", "декабря"),
];

fn color(p: &Pal, mode: Mode) -> Color32 {
    if mode == Mode::Desktop { p.accent } else { p.ok }
}

/// С большой буквы; имя программы остаётся как есть.
fn capital(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(c) if !text.ends_with(".exe") => c.to_uppercase().chain(letters).collect(),
        _ => text.into(),
    }
}

/// Название страницы, справа её кнопки.
fn header(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let p = theme::pal(ui);
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(widgets::heavy(title, 20.0, p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
    ui.add_space(12.0);
}

/// Мелкое пояснение; длинное переносится на новую строку.
fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(theme::pal(ui).text3));
}

/// Кнопка, которая сначала переспрашивает; `true` - подтвердили.
fn confirmed(ui: &mut Ui, asking: &mut bool, code: char, tip: &str, action: &str) -> bool {
    if !*asking {
        *asking = widgets::icon_button(ui, code, tip).clicked();
        return false;
    }
    let no = widgets::button(ui, None, t("Cancel", "Отмена"), false).clicked();
    let yes = widgets::button(ui, Some(code), action, true).clicked();
    *asking = !yes && !no;
    yes
}

fn open_now() -> (&'static str, Vec<(String, String)>) {
    (t("Open now", "Открытые сейчас"), wins::programs())
}

/// Меню "Добавить игру": сначала те, которые узнала сама Windows, их не нужно запускать.
fn games_offer() -> Offer {
    let name = |p: &std::path::Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let known: Vec<_> = games::installed().iter().map(|p| (name(p), games::title(p))).collect();
    let names: Vec<String> = known.iter().map(|(exe, _)| exe.clone()).collect();
    let (title, mut open) = open_now();
    open.retain(|(exe, _)| !has(&names, exe));
    vec![(t("Games on this PC", "Игры на этом ПК"), known), (title, open)]
}

/// Что значит выбор режима после загрузки ПК.
fn start_note(dual: &Dual, choice: u32) -> String {
    let (desktop, game) = (dual.label(Mode::Desktop), dual.label(Mode::Game));
    let blurry = tr!(
        "After a start in {} some programs stay blurry in {} until a restart",
        "После загрузки в {} часть программ в {} мылит до перезагрузки",
        dual.spec(Mode::Game).name(),
        dual.spec(Mode::Desktop).name()
    );
    match choice {
        1 => tr!("The PC always starts in {}, programs are sharp", "ПК всегда загружается в {}, программы чёткие", desktop),
        2 => tr!("The PC always starts in {}. {}", "ПК всегда загружается в {}. {}", game, blurry),
        _ => tr!("The PC starts in the mode it was shut down in. {}", "Каким выключили ПК, таким и загрузится. {}", blurry),
    }
}

/// Мониторы рядом, как стоят на столе. Размер - по логическим точкам, поэтому в обоих режимах он одинаковый.
fn picture(ui: &mut Ui, setup: &Setup) {
    let p = theme::pal(ui);
    let mut all: Vec<_> = setup.screens.iter().zip(&setup.infos).collect();
    all.sort_by_key(|(s, _)| s.rect.l);
    let size = |i: usize| {
        let s = all[i].0;
        let k = 96.0 / s.dpi as f32;
        vec2(s.rect.w() as f32 * k, s.rect.h() as f32 * k)
    };
    let gap = 14.0;
    let gaps = gap * all.len().saturating_sub(1) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), PICTURE_H), Sense::hover());
    let tallest = (0..all.len()).map(|i| size(i).y).fold(1.0, f32::max);
    let wide: f32 = (0..all.len()).map(|i| size(i).x).sum();
    let k = (rect.height() / tallest).min((rect.width() - gaps) / wide.max(1.0));
    let painter = ui.painter();
    let mut x = rect.center().x - (wide * k + gaps) / 2.0;
    for (i, (s, about)) in all.iter().enumerate() {
        let body = Rect::from_center_size(pos2(x + size(i).x * k / 2.0, rect.center().y), size(i) * k);
        x = body.right() + gap;
        let (fill, stroke) = match setup.mode().filter(|_| s.dual) {
            Some(m) => (color(p, m).gamma_multiply(if p.dark { 0.14 } else { 0.10 }), Stroke::new(2.0, color(p, m))),
            None => (p.card, Stroke::new(1.0, p.border)),
        };
        painter.rect(body, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
        let name = if about.name.is_empty() { &about.model } else { &about.name };
        let (w, h, hz) = (s.rect.w(), s.rect.h(), about.hz);
        let main = if s.primary { t(", main", ", основной") } else { "" };
        let lines = [
            (-19.0, name.clone(), FontId::new(14.0, theme::semibold()), p.text),
            (1.0, tr!("{}x{}, {:.0} Hz", "{}x{}, {:.0} Гц", w, h, hz), FontId::proportional(12.0), p.text2),
            (18.0, format!("{}%{main}", s.dpi * 100 / 96), FontId::proportional(12.0), p.text3),
        ];
        for (dy, text, font, col) in lines {
            painter.text(body.center() + vec2(0.0, dy), Align2::CENTER_CENTER, text, font, col);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tile {
    /// Этот режим включён.
    On,
    /// Можно включить щелчком.
    Ready,
    /// Включается сейчас.
    Switching,
    /// Включить нельзя: программа в трее закрыта.
    Blocked,
    /// Монитор слушается только своей кнопки.
    ByButton,
}

/// Большая кнопка режима; `true` - по ней щёлкнули.
fn tile(ui: &mut Ui, dual: &Dual, mode: Mode, look: Tile) -> bool {
    let p = theme::pal(ui);
    let sense = if look == Tile::Ready { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), TILE_H), sense);
    let col = color(p, mode);
    let (fill, stroke) = match look {
        Tile::On => (col.gamma_multiply(if p.dark { 0.18 } else { 0.12 }), Stroke::new(2.0, col)),
        Tile::Ready if r.hovered() => (p.hover, Stroke::new(1.0, col)),
        _ => (p.card, Stroke::new(1.0, p.border)),
    };
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(12), fill, stroke, StrokeKind::Inside);
    let fade = |c: Color32| if matches!(look, Tile::Blocked | Tile::ByButton) { c.gamma_multiply(0.45) } else { c };
    let use_for =
        if mode == Mode::Desktop { t("for everything", "для всего") } else { t("for games", "для игр") };
    let s = dual.spec(mode);
    let (title, about) = match s.hz {
        0 => (format!("{}x{}", s.w, s.h), use_for.into()),
        hz => (tr!("{} Hz", "{} Гц", hz), format!("{}x{}, {use_for}", s.w, s.h)),
    };
    let about = match look {
        Tile::Switching => t("Switching...", "Переключаю...").into(),
        Tile::ByButton => t("turns on with the monitor button", "включается кнопкой монитора").into(),
        _ => about,
    };
    let (x, y) = (rect.left() + 82.0, rect.center().y);
    let left = Align2::LEFT_CENTER;
    painter.text(pos2(rect.left() + 22.0, y - 1.0), left, s.name(), FontId::new(32.0, theme::semibold()), fade(col));
    painter.text(pos2(x, y - 11.0), left, title, FontId::new(16.0, theme::semibold()), fade(p.text));
    painter.text(pos2(x, y + 11.0), left, about, FontId::proportional(12.5), fade(p.text2));
    if look == Tile::On {
        let c = pos2(rect.right() - 21.0, rect.top() + 21.0);
        painter.circle_filled(c, 10.0, col);
        widgets::icon(painter, c, ic::CHECK, 11.0, Color32::WHITE);
    }
    look == Tile::Ready && r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn seconds(ms: u32) -> String {
    let (s, tenth) = ((ms + 50) / 1000, (ms + 50) % 1000 / 100);
    tr!("{}.{} s", "{},{} с", s, tenth)
}

/// Строка события журнала; `open` - раскрыта ли она, `None` - раскрывать нечего. `true` - по ней щёлкнули.
fn event(ui: &mut Ui, e: &Entry, open: Option<bool>) -> bool {
    let p = theme::pal(ui);
    let sense = if open.is_some() { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), EVENT_H), sense);
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if open.is_some() && r.hovered() {
        painter.rect_filled(rect, CornerRadius::same(6), p.raised.gamma_multiply(0.6));
    }
    let y = rect.center().y;
    let placed = matches!(e.what, What::Switch { placed: true, .. });
    let (code, col) = match e.mood {
        Mood::Good if placed => (ic::CHECK, p.ok),
        Mood::Notes => (ic::WARN, p.warn),
        Mood::Bad => (ic::ERROR, p.err),
        Mood::Good | Mood::Plain => (ic::INFO, p.text3),
    };
    let font = FontId::proportional(13.0);
    widgets::icon(&painter, pos2(rect.left() + 14.0, y), code, 13.0, col);
    painter.text(pos2(rect.left() + 32.0, y), Align2::LEFT_CENTER, &e.time[..5], font.clone(), p.text2);
    let x = rect.left() + 80.0;
    let mut right = rect.right() - 12.0;
    if let Some(open) = open {
        widgets::icon(&painter, pos2(right - 4.0, y), if open { ic::UP } else { ic::DOWN }, 9.0, p.text3);
        right -= 22.0;
    }
    match &e.what {
        What::Start | What::Exit | What::Event(_) => {
            let text = match &e.what {
                What::Start => t("DualMode started", "DualMode запущен").into(),
                What::Event(text) => capital(&say(text)),
                _ => t("DualMode closed", "DualMode закрыт").into(),
            };
            let col = if e.mood == Mood::Bad { p.text } else { p.text2 };
            painter.text(pos2(x, y), Align2::LEFT_CENTER, text, font, col);
        }
        What::Switch { to, label, by, took, .. } => {
            let to_col = color(p, *to);
            let short = label.split(' ').next().unwrap_or_default().to_string();
            let short = painter.layout_no_wrap(short, FontId::new(12.5, theme::semibold()), to_col);
            let badge = Rect::from_min_size(pos2(x, y - 10.5), vec2(short.size().x.max(20.0) + 14.0, 21.0));
            painter.rect_filled(badge, CornerRadius::same(6), to_col.gamma_multiply(if p.dark { 0.24 } else { 0.16 }));
            painter.galley(badge.center() - short.size() / 2.0, short, to_col);
            painter.text(pos2(badge.right() + 12.0, y), Align2::LEFT_CENTER, capital(&say(by)), font.clone(), p.text);
            if let Some(ms) = took {
                painter.text(pos2(right, y), Align2::RIGHT_CENTER, seconds(*ms), font, p.text2);
            }
            let (text, col) = match e.notes.first() {
                Some(first) if e.notes.len() > 1 => (tr!("{} and {} more", "{} и ещё {}", first, e.notes.len() - 1), col),
                Some(first) => (first.clone(), col),
                None if placed => (t("all windows are in place", "все окна на местах").to_string(), p.text3),
                None => (String::new(), p.text3),
            };
            painter.text(pos2(right - 56.0, y), Align2::RIGHT_CENTER, text, FontId::proportional(12.5), col);
        }
    }
    r.clicked()
}

fn day_title(day: Day) -> String {
    let today = journal::today();
    let month = |m: u16| MONTHS.get(usize::from(m).wrapping_sub(1)).map_or("", |(en, ru)| t(en, ru));
    match journal::days_between(day, today) {
        Some(0) => t("today", "сегодня").into(),
        Some(1) => t("yesterday", "вчера").into(),
        _ if day.0 == today.0 => format!("{} {}", day.2, month(day.1)),
        _ => format!("{} {} {}", day.2, month(day.1), day.0),
    }
}

/// Строки журнала раскрытого события.
fn details(ui: &mut Ui, e: &Entry) {
    let p = theme::pal(ui);
    egui::Frame::new().fill(p.field).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let text = e.lines.join("\n");
        ui.add(egui::Label::new(RichText::new(&text).monospace().color(p.text2)).selectable(true).wrap());
        ui.add_space(4.0);
        if widgets::button(ui, Some(ic::COPY), t("Copy", "Скопировать"), false).clicked() {
            ui.ctx().copy_text(text);
        }
    });
    ui.add_space(6.0);
}

impl Window {
    pub fn page_ui(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt(self.page as u8).auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin { left: 24, right: 24, top: 18, bottom: 8 }).show(ui, |ui| {
                ui.set_width(ui.available_width().min(PAGE_W));
                match self.page {
                    Page::Monitor => self.monitor_page(ui),
                    Page::Settings => self.settings_page(ui),
                    Page::Journal => self.journal_page(ui),
                }
            });
        });
    }

    fn fault_banner(&mut self, ui: &mut Ui) {
        if self.fault.is_empty() {
            return;
        }
        let mut closed = false;
        let close = |ui: &mut Ui| closed = widgets::icon_button(ui, ic::CLOSE, t("Hide", "Скрыть")).clicked();
        widgets::banner(ui, Level::Err, &self.fault, close);
        if closed {
            self.fault.clear();
        }
    }

    fn monitor_page(&mut self, ui: &mut Ui) {
        header(ui, Page::Monitor.title(), |_| ());
        self.fault_banner(ui);
        let (alive, busy, dual) = (self.state.alive, self.state.busy, self.state.setup.dual.clone());
        if !alive {
            let mut start = false;
            let text = t(
                "The tray program is not running, the mode cannot be switched",
                "Программа в трее не запущена: режим не переключается",
            );
            widgets::banner(ui, Level::Err, text, |ui| {
                start = widgets::button(ui, Some(ic::PLAY), t("Start", "Запустить"), true).clicked();
            });
            if start && let Err(e) = autostart::start() {
                self.fault = tr!("It did not start: {}", "Не запустилась: {}", e);
            }
        } else if dual.is_none() && !busy {
            let text = t(
                "No dual mode monitor found yet. If yours has two modes, switch it once with the button on the monitor: \
                 the program will remember both",
                "Двухрежимный монитор пока не найден. Если у вашего есть второй режим, включите его один раз кнопкой на \
                 мониторе: программа запомнит оба",
            );
            widgets::banner(ui, Level::Warn, text, |_| ());
        } else if dual.as_ref().is_some_and(|d| d.control.is_none()) {
            let text = t(
                "This monitor does not take commands: switch it with its own button, windows will return to their places. If it \
                 has DDC/CI in its menu, turn it on",
                "Команды этот монитор не принимает: переключайте его кнопкой, окна вернутся на места сами. Если в его меню есть \
                 DDC/CI, включите",
            );
            widgets::banner(ui, Level::Warn, text, |_| ());
        }
        picture(ui, &self.state.setup);
        ui.add_space(16.0);
        if let Some(d) = dual {
            self.tiles(ui, &d);
            if d.control.is_some() {
                self.games_card(ui, &d);
            }
        }
        if let Some(e) = self.history.iter().find(|e| matches!(e.what, What::Switch { .. })) {
            let title = tr!("Last switch: {}", "Последнее переключение: {}", day_title(e.day));
            widgets::card(ui, &title, |ui| event(ui, e, None));
        }
    }

    fn tiles(&mut self, ui: &mut Ui, dual: &Dual) {
        let (alive, busy) = (self.state.alive, self.state.busy);
        let on = if busy { self.before.unwrap_or(dual.mode) } else { dual.mode };
        let look = |m: Mode| match () {
            () if on == m => Tile::On,
            () if busy => Tile::Switching,
            () if dual.control.is_none() => Tile::ByButton,
            () if alive => Tile::Ready,
            () => Tile::Blocked,
        };
        let mut to = None;
        ui.columns(2, |half| {
            for (ui, mode) in half.iter_mut().zip(Mode::ALL) {
                if tile(ui, dual, mode, look(mode)) {
                    to = Some(mode);
                }
            }
        });
        if to.is_some_and(|m| !self.link.switch(m)) {
            self.fault = t("The tray program does not answer", "Программа в трее не ответила").into();
        }
        ui.add_space(12.0);
    }

    fn games_card(&mut self, ui: &mut Ui, dual: &Dual) {
        let (desktop, game) = (dual.label(Mode::Desktop), dual.label(Mode::Game));
        let c = &mut self.config;
        let changed = widgets::card(ui, t("Games", "Игры"), |ui| {
            if c.games.is_empty() {
                let en_ru = ("Add a game or any program that needs", "Добавьте игру или другую программу, ради которой нужен");
                note(ui, &format!("{} {game}", t(en_ru.0, en_ru.1)));
            }
            let mut changed = widgets::programs(ui, "games", &mut c.games, games_offer, dialog::exe);
            ui.add_space(2.0);
            let hint = tr!(
                "{} turns on when a game from the list starts, {} returns when it closes",
                "{} включается вместе с игрой из списка, {} возвращается после неё",
                game,
                desktop
            );
            let label = t("Switch together with the game", "Переключать режим вместе с игрой");
            changed |= widgets::switch_row(ui, label, &hint, &mut c.auto);
            ui.add_enabled_ui(c.auto, |ui| {
                let label = tr!(
                    "After the game closes, return to {} in",
                    "Вернуть {} после закрытия игры через",
                    dual.spec(Mode::Desktop).name()
                );
                let hint = tr!(
                    "If {} was already on before the game, it stays",
                    "Если до игры уже был включён {}, он и останется",
                    dual.spec(Mode::Game).name()
                );
                let step = |ui: &mut Ui| widgets::stepper(ui, &mut c.return_delay, DELAY_MIN, DELAY_MAX, t(" s", " с"));
                changed |= widgets::row(ui, &label, &hint, step).1;
            });
            changed
        });
        if changed {
            self.save();
        }
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        let mut changed = false;
        header(ui, Page::Settings.title(), |ui| {
            let (tip, action) =
                (t("Reset to defaults", "Вернуть настройки по умолчанию"), t("Reset settings", "Сбросить настройки"));
            changed = confirmed(ui, &mut self.asking, ic::RESET, tip, action);
        });
        if changed {
            let old = std::mem::take(&mut self.config);
            let (path, skip) = (old.path, old.skip);
            self.config = Config { path, skip, theme: old.theme, language: old.language, ..Config::default() };
        }
        self.fault_banner(ui);
        let dual = self.state.setup.dual.clone();
        let commanded = dual.as_ref().filter(|d| d.control.is_some());
        let c = &mut self.config;
        widgets::card(ui, t("Program windows", "Окна программ"), |ui| {
            if let Some(d) = commanded {
                let (desktop, game) = (d.spec(Mode::Desktop).name(), d.spec(Mode::Game).name());
                let label = tr!("Hide windows on {} in {}", "Прятать окна {} в {}", d.name, game);
                let hint = tr!(
                    "They are minimized and return to their places in {}",
                    "Они сворачиваются и возвращаются на свои места в {}",
                    desktop
                );
                changed |= widgets::switch_row(ui, &label, &hint, &mut c.hide);
                widgets::separator(ui);
                ui.add_space(4.0);
            }
            ui.label(RichText::new(t("Leave programs alone", "Не трогать программы")).color(theme::pal(ui).text));
            let about = t(
                "Their windows are not minimized or moved. Games from the list are left alone anyway",
                "Их окна не сворачиваются и не двигаются. Игры из списка не трогаются и так",
            );
            note(ui, about);
            changed |= widgets::programs(ui, "exclude", &mut c.exclude, || vec![open_now()], dialog::exe);
        });
        if let Some(d) = commanded.filter(|d| d.profiles) {
            widgets::card(ui, t("Monitor profiles", "Профили монитора"), |ui| {
                let label = t("Load a profile together with the mode", "Включать вместе с режимом свой профиль");
                let hint = t(
                    "A profile is a picture saved in the monitor menu: MyFavorite, Customized Setting",
                    "Профиль - картинка, сохранённая в меню монитора: MyFavorite, Customized Setting",
                );
                changed |= widgets::switch_row(ui, label, hint, &mut c.profiles);
                for m in Mode::ALL.into_iter().filter(|_| c.profiles) {
                    let mut i = c.profile[m as usize] - 1;
                    let items = [t("Profile 1", "Профиль 1"), t("Profile 2", "Профиль 2")];
                    let label = tr!("Profile for {}", "Профиль для {}", d.label(m));
                    changed |= widgets::row(ui, &label, "", |ui| widgets::choice(ui, &mut i, &items)).1.changed();
                    c.profile[m as usize] = i + 1;
                }
            });
        }
        let mut fault = None;
        widgets::card(ui, t("PC startup", "Загрузка ПК"), |ui| {
            if let Err(e) = autostart_row(ui, &mut self.autostart) {
                fault = Some(tr!("Starting with Windows did not change: {}", "Автозапуск не изменился: {}", e.message()));
            }
            if let Some(d) = commanded {
                let (desktop, game) = (d.label(Mode::Desktop), d.label(Mode::Game));
                let items = [t("Last used", "Как был"), &desktop, &game];
                let choice = |ui: &mut Ui| widgets::choice(ui, &mut c.start, &items);
                changed |= widgets::row(ui, t("Mode after startup", "Режим после загрузки"), "", choice).1.changed();
                note(ui, &start_note(d, c.start));
            }
        });
        if changed {
            self.save();
        }
        if let Some(f) = fault {
            self.fault = f;
        }
    }

    fn journal_page(&mut self, ui: &mut Ui) {
        let path = app::journal_path();
        header(ui, Page::Journal.title(), |ui| {
            let clear = t("Clear the log", "Очистить журнал");
            if confirmed(ui, &mut self.asking, ic::TRASH, clear, clear) && std::fs::write(&path, "").is_err() {
                self.fault = t("The log was not cleared", "Журнал не очистился").into();
            }
            if self.asking {
                return;
            }
            if widgets::icon_button(ui, ic::FOLDER, t("Show the log file", "Показать файл журнала")).clicked()
            {
                let _ = std::process::Command::new("explorer.exe").arg("/select,").arg(&path).spawn();
            }
            let mut sel = u32::from(self.only_notes);
            if widgets::choice(ui, &mut sel, &[t("All", "Всё"), t("Problems", "Замечания")]).changed() {
                self.only_notes = sel == 1;
                self.opened = None;
            }
        });
        self.fault_banner(ui);
        let p = theme::pal(ui);
        let shown = |e: &Entry| !self.only_notes || matches!(e.mood, Mood::Notes | Mood::Bad);
        let all: Vec<(usize, &Entry)> = self.history.iter().enumerate().filter(|(_, e)| shown(e)).collect();
        if all.is_empty() {
            let text = if self.only_notes {
                t("No problems", "Замечаний нет")
            } else {
                t("The log is empty", "Журнал пуст")
            };
            ui.add_space(60.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(text).size(14.0).color(p.text3)));
            return;
        }
        let mut clicked = None;
        for day in all.chunk_by(|a, b| a.1.day == b.1.day) {
            widgets::card(ui, &capital(&day_title(day[0].1.day)), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, e) in day {
                    let open = self.opened == Some(*i);
                    if event(ui, e, (e.lines.len() > 1).then_some(open)) {
                        clicked = Some(*i);
                    }
                    if open {
                        details(ui, e);
                    }
                }
            });
        }
        if let Some(i) = clicked {
            self.opened = (self.opened != Some(i)).then_some(i);
        }
    }
}

/// Запуск вместе с Windows. Задачи Планировщика ещё нет - вместо переключателя кнопка, которая её создаёт.
fn autostart_row(ui: &mut Ui, on: &mut Option<bool>) -> windows::core::Result<()> {
    let label = t("Start DualMode with Windows", "Запускать DualMode при входе в Windows");
    match on {
        Some(on) => {
            if widgets::switch_row(ui, label, "", on)
                && let Err(e) = autostart::set(*on)
            {
                *on = !*on;
                return Err(e);
            }
        }
        None => {
            let hint =
                t("Needs administrator rights, Windows will ask once", "Нужны права администратора, Windows спросит один раз");
            let add = |ui: &mut Ui| widgets::button(ui, None, t("Turn on", "Включить"), false).clicked();
            if widgets::row(ui, label, hint, add).1 {
                app::install(true, None)?;
                *on = autostart::is_on();
            }
        }
    }
    Ok(())
}
