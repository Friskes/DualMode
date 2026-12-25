//! Рабочий стол сценария: обычный набор окон, запуск движка и сверка окон до и после.

use crate::config::Config;
use crate::engine::{Engine, Event, Job};
use crate::history::By;
use crate::layout::Mode;
use crate::signals::{SIGNALS, now};
use crate::{fault, say};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::world::{self, Dual, OWN, Rect, Signal, State, TOOL, TOPMOST, Win, World, world};

pub const CODE: isize = 0x7000_0001;
pub const BROWSER: isize = 0x7000_0002;
pub const CHAT: isize = 0x7000_0003;
pub const NOTES: isize = 0x7000_0004;
pub const VOICE: isize = 0x7000_0011;
pub const VIDEO: isize = 0x7000_0012;
pub const STORE: isize = 0x7000_0013;
pub const GAME: isize = 0x7000_0099;
pub const GAME_EXE: &str = "game.exe";
/// Столько хватает на переключение и присмотр за окнами после него.
pub const DONE: u64 = 11_500;
/// Полный экран соседнего монитора в обычном режиме.
pub const SIDE: Rect = Rect::xywh(3840, 367, 2560, 1440);
pub const WHOLE: Rect = Rect::xywh(0, 0, 3840, 2160);

pub fn wait(ms: u64) {
    sleep(Duration::from_millis(ms));
}

/// Окна сверху вниз: три на двухрежимном мониторе и одно свёрнутое, два на соседнем и одно свёрнутое. Места заданы для
/// 4K и 1440p, на другом разрешении они растягиваются.
fn usual(w: &World) -> Vec<Win> {
    let all = [
        (BROWSER, "browser.exe", Rect::xywh(601, 303, 1801, 1203), State::Normal),
        (CODE, "code.exe", Rect::xywh(300, 200, 1800, 1200), State::Max),
        (VOICE, "voice.exe", Rect::xywh(160, 133, 1200, 900), State::Normal),
        (VIDEO, "video.exe", Rect::xywh(360, 233, 1000, 700), State::Max),
        (CHAT, "chat.exe", Rect::xywh(2500, 700, 900, 1300), State::Normal),
        (NOTES, "notes.exe", Rect::xywh(700, 700, 1000, 800), State::Min),
        (STORE, "store.exe", Rect::xywh(460, 333, 1100, 800), State::Min),
    ];
    let mut seed = 7u64;
    let mut out = Vec::new();
    for (h, exe, r, state) in all {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let on_dual = h < VOICE;
        let Some(m) = w.monitors.iter().find(|m| (m.name == w.dual.name) == on_dual && !m.device.is_empty()) else { continue };
        let (base_w, base_h) = if on_dual { (3840, 2160) } else { (2560, 1440) };
        let (x, y) = (|v: i32| v * m.rect.w() / base_w, |v: i32| v * m.rect.h() / base_h);
        let place = Rect::xywh(m.rect.l + x(r.l), m.rect.t + y(r.t), x(r.w()), y(r.h()));
        let mut win = Win::new(h, exe, place, m.dpi);
        (win.latency, win.lag) = (5 + (seed >> 40) % 60, (seed >> 33) % 700);
        out.push(match state {
            State::Normal => win,
            State::Max => win.max(m.rect),
            State::Min => win.min(),
        });
    }
    out
}

/// Окно со стороны сценария: одинаково в обоих режимах, если всё на местах.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub hwnd: isize,
    pub exe: String,
    pub monitor: String,
    pub state: State,
    /// Место в координатах своего монитора.
    pub rect: Rect,
    normal: Rect,
    dpi: u32,
    pub visible: bool,
    framed: bool,
    topmost: bool,
}

impl Row {
    pub fn on_side(&self) -> bool {
        self.monitor == "Side Monitor"
    }

