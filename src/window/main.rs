//! Окно DualMode: режим монитора, настройки и журнал. Процесс живёт, только пока окно открыто, всю работу делает
//! программа в трее.

#![windows_subsystem = "windows"]

mod dialog;
mod link;
mod pages;
mod theme;
mod widgets;

use dualmode::config::Config;
use dualmode::history::{self, Entry};
use dualmode::lang::{self, t};
use dualmode::layout::Mode;
use dualmode::{app, autostart, logo};
use eframe::egui::{self, Align, Layout, Margin, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use link::{Link, State};
use std::sync::Arc;
use widgets::{Tip, ic};
use windows::Win32::Foundation::WAIT_TIMEOUT;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::core::w;

const ICON_SIDE: u32 = 128;
/// Точек в логотипе на боковой панели: вдвое больше места под него, чтобы не мылился и в масштабе 200%.
const LOGO_SIDE: u32 = 60;
const NAV_W: f32 = 196.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Monitor,
    Settings,
    Journal,
}

impl Page {
    const ALL: [Self; 3] = [Self::Monitor, Self::Settings, Self::Journal];

    fn icon(self) -> char {
        match self {
            Self::Monitor => ic::MONITOR,
            Self::Settings => ic::SETTINGS,
            Self::Journal => ic::HISTORY,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Monitor => t("Monitor", "Монитор"),
            Self::Settings => t("Settings", "Настройки"),
            Self::Journal => t("Log", "Журнал"),
        }
    }
}

pub struct Window {
    page: Page,
    logo: egui::TextureHandle,
    link: Link,
    state: State,
    /// Режим до переключения, которое сейчас идёт.
    before: Option<Mode>,
    config: Config,
    history: Vec<Entry>,
    autostart: Option<bool>,
    /// Раскрытое событие журнала.
    opened: Option<usize>,
    only_notes: bool,
    /// Переспрашивает: сброс настроек, очистка журнала.
    asking: bool,
    /// Что не получилось сделать по последнему щелчку.
    fault: String,
}

impl Window {
    fn new(ctx: &egui::Context) -> Self {
        let config = Config::load(&app::config_path());
        theme::install(ctx, config.theme);
        lang::set(config.language);
        let link = Link::new(ctx);
        let state = link.state();
        let logo = egui::ColorImage::from_rgba_unmultiplied([LOGO_SIDE as usize; 2], &logo::rgba(LOGO_SIDE));
        let mut w = Self {
            page: Page::Monitor,
            logo: ctx.load_texture("logo", logo, Default::default()),
            before: state.setup.mode(),
            state,
            link,
            config,
            history: Vec::new(),
            autostart: autostart::is_on(),
            opened: None,
            only_notes: false,
            asking: false,
            fault: String::new(),
        };
        w.read_journal();
        w
    }

    fn read_journal(&mut self) {
        self.history = history::parse(&std::fs::read_to_string(app::journal_path()).unwrap_or_default());
        self.opened = None;
    }

    /// Забирает то, что нашёл фоновый поток.
    fn sync(&mut self) {
        let old = std::mem::replace(&mut self.state, self.link.state());
        if self.state.files[0] != old.files[0] {
            self.config = Config::load(&app::config_path());
            lang::set(self.config.language);
        }
        if self.state.files[..2] != old.files[..2] {
            self.read_journal();
        }
        if !self.state.busy {
            self.before = self.state.setup.mode();
        }
    }

    /// Сохраняет настройки и просит программу в трее их перечитать.
    fn save(&mut self) {
        if !self.config.save() {
            self.fault = t("Could not write dualmode.ini", "Настройки не записались в dualmode.ini").into();
        }
        if let Some(h) = app::running() {
            app::settings_changed(h);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(self.logo.id(), rect, whole, egui::Color32::WHITE);
            ui.label(widgets::heavy("DualMode", 15.5, p.text));
            ui.label(egui::RichText::new(env!("CARGO_PKG_VERSION")).size(11.5).color(p.text3));
        });
        ui.add_space(14.0);
        let bad = self.history.first().is_some_and(|e| e.mood == history::Mood::Bad);
        ui.spacing_mut().item_spacing.y = 2.0;
        for page in Page::ALL {
            let dot = match page {
                Page::Monitor if !self.state.alive => Some(p.err),
                Page::Journal if bad => Some(p.err),
                _ => None,
            };
            if widgets::nav_item(ui, page.icon(), page.title(), self.page == page, dot).clicked() {
                self.page = page;
                self.asking = false;
                self.fault.clear();
            }
        }
        let full = ui.available_rect_before_wrap();
        let foot = Rect::from_min_max(pos2(full.left(), full.bottom() - 42.0), full.max);
        ui.scope_builder(UiBuilder::new().max_rect(foot), |ui| {
            ui.painter().hline(foot.x_range(), foot.top(), Stroke::new(1.0, p.border));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                self.language_choice(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let themes = [
                        (ic::SYSTEM, t("Theme as in Windows", "Тема как в Windows")),
                        (ic::MOON, t("Dark", "Тёмная")),
                        (ic::SUN, t("Light", "Светлая")),
                    ];
                    if widgets::icon_choice(ui, &mut self.config.theme, &themes).changed() {
                        theme::apply(ui.ctx(), self.config.theme);
                        self.save();
                    }
                });
            });
        });
    }

    /// Выбор языка. Выбранный совпал с языком Windows - дальше программа снова следует за ним.
    fn language_choice(&mut self, ui: &mut Ui) {
        let mut chosen = u32::from(lang::is_russian());
        if !widgets::choice_with(ui, &mut chosen, &["EN", "RU"], 13.0).tip("Language / Язык").changed() {
            return;
        }
        let language = if chosen == 1 { lang::RUSSIAN } else { lang::ENGLISH };
        self.config.language = if language == lang::of_windows() { 0 } else { language };
        lang::set(language);
        self.read_journal();
        self.save();
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.sync();
        let p = theme::pal(ui);
        let side = egui::Frame::new().fill(p.side).inner_margin(Margin { left: 10, right: 10, top: 16, bottom: 8 });
        egui::Panel::left("nav")
            .exact_size(NAV_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(side)
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ui, |ui| self.page_ui(ui));
    }
}

/// Второй запуск показывает окно первого и уходит. Первое ещё открывается или уже закрывается - ждёт, чем кончится.
fn is_second() -> bool {
    let Ok(m) = (unsafe { CreateMutexW(None, false, w!("DualModeWindow")) }) else { return app::show_window() };
    for _ in 0..50 {
        if app::show_window() {
            return true;
        }
        if unsafe { WaitForSingleObject(m, 100) } != WAIT_TIMEOUT {
            return false;
        }
    }
    true
}

fn main() {
    if is_second() {
        return;
    }
    let icon = egui::IconData { rgba: logo::rgba(ICON_SIDE), width: ICON_SIDE, height: ICON_SIDE };
    let viewport = egui::ViewportBuilder::default()
        .with_title("DualMode")
        .with_inner_size([860.0, 660.0])
        .with_min_inner_size([800.0, 440.0])
        .with_icon(Arc::new(icon));
    let options = eframe::NativeOptions { viewport, centered: true, renderer: eframe::Renderer::Glow, ..Default::default() };
    let opened = eframe::run_native("DualMode", options, Box::new(|cc| Ok(Box::new(Window::new(&cc.egui_ctx)))));
    if let Err(e) = opened {
        dualmode::journal::open(app::journal_path());
        dualmode::log!(FAILED, history::fill(history::NO_WINDOW, &[&e]));
    }
}
