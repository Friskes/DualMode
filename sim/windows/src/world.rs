//! Модель рабочего стола Windows: окна со своей задержкой ответа и мониторы, которые пропадают и возвращаются по шкале
//! времени, замеренной на настоящем двухрежимном мониторе.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Скрытое окно самой программы.
pub const OWN: isize = 0x7EEE_0001;
pub const TOPMOST: u32 = 8;
pub const TOOL: u32 = 0x80;
/// Где Windows держит свёрнутые окна.
const PARK: Rect = Rect::xywh(-32000, -32000, 160, 28);
/// Рамка развёрнутого окна выходит за монитор.
const FRAME: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub const fn xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { l: x, t: y, r: x + w, b: y + h }
    }

    pub const fn w(self) -> i32 {
        self.r - self.l
    }

    pub const fn h(self) -> i32 {
        self.b - self.t
    }

    pub fn grow(self, n: i32) -> Self {
        Self { l: self.l - n, t: self.t - n, r: self.r + n, b: self.b + n }
    }

    pub fn overlap(self, o: Self) -> i64 {
        let (w, h) = (self.r.min(o.r) - self.l.max(o.l), self.b.min(o.b) - self.t.max(o.t));
        if w > 0 && h > 0 { i64::from(w) * i64::from(h) } else { 0 }
    }

    pub fn near(self, o: Self) -> bool {
        [self.l - o.l, self.t - o.t, self.r - o.r, self.b - o.b].iter().all(|d| d.abs() <= 2)
    }

    /// Размер того же окна в другом масштабе.
    pub fn scaled(self, to: u32, from: u32) -> Self {
        Self::xywh(self.l, self.t, scale(self.w(), to, from), scale(self.h(), to, from))
    }
}

fn scale(v: i32, to: u32, from: u32) -> i32 {
    (f64::from(v) * f64::from(to) / f64::from(from)).round() as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Normal,
    Max,
    Min,
}

/// Просьба окну: программа выполнит её, когда дойдёт очередь.
#[derive(Clone, Debug)]
pub enum Ask {
    Show(i32),
    Place(Rect),
    F11,
}

#[derive(Clone, Debug)]
pub struct Win {
    pub hwnd: isize,
    pub pid: u32,
    pub exe: String,
    pub visible: bool,
    pub ex: u32,
    pub framed: bool,
    pub owner: isize,
    pub state: State,
    /// Пометка "развернуть на весь экран" у свёрнутого.
    pub to_max: bool,
    pub normal: Rect,
    pub rect: Rect,
    pub dpi: u32,
    /// Открыто во весь экран.
    pub full: bool,
    /// Монитор, на котором окно помнит Windows: место и масштаб.
    pub home: (Rect, u32),
    /// Задержка ответа на просьбы и на сообщение о мониторах.
    pub latency: u64,
    pub lag: u64,
    pub hung_until: u64,
    pub hides_in_tray: bool,
    /// Сколько раз окно сворачивали и сколько просили встать на место.
    pub minimized: u32,
    pub placed: u32,
    pub asks: VecDeque<(u64, Ask)>,
    free_at: u64,
}

impl Win {
    pub fn new(hwnd: isize, exe: &str, normal: Rect, dpi: u32) -> Self {
        Self {
            hwnd,
            pid: hwnd as u32 + 5000,
            exe: exe.into(),
            visible: true,
            ex: 0x100,
            framed: true,
            owner: 0,
            state: State::Normal,
            to_max: false,
            normal,
            rect: normal,
            dpi,
            full: false,
            home: (Rect::default(), 0),
            latency: 25,
            lag: 0,
            hung_until: 0,
            hides_in_tray: false,
            minimized: 0,
            placed: 0,
            asks: VecDeque::new(),
            free_at: 0,
        }
    }

    pub fn max(mut self, on: Rect) -> Self {
        (self.state, self.rect) = (State::Max, on.grow(FRAME));
        self
    }

    pub fn min(mut self) -> Self {
        (self.state, self.rect) = (State::Min, PARK);
        self
    }

