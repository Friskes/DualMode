//! Строки журнала: как они пишутся, читаются обратно и переводятся. В файле они английские, чтобы его можно было приложить
//! к сообщению об ошибке, а окно показывает их на языке программы и собирает строки одного переключения в одно событие.

use crate::lang::is_russian;
use crate::layout::Mode;
use crate::tr;
use std::fmt::Display;

pub const START: &str = "start: {}";
pub const EXIT: &str = "exit";
pub const SWITCH: &str = "switch to {} ({}) by {}: {} windows";
pub const READY: &str = "ready in {} ms: {}";
pub const PLACED: &str = "placed in {} ms: {} visible, {} away";
pub const MISSED: &str = "misplaced {}: should be {}, is {}";
pub const RETRIED: &str = "placed after {} tries: {}";
pub const STUCK: &str = "not minimized: {}";
pub const REFILLED: &str = "full screen restored: {}";
pub const NOT_REFILLED: &str = "full screen lost: {}";
pub const PLAIN: &str = "the profile did not change the mode, sending the mode alone";
pub const GAME_ON: &str = "game {} started";
pub const GAME_OFF: &str = "game {} closed";
pub const FOCUSED: &str = "the game window opened without focus: gave it";
pub const NOT_FOCUSED: &str = "the game window opened without focus: could not give it";
pub const SHUTDOWN: &str = "Windows is shutting down, switching to {}";
pub const FAILED: &str = "error: {}";
pub const PANIC: &str = "panic: {}";

pub const NO_MONITOR: &str = "no dual mode monitor is connected";
pub const ONLY_BUTTON: &str = "this monitor changes its mode only with its own button";
pub const SILENT: &str = "the monitor does not answer: turn on DDC/CI in its menu";
pub const CLEANING: &str = "the monitor is cleaning its pixels, try again later";
pub const REFUSED: &str = "the monitor refused the command";
pub const STAYED: &str = "the monitor did not switch to {}";
pub const NO_WINDOW: &str = "the program window did not open: {}";
pub const NO_TRAY: &str = "the hidden window was not created";

/// То же по-русски. `{}` - подставленное значение, оно тоже переводится; порядок значений в обоих языках один.
const IN_RUSSIAN: [(&str, &str); 34] = [
    (START, "запуск: {}"),
    (EXIT, "выход"),
    (SWITCH, "{} ({}), причина: {}, окон {}"),
    (READY, "экран готов через {} мс: {}"),
    (PLACED, "окна на местах через {} мс: видимых {}, в пути {}"),
    (MISSED, "не на месте {}: должно быть {}, стоит {}"),
    (RETRIED, "с {} раза на месте: {}"),
    (STUCK, "не свернулись: {}"),
    (REFILLED, "полный экран вернулся: {}"),
    (NOT_REFILLED, "полный экран не вернулся: {}"),
    (PLAIN, "загрузка профиля режим не сменила, меняю один режим"),
    (GAME_ON, "игра {} запустилась"),
    (GAME_OFF, "игра {} закрылась"),
    (FOCUSED, "окно игры открылось без фокуса: фокус отдан"),
    (NOT_FOCUSED, "окно игры открылось без фокуса: отдать не вышло"),
    (SHUTDOWN, "Windows завершает работу, включаю {}"),
    (FAILED, "ошибка: {}"),
    (PANIC, "сбой: {}"),
    (NO_MONITOR, "двухрежимный монитор не подключён"),
    (ONLY_BUTTON, "этот монитор меняет режим только своей кнопкой"),
    (SILENT, "монитор не отвечает: включите DDC/CI в его меню"),
    (CLEANING, "монитор чистит пиксели, переключите позже"),
    (REFUSED, "монитор не принял команду"),
    (STAYED, "монитор не перешёл в {}"),
    (NO_WINDOW, "окно программы не открылось: {}"),
    (NO_TRAY, "скрытое окно не создано"),
    ("desktop", "обычный режим"),
    ("game", "быстрый режим"),
    ("tray icon", "значок в трее"),
    ("DualMode window", "окно программы"),
    ("command line", "команда"),
    ("Windows start", "загрузка Windows"),
    ("monitor button", "кнопка монитора"),
    ("monitor came back", "монитор вернулся"),
];

