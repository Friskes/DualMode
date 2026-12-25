//! Память о мониторах этого ПК: в каких режимах каждый из них видели и чем он переключается. Лежит в `monitors.txt` рядом
//! с настройками. Пишет её только программа в трее; файл можно удалить, он соберётся заново.

use crate::ddc::Control;
use crate::edid::{self, Record};
use crate::layout::{Mode, Spec};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// Один монитор на своём разъёме. В другом режиме это для Windows уже другой монитор, поэтому режимы собраны здесь.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// Под какой моделью он представлялся и что в этом режиме умел.
    pub seen: Vec<(String, Spec)>,
    /// Чем переключается; `None` - только своей кнопкой.
    pub control: Option<Control>,
    /// Умеет загружать сохранённые в нём профили картинки.
    pub profiles: bool,
    /// Второй режим ещё не видели, но монитор сам сказал, что он есть: какой из двух был включён.
    pub lone: Option<Mode>,
}

type List = BTreeMap<String, Entry>;

struct Memory {
    path: PathBuf,
    list: List,
}

static MEMORY: Mutex<Memory> = Mutex::new(Memory { path: PathBuf::new(), list: BTreeMap::new() });

fn lock() -> MutexGuard<'static, Memory> {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Соотношение сторон общее у режимов одного экрана, а у половины экрана (два источника рядом) другое.
fn same_shape(a: Spec, b: Spec) -> bool {
    let k = |s: Spec| f64::from(s.w) / f64::from(s.h.max(1));
    (k(a) / k(b) - 1.0).abs() < 0.02
}

impl Entry {
    /// Запоминает режим, в котором монитор стоит сейчас.
    pub fn see(&mut self, model: &str, spec: Spec) {
        match self.seen.iter_mut().find(|(m, s)| m == model && (s.w, s.h) == (spec.w, spec.h)) {
            Some((_, s)) => s.hz = spec.hz,
            None => self.seen.push((model.to_string(), spec)),
        }
    }

    /// Двухрежимный ли монитор, который сейчас назвался `model` с родным разрешением `w` на `h`: в каком он режиме и что
    /// умеет в обоих, в порядке `Mode::ALL`. `recorded` - его описания из реестра, они неточнее увиденного. Второго режима
    /// ещё не видели - он вдвое меньше или больше по точкам: так устроены все известные двухрежимные мониторы.
    pub fn modes(&self, model: &str, (w, h): (u32, u32), recorded: &[Record]) -> Option<(Mode, [Spec; 2])> {
        let met = |m: &str| m == model || self.seen.iter().any(|(s, _)| s == m);
        let is_now = |m: &str, s: &Spec| m == model && (s.w, s.h) == (w, h);
        let hz = self.seen.iter().find(|(m, s)| is_now(m, s)).map(|(_, s)| s.hz);
        let hz = hz.or_else(|| recorded.iter().find(|r| is_now(&r.model, &r.spec)).map(|r| r.spec.hz));
        let now = Spec { w, h, hz: hz.unwrap_or(0) };
        let hints = recorded.iter().filter(|r| !met(&r.model)).map(|r| r.spec);
        let all = self.seen.iter().map(|(_, s)| *s).chain(hints).filter(|s| same_shape(*s, now));
        let others: Vec<Spec> = all.filter(|s| (s.w, s.h) != (w, h)).collect();
        let most = others.iter().max_by_key(|s| s.w).filter(|s| s.w > w);
        let least = others.iter().min_by_key(|s| s.w).filter(|s| s.w < w);
        let (half, twice) = (Spec { w: w / 2, h: h / 2, hz: 0 }, Spec { w: w * 2, h: h * 2, hz: 0 });
        match (most, least, self.lone) {
            (_, Some(fast), _) => Some((Mode::Desktop, [now, *fast])),
            (Some(desktop), None, _) => Some((Mode::Game, [*desktop, now])),
            (None, None, Some(Mode::Desktop)) => Some((Mode::Desktop, [now, half])),
            (None, None, Some(Mode::Game)) => Some((Mode::Game, [twice, now])),
            (None, None, None) => None,
        }
    }

    fn text(&self) -> String {
        let mut out: Vec<String> = self.seen.iter().map(|(m, s)| format!("{m}:{}x{}@{}", s.w, s.h, s.hz)).collect();
        out.extend(self.control.map(|c| format!("control:{}", c.name())));
        out.extend(self.profiles.then(|| "profiles".into()));
        out.extend(self.lone.map(|m| format!("now:{}", m.token())));
        out.join(" ")
    }

    fn parse(text: &str) -> Self {
        let mut e = Self::default();
        for part in text.split(' ') {
            match part.split_once(':') {
                Some(("control", c)) => e.control = Control::parse(c),
                Some(("now", m)) => e.lone = Mode::parse(m),
                Some((model, spec)) => e.seen.extend(parse_spec(spec).map(|s| (model.to_string(), s))),
                None => e.profiles |= part == "profiles",
            }
        }
        e
    }
}

fn parse_spec(text: &str) -> Option<Spec> {
    let (size, hz) = text.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    Some(Spec { w: w.parse().ok()?, h: h.parse().ok()?, hz: hz.parse().ok()? })
}