    pub fn full(mut self, on: Rect) -> Self {
        (self.full, self.framed, self.rect, self.normal) = (true, false, on, on);
        self
    }
}

/// Как монитор представляется в одном режиме.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub model: &'static str,
    pub native: (i32, i32),
    pub hz: u32,
    pub dpi: u32,
}

/// Команды, которых слушается монитор.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wire {
    Asus,
    Lg,
    Ktc,
    /// Никаких, только кнопка.
    Button,
}

/// Двухрежимный монитор: обычный режим и быстрый.
#[derive(Clone, Copy, Debug)]
pub struct Dual {
    pub name: &'static str,
    pub faces: [Face; 2],
    pub wire: Wire,
}

const fn face(model: &'static str, native: (i32, i32), hz: u32, dpi: u32) -> Face {
    Face { model, native, hz, dpi }
}

pub const ASUS: Dual = Dual {
    name: "PG27UCWM",
    faces: [face("AUSAA37", (3840, 2160), 240, 192), face("AUSAA38", (1920, 1080), 480, 96)],
    wire: Wire::Asus,
};
pub const LG: Dual = Dual {
    name: "45GX950A",
    faces: [face("GSM8001", (5120, 2160), 165, 120), face("GSM8002", (2560, 1080), 330, 96)],
    wire: Wire::Lg,
};
pub const KTC: Dual = Dual {
    name: "M27P6S",
    faces: [face("SKG2701", (3840, 2160), 160, 144), face("SKG2702", (1920, 1080), 320, 96)],
    wire: Wire::Ktc,
};
/// Монитор, который меняет только разрешение, а модель в обоих режимах называет одну.
pub const PLAIN: Dual = Dual {
    name: "DUAL 27",
    faces: [face("ABC2700", (3840, 2160), 240, 192), face("ABC2700", (1920, 1080), 480, 96)],
    wire: Wire::Button,
};

#[derive(Clone, Debug)]
pub struct Monitor {
    pub gdi: &'static str,
    pub device: String,
    pub name: &'static str,
    pub rect: Rect,
    pub dpi: u32,
    pub primary: bool,
    pub native: (i32, i32),
    pub hz: u32,
    pub handle: isize,
}

/// Что Windows сообщает программе.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    Display,
    WorkArea,
    Snapshot,
    Opened(isize),
    Touched(isize),
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    DualGone,
    DualBack,
    /// Окно узнало о мониторах, которые были тогда.
    Shift(isize, usize),
    WorkArea,
    SideOff,
    SideOn,
    Unlock,
}

pub struct World {
    pub wins: Vec<Win>,
    pub monitors: Vec<Monitor>,
    pub front: isize,
    pub dual: Dual,
    /// Включён быстрый режим.
    pub fast: bool,
    pub dual_on: bool,
    /// Двухрежимный монитор основной.
    pub main: bool,
    /// Соседний монитор включён.
    pub side: bool,
    /// Разрешение, которое пользователь поставил в обычном режиме вместо родного.
    pub custom: Option<(i32, i32)>,
    /// Описания мониторов в реестре: код модели и данные.
    pub registry: Vec<(String, Vec<u8>)>,
    pub animation: i32,
    pub locked: bool,
    /// На сколько монитор возвращается позже обычного.
    pub slow: u64,
    /// Монитор не слушается команд.
    pub deaf: bool,
    pub cleaning: bool,
    /// Когда пользователь трогал мышь или клавиатуру.
    pub input_at: u64,
    pub fronts: Vec<(u64, isize)>,
    pub signals: Vec<Signal>,
    events: Vec<(u64, Event)>,
    topologies: Vec<Vec<Monitor>>,
    handles: isize,
    snapshot_at: u64,
}

pub fn ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

static WORLD: Mutex<Option<World>> = Mutex::new(None);

pub struct Guard(MutexGuard<'static, Option<World>>);

impl std::ops::Deref for Guard {
    type Target = World;
    fn deref(&self) -> &World {
        self.0.as_ref().expect("мир не создан")
    }
}

impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut World {
        self.0.as_mut().expect("мир не создан")
    }
}