/// Кто сменил режим.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    Tray,
    Window,
    /// Запуск или закрытие игры, её exe.
    Game(String),
    Command,
    /// Режим, выбранный для загрузки ПК.
    Start,
    Button,
    /// Режим прежний, но монитор пропадал: сон, кабель.
    Returned,
}

impl Display for By {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Tray => "tray icon",
            Self::Window => "DualMode window",
            Self::Game(exe) => exe,
            Self::Command => "command line",
            Self::Start => "Windows start",
            Self::Button => "monitor button",
            Self::Returned => "monitor came back",
        })
    }
}

/// Подробности переключения: идут следом за ним и сами событием не считаются.
const DETAILS: [&str; 6] = [RETRIED, STUCK, REFILLED, PLAIN, FOCUSED, NOT_FOCUSED];
/// Дольше этого, мс, переключение вместе с присмотром за окнами не идёт.
const LASTS: u32 = 45_000;

/// Подставляет значения в образец.
pub fn fill(line: &str, values: &[&dyn Display]) -> String {
    let mut parts = line.split("{}");
    let first = parts.next().unwrap_or_default().to_string();
    values.iter().zip(parts).fold(first, |all, (value, part)| format!("{all}{value}{part}"))
}

/// Значения, подставленные в образец; `None` - строка написана не по нему.
fn values<'a>(line: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = line.split("{}");
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut out = Vec::new();
    for part in parts {
        let end = if part.is_empty() { rest.len() } else { rest.find(part)? };
        out.push(&rest[..end]);
        rest = &rest[end + part.len()..];
    }
    rest.is_empty().then_some(out)
}

fn in_russian(text: &str) -> String {
    let known = IN_RUSSIAN.iter().find_map(|(en, ru)| Some((values(en, text)?, ru)));
    let Some((found, ru)) = known else { return text.into() };
    let found: Vec<String> = found.into_iter().map(in_russian).collect();
    fill(ru, &found.iter().map(|v| v as &dyn Display).collect::<Vec<_>>())
}

/// Строка журнала или сообщение об ошибке на языке программы. Незнакомая остаётся как есть.
pub fn say(text: &str) -> String {
    if is_russian() { in_russian(text) } else { text.into() }
}

/// Год, месяц и день.
pub type Day = (u16, u16, u16);

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Switch {
        to: Mode,
        /// Разрешение и частота включённого режима: "4K 240".
        label: String,
        by: String,
        /// Сколько миллисекунд заняла смена режима вместе с возвратом окон.
        took: Option<u32>,
        /// Окна уже вернулись.
        placed: bool,
    },
    /// Программа запущена или закрыта.
    Start,
    Exit,
    Event(String),
}

/// Чем событие кончилось.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Good,
    Notes,
    Bad,
    Plain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub day: Day,
    /// Часы, минуты и секунды.
    pub time: String,
    /// Начало в миллисекундах от полуночи.
    at: u32,
    pub what: What,
    pub mood: Mood,
    /// Замечания и ошибки словами.
    pub notes: Vec<String>,
    /// Все строки журнала об этом событии, со временем.
    pub lines: Vec<String>,
}

/// Время строки и её текст: `2026-12-23 16:32:11.104 текст`.
fn split(line: &str) -> Option<(Day, &str, &str)> {
    let (date, rest) = line.split_once(' ')?;
    let (time, text) = rest.split_once(' ')?;
    let mut part = date.split('-').map(|p| p.parse().ok());
    let mut next = || part.next().flatten();
    let day = (next()?, next()?, next()?);
    (time.len() == 12).then_some((day, time, text))
}

