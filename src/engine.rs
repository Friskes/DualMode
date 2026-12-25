//! Порядок переключения режима: снимок окон, сворачивание, команда монитору, ожидание, возврат окон.

use crate::config::Config;
use crate::ddc::Switch;
use crate::history::{self, By};
use crate::layout::{self, Layout, Mode, Place, Screen, Show, Win, WinId};
use crate::log;
use crate::monitors::{self, Dual, Setup};
use crate::restore::Restore;
use crate::signals::{SIGNALS, now};
use crate::wins;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

const MINIMIZE_LIMIT: Duration = Duration::from_millis(1000);
const RETURN_LIMIT: u64 = 15000;
/// Обычно к этому времени всё готово. Монитор вернулся, но разрешение чужое или нет соседнего, и столько уже ничего не
/// меняется - так и останется.
const SETTLE_LIMIT: u64 = 6000;
const CALM: u64 = 1000;
/// После сообщения Windows о новых мониторах их имена и режимы бывают готовы не сразу.
const EVENT_LIMIT: u64 = 2000;

pub enum Job {
    /// Включить режим, `None` - другой.
    Switch(Option<Mode>, By),
    /// Раскладка мониторов сменилась сама: кнопка на мониторе, сон, кабель, разрешение в игре.
    Display,
    /// Окна сдвинули или свернули: запомнить, где они теперь.
    Snapshot,
    /// Свёрнутое окно развернули.
    Opened(isize),
    /// Пользователь поменял настройки.
    Config(Config),
    /// Пользователь открыл окно программы: спросить монитор ещё раз, если раньше он не ответил.
    Look,
    Quit,
}

/// Что сообщить главному потоку.
pub enum Event {
    /// Двухрежимный монитор и его масштаб.
    Monitor(Option<Dual>, u32),
    Failed(String),
}

type Size = (i32, i32);

pub struct Engine {
    jobs: Receiver<Job>,
    queue: VecDeque<Job>,
    notify: Box<dyn Fn(Event) + Send>,
    config: Config,
    settled: Setup,
    /// Мониторы стояли иначе, чем в `settled`, и окна после этого ещё не возвращены.
    disturbed: bool,
    /// Последний спокойный снимок: по нему окна возвращаются, если режим сменили кнопкой на мониторе.
    last: Layout,
    saved: [Option<Layout>; 2],
    /// Разрешение рабочего стола в каждом режиме: пользователь мог выбрать не родное.
    sizes: [Option<Size>; 2],
    /// Окна, свёрнутые программой в ещё не законченном переключении.
    hidden: Vec<WinId>,
    /// Окно, которому фокус дала программа, а не пользователь: при возврате в обычный режим он уходит прежнему окну.
    given: Option<WinId>,
    /// Пока возвращались окна, пришло сообщение о мониторах.
    display: bool,
    opened: Vec<isize>,
    /// Окна соседних мониторов, свёрнутые во время смены режима: при открытии они рисуют в чужом масштабе.
    stale: Vec<Place>,
}

impl Engine {
    pub fn new(jobs: Receiver<Job>, notify: Box<dyn Fn(Event) + Send>, config: Config) -> Self {
        let settled = monitors::setup();
        let last = wins::snapshot(&settled.screens, &config);
        log!(START, format!("{} {settled}", env!("CARGO_PKG_VERSION")));
        Self {
            jobs,
            queue: VecDeque::new(),
            notify,
            config,
            settled,
            disturbed: false,
            last,
            saved: [None, None],
            sizes: [None, None],
            hidden: Vec::new(),
            given: None,
            display: false,
            opened: Vec::new(),
            stale: Vec::new(),
        }
    }