pub fn world() -> Guard {
    Guard(WORLD.lock().unwrap_or_else(PoisonError::into_inner))
}

pub fn install(w: World) {
    *WORLD.lock().unwrap_or_else(PoisonError::into_inner) = Some(w);
}

/// Запускает время.
pub fn run(tell: impl Fn(Signal) + Send + 'static) {
    std::thread::spawn(move || {
        loop {
            let signals = {
                let mut w = world();
                w.tick();
                std::mem::take(&mut w.signals)
            };
            signals.into_iter().for_each(&tell);
            std::thread::sleep(Duration::from_millis(1));
        }
    });
}

/// Описание монитора для реестра: разрешение, наибольшая частота и название.
pub fn edid(name: &str, f: &Face) -> Vec<u8> {
    let (w, h) = (f.native.0 as u32, f.native.1 as u32);
    let mut b = vec![0u8; 128];
    b[1..7].fill(255);
    b[54..62].copy_from_slice(&[1, 1, w as u8, 0, (w >> 8 << 4) as u8, h as u8, 0, (h >> 8 << 4) as u8]);
    let (flags, hz) = if f.hz > 255 { (0x0E, f.hz - 255) } else { (0x0C, f.hz) };
    b[72..79].copy_from_slice(&[0, 0, 0, 0xFD, flags, 48, hz as u8]);
    b[90..95].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
    b[95..108].fill(b' ');
    b[95..95 + name.len()].copy_from_slice(name.as_bytes());
    b[95 + name.len()] = b'\n';
    b
}

/// Где монитор, на который попала большая часть прямоугольника; мимо всех - основной.
fn on_which(monitors: &[Monitor], r: Rect) -> Option<&Monitor> {
    let hit = monitors.iter().filter(|m| m.rect.overlap(r) > 0).max_by_key(|m| m.rect.overlap(r));
    hit.or_else(|| monitors.iter().find(|m| m.primary))
}

impl World {
    /// Мир надо ещё расставить: `settle`.
    pub fn new(dual: Dual, wins: Vec<Win>) -> Self {
        Self {
            wins,
            monitors: Vec::new(),
            front: 0,
            dual,
            fast: false,
            dual_on: true,
            main: true,
            side: true,
            custom: None,
            registry: dual.faces.iter().map(|f| (f.model.into(), edid(dual.name, f))).collect(),
            animation: 1,
            locked: false,
            slow: 0,
            deaf: false,
            cleaning: false,
            input_at: 0,
            fronts: Vec::new(),
            signals: Vec::new(),
            events: Vec::new(),
            topologies: Vec::new(),
            handles: 100,
            snapshot_at: 0,
        }
    }

    /// Расставляет мониторы заново. Без единого монитора Windows держит невидимый экран 1024x768.
    pub fn arrange(&mut self) {
        let (first, second) = (self.handles + 1, self.handles + 2);
        self.handles += 2;
        let f = self.dual.faces[usize::from(self.fast)];
        let (w, h) = self.custom.filter(|_| !self.fast).unwrap_or(f.native);
        let dual_at = if self.main { (0, 0) } else { (2560, if self.fast { 185 } else { -367 }) };
        let side_at = if self.main && self.dual_on { (w, if self.fast { -185 } else { 367 }) } else { (0, 0) };
        self.monitors.clear();
        if self.side {
            self.monitors.push(Monitor {
                gdi: r"\\.\DISPLAY1",
                device: r"\\?\DISPLAY#XYZ2701#5&1#{guid}".into(),
                name: "Side Monitor",
                rect: Rect::xywh(side_at.0, side_at.1, 2560, 1440),
                dpi: 120,
                primary: !(self.main && self.dual_on),
                native: (2560, 1440),
                hz: 144,
                handle: first,
            });
        }
        if self.dual_on {
            self.monitors.push(Monitor {
                gdi: r"\\.\DISPLAY2",
                device: format!(r"\\?\DISPLAY#{}#5&2#{{guid}}", f.model),
                name: self.dual.name,
                rect: Rect::xywh(dual_at.0, dual_at.1, w, h),
                dpi: if (w, h) == f.native { f.dpi } else { 96 },
                primary: self.main,
                native: f.native,
                hz: f.hz,
                handle: second,
            });
        }
        if self.monitors.is_empty() {
            self.monitors.push(Monitor {
                gdi: "WinDisc",
                device: String::new(),
                name: "",
                rect: Rect::xywh(0, 0, 1024, 768),
                dpi: 96,
                primary: true,
                native: (0, 0),
                hz: 64,
                handle: first,
            });
        }
        self.topologies.push(self.monitors.clone());
    }