/// Миллисекунды от полуночи: `16:32:11.104`.
fn moment(time: &str) -> Option<u32> {
    let mut part = time.split([':', '.']).map(|p| p.parse::<u32>().ok());
    let mut next = || part.next().flatten();
    Some(((next()? * 60 + next()?) * 60 + next()?) * 1000 + next()?)
}

fn what(text: &str) -> What {
    if values(START, text).is_some() {
        return What::Start;
    }
    if text == EXIT {
        return What::Exit;
    }
    let switch = |v: Vec<&str>| {
        let to = Mode::parse(v[0])?;
        Some(What::Switch { to, label: v[1].into(), by: v[2].into(), took: None, placed: false })
    };
    values(SWITCH, text).and_then(switch).unwrap_or_else(|| What::Event(text.into()))
}

impl Entry {
    /// Запуск или закрытие игры `exe`.
    fn is_game(&self, exe: &str) -> bool {
        let about = |t: &str| values(GAME_ON, t).or_else(|| values(GAME_OFF, t)).is_some_and(|v| v == [exe]);
        matches!(&self.what, What::Event(t) if about(t))
    }

    fn note(&mut self, mood: Mood, text: String) {
        self.mood = mood;
        self.notes.push(text);
    }

    /// Дополняет переключение следующей строкой журнала; `false` - строка не о нём.
    fn add(&mut self, text: &str) -> bool {
        let What::Switch { took, placed, .. } = &mut self.what else { return false };
        if let Some(v) = values(READY, text) {
            *took = v[0].parse().ok();
        } else if let Some(v) = values(PLACED, text) {
            (*took, *placed) = (v[0].parse::<u32>().ok().map(|ms| ms + took.unwrap_or(0)), true);
        } else if let Some(v) = values(MISSED, text) {
            self.note(Mood::Notes, tr!("{} is out of place", "{} не на месте", v[0]));
        } else if let Some(v) = values(NOT_REFILLED, text) {
            self.note(Mood::Notes, tr!("{} left full screen", "{} без полного экрана", v[0]));
        } else if let Some(v) = values(FAILED, text) {
            self.note(Mood::Bad, say(v[0]));
        } else {
            return DETAILS.iter().any(|d| values(d, text).is_some());
        }
        true
    }
}