    fn matches(&self, o: &Self) -> bool {
        let look = |r: &Self| (r.monitor.clone(), r.state, r.dpi, r.visible, r.framed, r.topmost);
        look(self) == look(o) && self.rect.near(o.rect) && self.normal.near(o.normal)
    }
}

#[derive(Clone, Debug)]
pub struct View {
    pub rows: Vec<Row>,
    /// Видимые окна каждого монитора сверху вниз.
    pub order: Vec<(String, Vec<String>)>,
    pub front: isize,
}

impl View {
    pub fn row(&self, h: isize) -> &Row {
        self.rows.iter().find(|r| r.hwnd == h).expect("окно")
    }
}

pub fn view() -> View {
    let w = world();
    let mut rows = Vec::new();
    let mut order: Vec<(String, Vec<String>)> = w.monitors.iter().map(|m| (m.name.to_string(), Vec::new())).collect();
    for x in w.wins.iter().filter(|x| x.hwnd != OWN && x.rect.overlap(x.rect) > 0) {
        let minimized = x.state == State::Min;
        let at = |dpi| if minimized { x.normal.scaled(dpi, x.dpi) } else { x.rect };
        let Some(m) = w.monitors.iter().max_by_key(|m| m.rect.overlap(at(m.dpi))) else { continue };
        let own = |r: Rect| Rect::xywh(r.l - m.rect.l, r.t - m.rect.t, r.w(), r.h());
        rows.push(Row {
            hwnd: x.hwnd,
            exe: x.exe.clone(),
            monitor: m.name.into(),
            state: x.state,
            rect: own(at(m.dpi)),
            normal: own(if minimized { at(m.dpi) } else { x.normal }),
            dpi: if minimized { m.dpi } else { x.dpi },
            visible: x.visible,
            framed: x.framed,
            topmost: x.ex & TOPMOST != 0,
        });
        if !minimized && x.visible && x.owner == 0 && x.ex & TOOL == 0 {
            order.iter_mut().filter(|o| o.0 == m.name).for_each(|o| o.1.push(x.exe.clone()));
        }
    }
    rows.sort_by_key(|r| r.hwnd);
    order.sort();
    View { rows, order, front: w.front }
}

pub fn check(what: &str, ok: bool) {
    if !ok {
        fault(what);
    }
}

/// Окна, выбранные `which`, стоят как стояли.
pub fn rows(what: &str, before: &View, after: &View, which: impl Fn(&Row) -> bool) {
    for x in before.rows.iter().filter(|r| which(r)) {
        match after.rows.iter().find(|y| y.hwnd == x.hwnd) {
            None => fault(&format!("{what}: {} is gone", x.exe)),
            Some(y) if !x.matches(y) => fault(&format!("{what}: {}\n      was {x:?}\n      is  {y:?}", x.exe)),
            Some(_) => {}
        }
    }
}

/// Всё как было: места, состояния, порядок и фокус.
pub fn same(what: &str, before: &View, after: &View) {
    rows(what, before, after, |_| true);
    let (was, is) = (&before.order, &after.order);
    check(&format!("{what}: order\n      was {was:?}\n      is  {is:?}"), was == is);
    check(&format!("{what}: focus was {:X}, is {:X}", before.front, after.front), before.front == after.front);
}

/// Соседний монитор прежний, а на двухрежимном видимых окон нет.
pub fn hidden(what: &str, before: &View, after: &View) {
    rows(what, before, after, Row::on_side);
    let side = |v: &View| v.order.iter().find(|o| o.0 == "Side Monitor").cloned();
    let (was, is) = (side(before), side(after));
    check(&format!("{what}: order\n      was {was:?}\n      is  {is:?}"), was == is);
    for r in after.rows.iter().filter(|r| !r.on_side() && r.state != State::Min && r.visible && r.exe != GAME_EXE) {
        fault(&format!("{what}: {} is in sight", r.exe));
    }
}

pub fn is_open(h: isize) -> bool {
    world().get(h).state != State::Min
}