    /// Ставит окна на их мониторы и добавляет скрытое окно программы.
    pub fn settle(mut self) -> Self {
        self.arrange();
        for i in 0..self.wins.len() {
            let w = &self.wins[i];
            let at = if w.state == State::Min { w.normal } else { w.rect };
            self.wins[i].home = on_which(&self.monitors, at).map(|m| (m.rect, m.dpi)).expect("монитор");
        }
        let mut own = Win::new(OWN, "dualmode.exe", Rect::xywh(400, 400, 0, 0), 96);
        (own.visible, own.latency) = (false, 0);
        self.wins.push(own);
        self
    }

    pub fn monitor_of(&self, r: Rect) -> Option<Monitor> {
        on_which(&self.monitors, r).cloned()
    }

    pub fn dual_monitor(&self) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.name == self.dual.name)
    }

    pub fn after(&mut self, delay: u64, e: Event) {
        self.events.push((ms() + delay, e));
        self.events.sort_by_key(|x| x.0);
    }

    /// Каждое окно узнаёт о мониторах, когда его программа разберёт сообщение: общая задержка плюс своя.
    fn wave(&mut self, base: u64) {
        let known = self.topologies.len() - 1;
        let wins = self.wins.iter().filter(|w| w.hwnd != OWN && w.ex & TOOL == 0).enumerate();
        let all: Vec<_> = wins.map(|(i, w)| (w.hwnd, base + w.lag + i as u64 * 35)).collect();
        for (h, delay) in all {
            self.after(delay, Event::Shift(h, known));
        }
    }

    /// Монитор меняет режим: пропадает и возвращается другим устройством.
    pub fn switch_mode(&mut self, fast: bool) {
        if fast == self.fast || self.deaf {
            return;
        }
        self.fast = fast;
        self.after(1300, Event::DualGone);
        self.after(2600 + self.slow, Event::DualBack);
    }

    pub fn read_register(&self, code: u8) -> Option<(u32, u32)> {
        let cleaning = if self.cleaning { 0x10 } else { 0 };
        match (self.dual.wire, code) {
            (Wire::Asus, 0xFD) => Some((0x6868 | if self.fast { 0x100 } else { 0 } | cleaning, 0xFFFF)),
            (Wire::Asus, 0xFA) => Some((if self.cleaning { 0 } else { 3 }, 3)),
            (Wire::Ktc, 0xEF) => Some((0, 0x55CC)),
            (Wire::Ktc, 0xE5) => Some((u32::from(self.fast), 1)),
            _ => None,
        }
    }

    /// `false` - монитор такой команды не знает.
    pub fn write_register(&mut self, code: u8, value: u32) -> bool {
        let fast = match (self.dual.wire, code, value) {
            (Wire::Asus, 0xFD, v) => v & 0x100 != 0,
            (Wire::Asus, 0xFA, 2 | 4) => value == 4,
            (Wire::Asus, 0xFA, _) => panic!("запись {value} в 0xFA стёрла бы профиль монитора"),
            (Wire::Lg, 0xB1, 0x2100 | 0x2200) => value == 0x2100,
            (Wire::Ktc, 0xE5, 0 | 1) => value == 1,
            _ => return false,
        };
        self.switch_mode(fast);
        true
    }

    /// Замерено: окно едет на основной монитор. Видимое меняет место, размер и масштаб, у свёрнутого меняется только
    /// точка, куда оно развернётся. Программа разбирает то сообщение, которое ей пришло: опоздавшая двигает окно по
    /// раскладке, которой уже нет. Монитор окна на месте - оно не едет.
    fn shift(&mut self, h: isize, topology: usize) {
        let monitors = self.topologies[topology].clone();
        let Some(primary) = monitors.iter().find(|m| m.primary) else { return };
        let Some(w) = self.wins.iter_mut().find(|w| w.hwnd == h) else { return };
        let (old, new) = (w.home, (primary.rect, primary.dpi));
        if monitors.iter().any(|m| (m.rect, m.dpi) == old) {
            return self.remember_home(h);
        }
        w.home = new;
        let moved = |r: Rect| (scale(r.l - old.0.l, primary.dpi, old.1), scale(r.t - old.0.t, primary.dpi, old.1));
        if w.state == State::Min {
            let (x, y) = moved(w.normal);
            w.normal = Rect::xywh(x, y, w.normal.w(), w.normal.h());
            return;
        }
        let from = w.dpi;
        let whole = |r: Rect| {
            let (x, y) = moved(r);
            Rect::xywh(x, y, scale(r.w(), primary.dpi, from), scale(r.h(), primary.dpi, from))
        };
        w.normal = whole(w.normal);
        w.rect = match w.state {
            State::Max => primary.rect.grow(FRAME),
            _ if w.full && !w.framed => primary.rect,
            _ => whole(w.rect),
        };
        w.dpi = primary.dpi;
    }

    fn happen(&mut self, e: Event) {
        match e {
            Event::DualGone => {
                self.dual_on = false;
                self.arrange();
                self.signals.push(Signal::Display);
                self.wave(400);
            }
            Event::DualBack => {
                self.dual_on = true;
                self.arrange();
                self.signals.push(Signal::Display);
                self.wave(if self.fast { 2100 } else { 1100 });
                self.after(2800, Event::WorkArea);
                self.after(3700, Event::WorkArea);
            }
            Event::Shift(h, known) => {
                let busy = self.find(h).map_or(0, |w| w.hung_until.saturating_sub(ms()));
                if busy > 0 {
                    self.after(busy + 60 + 150 * known as u64, e);
                } else {
                    self.shift(h, known);
                }
            }
            Event::WorkArea => self.signals.push(Signal::WorkArea),
            Event::SideOff | Event::SideOn => {
                self.side = matches!(e, Event::SideOn);
                self.arrange();
                self.signals.push(Signal::Display);
                if !self.side {
                    self.wave(400);
                }
            }
            Event::Unlock => {
                self.locked = false;
                self.signals.push(Signal::Display);
            }
        }
    }

    fn index(&self, h: isize) -> Option<usize> {
        self.wins.iter().position(|w| w.hwnd == h)
    }

    fn show_owned(&mut self, h: isize, visible: bool) {
        self.wins.iter_mut().filter(|w| w.owner == h).for_each(|w| w.visible = visible);
    }

    /// Окна с хозяином держатся над ним.
    fn lift_owned(&mut self, h: isize) {
        let owned: Vec<isize> = self.wins.iter().filter(|w| w.owner == h).map(|w| w.hwnd).collect();
        for child in owned.into_iter().rev() {
            let (Some(i), Some(_)) = (self.index(child), self.index(h)) else { continue };
            let w = self.wins.remove(i);
            let at = self.index(h).unwrap_or(0);
            self.wins.insert(at, w);
        }
    }

    pub fn raise(&mut self, h: isize) {
        let Some(i) = self.index(h) else { return };
        let w = self.wins.remove(i);
        let under_topmost = self.wins.iter().position(|w| w.ex & TOPMOST == 0).unwrap_or(self.wins.len());
        self.wins.insert(if w.ex & TOPMOST != 0 { 0 } else { under_topmost }, w);
        self.lift_owned(h);
    }

    /// Ставит окно сразу под соседа; под окном "поверх всех" оно и само становится таким.
    pub fn put_below(&mut self, h: isize, above: isize) {
        let (Some(i), Some(_)) = (self.index(h), self.index(above)) else { return };
        let mut w = self.wins.remove(i);
        let at = self.index(above).unwrap_or(0);
        w.ex |= self.wins[at].ex & TOPMOST;
        self.wins.insert(at + 1, w);
        self.lift_owned(h);
    }

    /// Программа выполняет просьбу: разворачивает, сворачивает или переставляет своё окно.
    fn perform(&mut self, i: usize, ask: Ask) {
        let monitors = self.monitors.clone();
        let on = |r: Rect| on_which(&monitors, r);
        let w = &mut self.wins[i];
        let (was, h) = (w.state, w.hwnd);
        let land = |w: &mut Win, r: Rect, m: &Monitor| {
            w.rect = r.scaled(m.dpi, w.dpi);
            (w.dpi, w.normal) = (m.dpi, w.rect);
        };
        match (ask, was) {
            (Ask::Show(7), State::Normal | State::Max) => {
                w.to_max = was == State::Max;
                if was == State::Normal {
                    w.normal = w.rect;
                }
                w.state = State::Min;
            }
            (Ask::Show(4), State::Min) if w.to_max => {
                if let Some(m) = on(w.normal) {
                    (w.state, w.rect, w.dpi, w.visible) = (State::Max, m.rect.grow(FRAME), m.dpi, true);
                }
            }
            (Ask::Show(4), State::Min | State::Max) => {
                (w.state, w.visible) = (State::Normal, true);
                if let Some(m) = on(w.normal) {
                    land(w, w.normal, m);
                }
            }
            (Ask::Place(r), State::Max) => {
                if let Some(m) = on(r) {
                    (w.rect, w.dpi) = (m.rect.grow(FRAME), m.dpi);
                }
            }
            (Ask::Place(r), State::Normal) if w.full => {
                if let Some(m) = on(r) {
                    let jumped = m.dpi != w.dpi;
                    w.framed |= jumped;
                    (w.rect, w.dpi) = (if jumped { r.grow(FRAME + 1) } else { r }, m.dpi);
                    w.normal = w.rect;
                }
            }
            (Ask::Place(r), State::Normal) => {
                if let Some(m) = on(r) {
                    land(w, r, m);
                }
            }
            (Ask::F11, _) if w.full && w.exe != "no_f11.exe" => {
                if let Some(m) = on(w.rect) {
                    w.framed = !w.framed;
                    w.rect = if w.framed { m.rect.grow(FRAME + 1) } else { m.rect };
                    w.normal = w.rect;
                }
            }
            _ => {}
        }
        self.remember_home(h);
        self.after_show(i, was);
    }

    /// Windows считает домом окна монитор, на котором оно стоит, кроме тех, кто о мониторах ещё не узнал.
    fn remember_home(&mut self, h: isize) {
        let waits = self.events.iter().any(|e| matches!(e.1, Event::Shift(x, _) if x == h));
        let Some(i) = self.index(h).filter(|_| !waits) else { return };
        let w = &self.wins[i];
        let at = if w.state == State::Min { w.normal } else { w.rect };
        if let Some(m) = on_which(&self.monitors, at) {
            self.wins[i].home = (m.rect, m.dpi);
        }
    }

    fn after_show(&mut self, i: usize, was: State) {
        let (now, h) = (self.wins[i].state, self.wins[i].hwnd);
        if now == State::Min && was != State::Min {
            let mut w = self.wins.remove(i);
            w.rect = PARK;
            w.minimized += 1;
            w.visible = !w.hides_in_tray;
            self.wins.push(w);
            if self.front == h {
                self.front = 0;
            }
            self.show_owned(h, false);
        }
        if now != State::Min && was == State::Min {
            self.raise(h);
            self.show_owned(h, true);
            self.signals.push(Signal::Opened(h));
        }
        if (was == State::Min) != (now == State::Min) {
            self.snapshot_at = ms() + 700;
        }
    }

    fn tick(&mut self) {
        let now = ms();
        while self.events.first().is_some_and(|e| e.0 <= now) {
            let e = self.events.remove(0).1;
            self.happen(e);
        }
        let all: Vec<isize> = self.wins.iter().map(|w| w.hwnd).collect();
        for h in all {
            while let Some(i) = self.index(h) {
                let w = &mut self.wins[i];
                let ready = |at: u64| now >= (at + w.latency).max(w.free_at).max(w.hung_until);
                let Some((_, ask)) = w.asks.pop_front_if(|(at, _)| ready(*at)) else { break };
                w.free_at = now + w.latency / 5;
                self.perform(i, ask);
            }
        }
        if self.snapshot_at != 0 && now >= self.snapshot_at {
            self.snapshot_at = 0;
            self.signals.push(Signal::Snapshot);
        }
    }

    /// SetWindowPlacement: место и пометка пишутся сразу, показ идёт в очередь программы.
    pub fn set_placement(&mut self, h: isize, normal: Rect, to_max: bool, show: i32) {
        let Some(i) = self.index(h) else { return };
        let w = &mut self.wins[i];
        w.normal = normal;
        if w.state == State::Min || show == 7 {
            w.to_max = to_max;
        }
        if w.state == State::Normal && show != 7 {
            w.rect = normal;
        }
        if self.monitors.iter().any(|m| m.rect.overlap(normal) > 0) {
            self.remember_home(h);
        }
        if show != 8 {
            self.ask(h, Ask::Show(show));
        }
    }

    pub fn ask(&mut self, h: isize, a: Ask) {
        if let Some(i) = self.index(h) {
            self.wins[i].placed += u32::from(matches!(a, Ask::Place(_)));
            self.wins[i].asks.push_back((ms(), a));
        }
    }

    pub fn find(&self, h: isize) -> Option<&Win> {
        self.index(h).map(|i| &self.wins[i])
    }

    pub fn get(&mut self, h: isize) -> &mut Win {
        let i = self.index(h).expect("окно");
        &mut self.wins[i]
    }

    pub fn activate(&mut self, h: isize) {
        if self.front != h {
            self.front = h;
            self.fronts.push((ms(), h));
        }
        self.raise(h);
        self.snapshot_at = ms() + 700;
    }
}