/// События журнала, новые сверху. Запуск или закрытие игры, из-за которых сменился режим, входит в эту смену.
pub fn parse(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for line in text.lines() {
        let Some((day, time, text)) = split(line) else { continue };
        let Some(at) = moment(time) else { continue };
        let shown = format!("{time}  {}", say(text));
        if let Some(e) = out.last_mut().filter(|e| e.day == day && at.saturating_sub(e.at) < LASTS)
            && e.add(text)
        {
            e.lines.push(shown);
            continue;
        }
        let mut lines = vec![shown];
        let what = what(text);
        let bad = [FAILED, PANIC].iter().any(|b| values(b, text).is_some());
        let mood = match &what {
            What::Switch { by, .. } => {
                if let Some(game) = out.pop_if(|e| e.is_game(by)) {
                    lines.splice(..0, game.lines);
                }
                Mood::Good
            }
            _ if bad => Mood::Bad,
            _ => Mood::Plain,
        };
        out.push(Entry { day, time: time[..8].to_string(), at, what, mood, notes: Vec::new(), lines });
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(lines: &[(&str, String)]) -> String {
        lines.iter().map(|(t, s)| format!("2026-12-23 {t} {s}\n")).collect()
    }

    fn switch(to: Mode, by: &By) -> String {
        fill(SWITCH, &[&to.token(), &if to == Mode::Desktop { "4K 240" } else { "1K 480" }, by, &15])
    }

    #[test]
    fn switch_is_one_event() {
        let text = log(&[
            ("16:00:00.000", fill(START, &[&"DUAL 27 3840x2160"])),
            ("16:32:11.104", switch(Mode::Game, &By::Tray)),
            ("16:32:13.774", fill(READY, &[&2891, &"DUAL 27 1920x1080"])),
            ("16:32:16.168", fill(PLACED, &[&2386, &2, &0])),
            ("16:32:17.685", fill(REFILLED, &[&"Photos.exe"])),
            ("16:32:22.000", fill(RETRIED, &[&2, &"chrome.exe"])),
        ]);
        let all = parse(&text);
        let (label, by) = ("1K 480".to_string(), "tray icon".to_string());
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].what, What::Switch { to: Mode::Game, label, by, took: Some(5277), placed: true });
        assert_eq!((all[0].mood, all[0].time.as_str(), all[0].lines.len()), (Mood::Good, "16:32:11", 5));
        assert_eq!((&all[1].what, all[1].day), (&What::Start, (2026, 12, 23)));
    }

    #[test]
    fn troubles_are_named() {
        let stayed = fill(STAYED, &[&"1K 480"]);
        let text = log(&[
            ("10:00:00.000", switch(Mode::Desktop, &By::Tray)),
            ("10:00:08.000", fill(MISSED, &[&"chrome.exe", &"(0,0) 5x5", &"(1,1) 5x5"])),
            ("10:00:09.000", fill(NOT_REFILLED, &[&"Photos.exe"])),
            ("11:00:00.000", switch(Mode::Game, &By::Window)),
            ("11:00:15.000", fill(FAILED, &[&stayed])),
        ]);
        let all = parse(&text);
        assert_eq!((all[0].mood, all[0].notes.clone()), (Mood::Bad, vec![stayed]));
        assert_eq!(all[1].mood, Mood::Notes);
        assert_eq!(all[1].notes, ["chrome.exe is out of place", "Photos.exe left full screen"]);
    }

    #[test]
    fn game_belongs_to_its_switch() {
        let by = By::Game("doom.exe".into());
        let text = log(&[
            ("20:00:00.000", fill(GAME_ON, &[&by])),
            ("20:00:00.050", switch(Mode::Game, &by)),
            ("21:00:00.000", fill(GAME_OFF, &[&by])),
            ("21:00:01.500", fill(GAME_ON, &[&"Wow.exe"])),
            ("21:30:00.000", switch(Mode::Desktop, &by)),
        ]);
        let all = parse(&text);
        assert_eq!(all.iter().map(|e| e.lines.len()).collect::<Vec<_>>(), [1, 1, 1, 2]);
        assert_eq!(all[3].lines[0], "20:00:00.000  game doom.exe started");
    }

    #[test]
    fn foreign_lines_are_skipped() {
        assert!(parse("мусор\n\n12:00 без даты\n23.12 12:00:00.000 старый вид\n").is_empty());
    }

    #[test]
    fn every_line_has_its_russian_pair() {
        let gaps = |s: &str| s.matches("{}").count();
        for (en, ru) in IN_RUSSIAN {
            assert_eq!(gaps(en), gaps(ru), "{en}");
        }
        let by = [By::Tray, By::Window, By::Command, By::Start, By::Button, By::Returned].map(|b| b.to_string());
        for word in by.iter().map(String::as_str).chain(Mode::ALL.map(Mode::token)).chain(DETAILS) {
            assert_ne!(in_russian(word), word);
        }
    }

    #[test]
    fn values_are_translated_too() {
        let text = fill(FAILED, &[&fill(STAYED, &[&"1K 480"])]);
        assert_eq!(in_russian(&text), "ошибка: монитор не перешёл в 1K 480");
        let text = switch(Mode::Game, &By::Tray);
        assert_eq!(in_russian(&text), "быстрый режим (1K 480), причина: значок в трее, окон 15");
        assert_eq!(in_russian("something else"), "something else");
    }
}