    pub fn run(mut self) {
        self.tell(&self.settled);
        self.learn();
        while let Some(job) = self.queue.pop_front().or_else(|| self.jobs.recv().ok()) {
            match job {
                Job::Quit => return,
                Job::Snapshot => self.remember(),
                Job::Opened(h) => self.opened.push(h),
                Job::Config(c) => self.config = c,
                Job::Look if self.is_settled() => self.learn(),
                Job::Look => {}
                Job::Switch(to, by) => {
                    SIGNALS.busy.store(true, Ordering::Relaxed);
                    if let Err(e) = self.switch(to, by) {
                        log!(FAILED, e);
                        (self.notify)(Event::Failed(e));
                    }
                    SIGNALS.busy.store(false, Ordering::Relaxed);
                }
                Job::Display => self.changed_outside(),
            }
            self.cure();
        }
    }

    fn tell(&self, s: &Setup) {
        (self.notify)(Event::Monitor(s.dual.clone(), s.dual_screen().map_or(96, |d| d.dpi)));
    }

    /// Узнаёт о мониторах то, чего ещё не знает, и запоминает их нынешний режим.
    fn learn(&mut self) {
        let news = self.settled.learn();
        if let (Some(m), Some(s)) = (self.settled.mode(), self.settled.dual_screen()) {
            self.sizes[m as usize] = Some((s.rect.w(), s.rect.h()));
        }
        if news {
            self.last.screens.clone_from(&self.settled.screens);
            self.tell(&self.settled);
        }
    }