/// Действия пользователя.
impl World {
    pub fn open_new(&mut self, w: Win) {
        let h = w.hwnd;
        self.input_at = ms();
        self.wins.insert(0, w);
        self.remember_home(h);
        self.activate(h);
    }

    pub fn move_by_hand(&mut self, h: isize, r: Rect) {
        self.input_at = ms();
        let dpi = self.monitor_of(r).map_or(96, |m| m.dpi);
        let w = self.get(h);
        (w.rect, w.normal, w.state, w.dpi) = (r, r, State::Normal, dpi);
        self.remember_home(h);
        self.signals.push(Signal::Touched(h));
        self.snapshot_at = ms() + 700;
    }

    /// Кнопка "развернуть": событий об этом Windows не шлёт.
    pub fn maximize_by_hand(&mut self, h: isize) {
        self.input_at = ms();
        let place = self.get(h).rect;
        let on = self.monitor_of(place).expect("монитор").rect;
        let w = self.get(h);
        (w.normal, w.state, w.rect) = (place, State::Max, on.grow(FRAME));
    }

    /// Кнопка "восстановить": пометка "развернуть на весь экран" у окна остаётся.
    pub fn restore_by_hand(&mut self, h: isize) {
        self.input_at = ms();
        let w = self.get(h);
        (w.state, w.rect) = (State::Normal, w.normal);
    }

    pub fn minimize_by_hand(&mut self, h: isize) {
        self.input_at = ms();
        self.ask(h, Ask::Show(7));
    }

    /// Щелчок по значку на панели задач.
    pub fn open_by_hand(&mut self, h: isize) {
        self.input_at = ms();
        self.ask(h, Ask::Show(4));
        self.activate(h);
    }
}
