//! Что происходит с монитором и программой в трее: фоновый поток следит за ними, за настройками и журналом и будит окно,
//! только когда что-то изменилось. Без изменений окно не рисует ни кадра.

use dualmode::app::{self, Command};
use dualmode::config::Config;
use dualmode::layout::Mode;
use dualmode::monitors::{self, Setup};
use dualmode::{known, wins};
use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

const POLL: Duration = Duration::from_millis(250);
const POLL_HIDDEN: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug)]
pub struct State {
    /// Программа в трее запущена и отвечает.
    pub alive: bool,
    /// Идёт переключение.
    pub busy: bool,
    pub setup: Setup,
    /// Когда менялись настройки, журнал и память о мониторах.
    pub files: [Option<SystemTime>; 3],
}

impl State {
    /// `old` - прошлое состояние: память о мониторах перечитывается, если с тех пор изменилась.
    fn read(old: Option<&Self>) -> Self {
        let bits = app::running().and_then(|h| app::ask(h, Command::Status, true));
        let changed = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let files = [app::config_path(), app::journal_path(), app::monitors_path()].map(changed);
        if old.is_none_or(|old| old.files[2] != files[2]) {
            known::open(&app::monitors_path());
        }
        Self { alive: bits.is_some(), busy: bits.is_some_and(|b| b & 1 != 0), setup: monitors::setup(), files }
    }

    /// Для окна всё как было. Мониторы сверяются целиком, с названиями и частотой: они видны на картинке.
    fn looks_like(&self, old: &Self) -> bool {
        let setup = |s: &Self| (s.setup.screens.clone(), s.setup.infos.clone(), s.setup.dual.clone());
        (self.alive, self.busy, self.files) == (old.alive, old.busy, old.files) && setup(self) == setup(old)
    }
}

pub struct Link(Arc<Mutex<State>>);

impl Link {
    /// Впереди оказалась игра из списка - окно закрывается, чтобы не отнимать у неё ни процессор, ни видеокарту.
    pub fn new(ctx: &egui::Context) -> Self {
        let state = Arc::new(Mutex::new(State::read(None)));
        let (shared, ctx) = (state.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (mut config, mut saved) = (Config::default(), None);
            loop {
                let hidden = ctx.input(|i| i.viewport().minimized) == Some(true);
                std::thread::sleep(if hidden { POLL_HIDDEN } else { POLL });
                let old = lock(&shared).clone();
                let new = State::read(Some(&old));
                if new.files[0] != saved {
                    (config, saved) = (Config::load(&app::config_path()), new.files[0]);
                }
                if wins::in_game(&config) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx.request_repaint();
                }
                let mut old = lock(&shared);
                if !new.looks_like(&old) {
                    *old = new;
                    ctx.request_repaint();
                }
            }
        });
        Self(state)
    }

    pub fn state(&self) -> State {
        lock(&self.0).clone()
    }

    /// Просит сменить режим; `false` - программа в трее не ответила.
    pub fn switch(&self, to: Mode) -> bool {
        let command = if to == Mode::Desktop { Command::Desktop } else { Command::Game };
        let sent = app::running().and_then(|h| app::ask(h, command, true)).is_some();
        lock(&self.0).busy |= sent;
        sent
    }
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