    /// Пауза, во время которой приходящие задания копятся.
    fn pause(&mut self, ms: u64) {
        match self.jobs.recv_timeout(Duration::from_millis(ms)) {
            Ok(Job::Snapshot) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Job::Display) => self.display = true,
            Ok(Job::Opened(h)) => self.opened.push(h),
            Ok(job) => self.queue.push_back(job),
            Err(RecvTimeoutError::Disconnected) => self.queue.push_back(Job::Quit),
        }
    }

    /// Мониторы стоят так же, как после прошлого переключения.
    fn is_settled(&self) -> bool {
        !self.disturbed && monitors::setup() == self.settled
    }

    /// Снимок берётся, только пока мониторы на своих местах и впереди не игра.
    fn remember(&mut self) {
        if !wins::in_game(&self.config) && self.is_settled() {
            self.keep(wins::snapshot(&self.settled.screens, &self.config));
        }
    }

    fn keep(&mut self, l: Layout) {
        self.last = l;
        SIGNALS.clear_touched();
    }

    /// Мониторы только что изменились, а окна Windows двигает на 0.4 с позже: успеть снять их места заново. Когда окно
    /// разворачивают на весь экран, событий нет, и прежний снимок этого не знает. Кому верить нельзя, тот остаётся.
    fn refresh(&mut self) {
        let mut fresh = wins::snapshot(&self.settled.screens, &self.config);
        if !wins::is_calm(&fresh) {
            return;
        }
        for w in fresh.wins.iter_mut().filter(|w| !wins::is_truthful(w)) {
            if let Some(old) = self.last.find(w.id).filter(|old| old.show == w.show) {
                *w = old.clone();
            }
        }
        self.keep(fresh);
    }

    /// Развёрнутым окнам, которые пережили смену режима свёрнутыми, даёт заново узнать масштаб.
    fn cure(&mut self) {
        for h in std::mem::take(&mut self.opened) {
            let Some(i) = self.stale.iter().position(|p| p.id.hwnd == h) else { continue };
            let place = self.stale.swap_remove(i);
            if let Some(dual) = self.settled.dual_screen() {
                wins::refresh_scale(&place, dual);
            }
        }
    }

    fn settle(&mut self, s: Setup, places: &[Place]) {
        for p in places {
            self.stale.retain(|s| s.id != p.id);
            if !p.dual && p.show == Show::Min {
                self.stale.push(p.clone());
            }
        }
        self.settled = s;
        self.disturbed = false;
        self.hidden.clear();
        self.keep(wins::snapshot(&self.settled.screens, &self.config));
        self.learn();
    }

    /// Возврат прервался: всё остаётся как до переключения, окна вернёт следующее сообщение о мониторах.
    fn give_up(&mut self, before: Setup, shot: Layout) {
        (self.settled, self.last, self.disturbed) = (before, shot, true);
    }

    fn switch(&mut self, to: Option<Mode>, by: By) -> Result<(), String> {
        let start = now();
        let before = monitors::setup();
        let (Some(dual), Some(handle)) = (&before.dual, before.handle()) else { return Err(history::NO_MONITOR.into()) };
        let from = dual.mode;
        let to = to.unwrap_or(from.other());
        if from == to {
            return Ok(());
        }
        let control = dual.control.ok_or(history::ONLY_BUTTON)?;
        SIGNALS.clear_touched();
        let mut shot = wins::snapshot(&before.screens, &self.config);
        log!(SWITCH, to.token(), dual.spec(to), by, shot.wins.len());
        let hide = to == Mode::Game && self.config.hide;
        self.hidden = if hide { shot.to_hide() } else { Vec::new() };
        let still = wins::NoAnimation::start();
        wins::minimize(&self.hidden);
        let profile = self.config.profile_of(to).filter(|_| dual.profiles);
        let command = Switch::prepare(handle, control, profile, to == Mode::Game);
        let stuck = wins::wait_minimized(&self.hidden, MINIMIZE_LIMIT);
        if !stuck.is_empty() {
            log!(STUCK, stuck.join(", "));
        }
        let after = match command.and_then(|c| change(c, &before, dual, to, self.sizes[to as usize])) {
            Ok(after) => after,
            Err(e) => {
                let here = monitors::setup();
                let places = layout::plan(&shot, None, &here.screens, false);
                let active = layout::active(&shot, None, &places);
                let restore = Restore::new(&places, &shot, active, true, self.config.clone()).still(here == before);
                if self.put_back(restore, &here) && here == before {
                    self.settle(before, &[]);
                } else {
                    self.give_up(before, shot);
                    self.queue.push_front(Job::Display);
                }
                return Err(e);
            }
        };
        log!(READY, now() - start, after);
        self.tell(&after);
        let saved = self.saved[to as usize].as_ref();
        let places = layout::plan(&shot, saved, &after.screens, hide);
        let active = pick(&mut self.given, &mut shot, saved, &places);
        self.saved[from as usize] = Some(shot.clone());
        let restore = Restore::new(&places, &shot, active, true, self.config.clone()).still(after.same_main(&before));
        if self.put_back(restore, &after) {
            self.saved[to as usize] = None;
            self.settle(after, &places);
        } else {
            self.give_up(before, shot);
        }
        drop(still);
        Ok(())
    }

    /// Режим сменили кнопкой на мониторе или монитор пропадал: вернуть окна по последнему снимку, кроме тех, которые
    /// пользователь с тех пор двигал сам. Режим прежний - порядок окон и фокус остаются как есть. Второго режима ещё не
    /// видели, а монитор пропал - может быть, он как раз его и включает, поэтому такого ждать дольше.
    fn changed_outside(&mut self) {
        let start = now();
        let unknown = self.settled.dual.is_none();
        let (after, mode) = loop {
            let s = monitors::setup();
            if s == self.settled && (unknown || !self.disturbed) {
                self.disturbed = false;
                return;
            }
            if !self.disturbed {
                self.refresh();
            }
            self.disturbed = true;
            let waited = now() - start;
            let ready = |m: &Mode| s.ready(&self.settled, self.sizes[*m as usize], waited > EVENT_LIMIT);
            if let Some(m) = s.mode().filter(ready) {
                break (s, m);
            }
            if unknown && s.dual.is_none() {
                let gone = |x: &Screen| s.screens.iter().all(|y| y.id != x.id);
                let limit = if self.settled.screens.iter().any(gone) { RETURN_LIMIT } else { EVENT_LIMIT };
                if waited > limit {
                    return self.settle(s, &[]);
                }
                if !self.queue.is_empty() {
                    return self.queue.push_back(Job::Display);
                }
            } else if waited > EVENT_LIMIT || !self.queue.is_empty() {
                return self.tell(&s);
            }
            self.pause(100);
        };
        let (before, mut shot) = (self.settled.clone(), self.last.clone());
        let by_user = |w: &Win| SIGNALS.is_touched(w.id.hwnd) || wins::show_of(w.id) != w.show;
        shot.wins.retain(|w| self.hidden.contains(&w.id) || !by_user(w));
        let from = before.mode().or_else(|| before.mode_of(&after)).filter(|f| *f != mode);
        let saved = from.and_then(|_| self.saved[mode as usize].as_ref());
        let places = layout::plan(&shot, saved, &after.screens, false);
        let ours = from.is_some() || !self.hidden.is_empty();
        let active = if ours { pick(&mut self.given, &mut shot, saved, &places) } else { None };
        let by = if from.is_some() { By::Button } else { By::Returned };
        let label = after.dual.as_ref().map_or(String::new(), |d| d.spec(mode).to_string());
        log!(SWITCH, mode.token(), label, by, shot.wins.len());
        if let Some(from) = from {
            self.saved[from as usize] = Some(shot.clone());
        }
        SIGNALS.clear_touched();
        self.tell(&after);
        let restore = Restore::new(&places, &shot, active, ours, self.config.clone()).still(after.same_main(&before));
        if self.put_back(restore, &after) {
            if from.is_some() {
                self.saved[mode as usize] = None;
            }
            self.settle(after, &places);
        } else {
            self.give_up(before, shot);
        }
    }

    /// Возвращает окна и несколько секунд следит, чтобы система не сдвинула их снова. Новое переключение ждёт, пока
    /// окна встанут на места: иначе оно запомнило бы их в пути. `false` - мониторы за это время сменились ещё раз.
    fn put_back(&mut self, mut restore: Restore, on: &Setup) -> bool {
        while restore.tick() {
            self.pause(30);
            if std::mem::take(&mut self.display) && monitors::setup() != *on {
                self.queue.push_front(Job::Display);
                return false;
            }
            if !self.queue.is_empty() && restore.settled() {
                break;
            }
        }
        restore.report();
        true
    }
}