fn parse(text: &str) -> List {
    let lines = text.lines().filter(|l| !l.starts_with(';'));
    lines.filter_map(|l| l.rsplit_once(" = ")).map(|(id, e)| (id.to_string(), Entry::parse(e))).collect()
}

/// Читает память заново: у окна программы её меняет другой процесс.
pub fn open(path: &Path) {
    let list = parse(&fs::read_to_string(path).unwrap_or_default());
    *lock() = Memory { path: path.into(), list };
}

impl Memory {
    fn save(&self) {
        let head = "; What DualMode has learned about the monitors of this PC. Safe to delete\n";
        let lines: String = self.list.iter().map(|(id, e)| format!("{id} = {}\n", e.text())).collect();
        let new = self.path.with_extension("new");
        let _ = fs::write(&new, format!("{head}{lines}")).and_then(|()| fs::rename(&new, &self.path));
    }
}

pub fn about(id: &str) -> Entry {
    lock().list.get(id).cloned().unwrap_or_default()
}

/// Описания монитора из реестра. Читаются один раз: увиденное потом запоминается и так.
pub fn recorded(id: &str) -> Vec<Record> {
    static ALL: OnceLock<Vec<Record>> = OnceLock::new();
    ALL.get_or_init(edid::recorded).iter().filter(|r| r.id == id).cloned().collect()
}

/// Меняет запись о мониторе и сохраняет память, если что-то изменилось.
pub fn update(id: &str, change: impl FnOnce(&mut Entry)) {
    let mut memory = lock();
    let old = memory.list.get(id).cloned();
    let mut new = old.clone().unwrap_or_default();
    change(&mut new);
    if old.as_ref() != Some(&new) {
        memory.list.insert(id.to_string(), new);
        memory.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIG: Spec = Spec { w: 3840, h: 2160, hz: 240 };
    const FAST: Spec = Spec { w: 1920, h: 1080, hz: 480 };
    /// Второй режим, частоту которого ещё не мерили.
    const RAW: Spec = Spec { hz: 0, ..FAST };

    fn record(model: &str, spec: Spec) -> Record {
        Record { id: "ABC DUAL 27 1".into(), model: model.into(), spec }
    }

    fn size(s: Spec) -> (u32, u32) {
        (s.w, s.h)
    }

    #[test]
    fn second_mode_comes_from_the_registry() {
        let e = Entry::default();
        let all = [record("ABC0001", BIG), record("ABC0002", FAST)];
        assert_eq!(e.modes("ABC0002", size(FAST), &all), Some((Mode::Game, [BIG, FAST])));
        assert_eq!(e.modes("ABC0001", size(BIG), &all), Some((Mode::Desktop, [BIG, FAST])));
        assert_eq!(e.modes("ABC0001", size(BIG), &all[..1]), None);
    }

    #[test]
    fn second_mode_under_the_same_model_is_remembered() {
        let mut e = Entry::default();
        e.see("ABC0001", BIG);
        assert_eq!(e.modes("ABC0001", size(FAST), &[record("ABC0001", BIG)]), Some((Mode::Game, [BIG, RAW])));
        e.see("ABC0001", FAST);
        assert_eq!(e.modes("ABC0001", size(FAST), &[]), Some((Mode::Game, [BIG, FAST])));
        assert_eq!(e.modes("ABC0001", size(BIG), &[]), Some((Mode::Desktop, [BIG, FAST])));
    }

    #[test]
    fn half_of_the_screen_is_not_a_mode() {
        let mut e = Entry::default();
        e.see("ABC0001", Spec { w: 5120, h: 1440, hz: 240 });
        assert_eq!(e.modes("ABC0002", (2560, 1440), &[]), None);
    }

    #[test]
    fn inexact_record_of_the_current_mode_is_ignored() {
        let short = Spec { w: 2560, h: 1440, hz: 180 };
        assert_eq!(Entry::default().modes("ABC0001", (5120, 2880), &[record("ABC0001", short)]), None);
    }

    #[test]
    fn monitor_itself_tells_about_the_second_mode() {
        let mut e = Entry { lone: Some(Mode::Desktop), ..Entry::default() };
        e.see("ABC0001", BIG);
        assert_eq!(e.modes("ABC0001", size(BIG), &[]), Some((Mode::Desktop, [BIG, RAW])));
        assert_eq!(e.modes("ABC0002", size(FAST), &[]), Some((Mode::Game, [BIG, RAW])));
        let mut e = Entry { lone: Some(Mode::Game), ..Entry::default() };
        e.see("ABC0002", FAST);
        assert_eq!(e.modes("ABC0002", size(FAST), &[]), Some((Mode::Game, [Spec { hz: 0, ..BIG }, FAST])));
    }

    #[test]
    fn text_reads_back() {
        let mut e = Entry { control: Some(Control::Asus), profiles: true, lone: Some(Mode::Game), ..Entry::default() };
        e.see("ABC0001", BIG);
        e.see("ABC0002", FAST);
        let list = parse(&format!("; comment\nABC DUAL = 27 5&1 = {}\n", e.text()));
        assert_eq!(list.get("ABC DUAL = 27 5&1"), Some(&e));
    }
}