/// Окна двухрежимного монитора открыты.
pub fn all_open() -> bool {
    [BROWSER, CODE, CHAT].into_iter().all(is_open)
}

/// Движок, который сейчас слушает Windows.
static LISTENER: Mutex<Option<Sender<Job>>> = Mutex::new(None);

pub struct Sim {
    jobs: Sender<Job>,
    engine: Option<JoinHandle<()>>,
}

fn config(hide: bool) -> Config {
    Config { games: vec![GAME_EXE.into()], hide, profiles: true, ..Config::default() }
}

/// Запускает движок на уже стоящем столе.
pub fn engine(hide: bool) -> Sim {
    let (jobs, inbox) = channel();
    *LISTENER.lock().unwrap_or_else(PoisonError::into_inner) = Some(jobs.clone());
    let tell = |e: Event| match e {
        Event::Monitor(dual, _) => say(&format!("icon: {}", dual.map_or("?".into(), |d| d.spec(d.mode).to_string()))),
        Event::Failed(text) => say(&format!("message: {text}")),
    };
    let engine = Engine::new(inbox, Box::new(tell), config(hide));
    Sim { jobs, engine: Some(spawn(move || engine.run())) }
}

/// Запускает стол и движок; `extra` - окна сценария поверх обычных.
pub fn start(mut w: World, extra: Vec<Win>, hide: bool) -> Sim {
    now();
    w.arrange();
    let usual = usual(&w);
    w.wins = extra.into_iter().chain(usual).collect();
    world::install(w.settle());
    SIGNALS.set_window(HWND(OWN as *mut _));
    world::run(|s| {
        let send = |job| {
            if let Some(jobs) = LISTENER.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                let _ = jobs.send(job);
            }
        };
        match s {
            Signal::Display => send(Job::Display),
            Signal::Snapshot => send(Job::Snapshot),
            Signal::Opened(h) => send(Job::Opened(h)),
            Signal::WorkArea => SIGNALS.work_area_changed(),
            Signal::Touched(h) => SIGNALS.touch(h),
        }
    });
    let sim = engine(hide);
    if world().find(BROWSER).is_some() {
        world().activate(BROWSER);
    }
    wait(900);
    sim
}

/// Обычный стол с монитором `dual`, фокус на браузере.
pub fn typical(dual: Dual) -> Sim {
    start(World::new(dual, Vec::new()), Vec::new(), true)
}

impl Sim {
    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    /// Щелчок по значку в трее и ожидание `ms`.
    pub fn toggle(&self, ms: u64) {
        say(">>> toggle");
        self.send(Job::Switch(None, By::Tray));
        wait(ms);
    }

    /// Игра запустилась (`on`) или закрылась.
    pub fn game(&self, on: bool, ms: u64) {
        say(if on { ">>> game started" } else { ">>> game closed" });
        let to = if on { Mode::Game } else { Mode::Desktop };
        self.send(Job::Switch(Some(to), By::Game(GAME_EXE.into())));
        wait(ms);
    }

    /// Туда и обратно: в быстром режиме окна двухрежимного спрятаны, в обычном всё на прежних местах.
    pub fn round_trip(&self, before: &View) {
        self.toggle(DONE);
        hidden("fast", before, &view());
        self.toggle(DONE);
        same("desktop", before, &view());
    }

    /// Закрывает программу.
    pub fn quit(mut self) {
        say(">>> exit");
        self.send(Job::Quit);
        if let Some(e) = self.engine.take() {
            let _ = e.join();
        }
    }
}

/// Кнопка на мониторе.
pub fn button(fast: bool, ms: u64) {
    say(&format!("*** monitor button: {}", if fast { "fast" } else { "desktop" }));
    world().switch_mode(fast);
    wait(ms);
}

pub fn act(what: &str, f: impl FnOnce(&mut World)) {
    say(&format!("*** {what}"));
    f(&mut world());
}