/// Какому окну отдать фокус. То, которое в прошлый раз выбрала программа, а не пользователь (`given`), активным не
/// считается: вернуть надо окно, с которым он работал.
fn pick(given: &mut Option<WinId>, shot: &mut Layout, saved: Option<&Layout>, places: &[Place]) -> Option<WinId> {
    shot.active = shot.active.filter(|a| *given != Some(*a));
    let active = layout::active(shot, saved, places);
    *given = active.filter(|a| shot.active != Some(*a) && saved.is_none_or(|l| l.active != Some(*a)));
    active
}

/// Отправляет команду и ждёт монитор в новом режиме. Загрузка профиля не помогла - меняет один режим.
fn change(command: Switch, before: &Setup, dual: &Dual, to: Mode, size: Option<Size>) -> Result<Setup, String> {
    let control = dual.control.ok_or(history::ONLY_BUTTON)?;
    command.send()?;
    if let Some(s) = wait_ready(before, to, size, control.patience()) {
        return Ok(s);
    }
    let failed = || history::fill(history::STAYED, &[&dual.spec(to)]);
    let here = monitors::setup();
    if !command.is_profile() || here.mode() != before.mode() {
        return Err(failed());
    }
    log!(PLAIN);
    Switch::plain(here.handle().ok_or_else(failed)?, control, to == Mode::Game)?.send()?;
    wait_ready(before, to, size, control.patience()).ok_or_else(failed)
}

/// Ждёт монитор из `before` в режиме `to`. Не пропал за `patience` - команда не сработала.
fn wait_ready(before: &Setup, to: Mode, size: Option<Size>, patience: u64) -> Option<Setup> {
    let sent = now();
    let (mut last, mut since) = (before.clone(), sent);
    loop {
        let s = monitors::setup();
        if s != last {
            (last, since) = (s.clone(), now());
        }
        let waited = now() - sent;
        let as_is = waited > SETTLE_LIMIT && now() - since > CALM;
        if s.mode() == Some(to) && (s.ready(before, size, false) || as_is) {
            return Some(s);
        }
        if waited > RETURN_LIMIT || (waited > patience && s.mode() == before.mode()) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
