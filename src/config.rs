//! Настройки `dualmode.ini` рядом с программой. Меняет их окно, файл остаётся понятным и для правки руками.

use crate::layout::Mode;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub path: PathBuf,
    /// Переключать режим вместе с играми из `games`.
    pub auto: bool,
    /// Имена exe игр. Их окна программа не трогает, даже когда `auto` выключен.
    pub games: Vec<String>,
    pub return_delay: u32,
    /// Запуски игр с этими ключами командной строки за игру не считать.
    pub skip: Vec<String>,
    /// Прятать в быстром режиме окна двухрежимного монитора.
    pub hide: bool,
    /// Программы, окна которых не трогать.
    pub exclude: Vec<String>,
    /// Загружать вместе с режимом профиль монитора.
    pub profiles: bool,
    /// Номер профиля для каждого режима, в порядке `Mode::ALL`.
    pub profile: [u32; 2],
    /// Режим после загрузки ПК: 0 - тот, в котором его выключили, 1 - обычный, 2 - быстрый.
    pub start: u32,
    /// Тема окна: 0 - как в Windows, 1 - тёмная, 2 - светлая.
    pub theme: u32,
    /// Язык: 0 - как в Windows, остальные - в `lang`.
    pub language: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            auto: true,
            games: Vec::new(),
            return_delay: 5,
            skip: Vec::new(),
            hide: true,
            exclude: Vec::new(),
            profiles: false,
            profile: [1, 2],
            start: 0,
            theme: 0,
            language: 0,
        }
    }
}

/// Меньше нельзя: античиты при запуске закрывают игру и через 1-2 с открывают снова.
pub const DELAY_MIN: u32 = 3;
pub const DELAY_MAX: u32 = 60;

/// Есть ли программа в списке: имена exe Windows не различает по регистру.
pub fn has(list: &[String], exe: &str) -> bool {
    list.iter().any(|e| e.eq_ignore_ascii_case(exe))
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let lines = text.lines().map(str::trim).filter(|l| !l.starts_with([';', '#', '[']));
    let mut pairs = lines.filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim()));
    pairs.find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
}

impl Config {
    /// Читает настройки; файла нет - создаёт его.
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(text.trim_start_matches('\u{feff}'), path),
            Err(_) => {
                let c = Self { path: path.into(), ..Self::default() };
                c.save();
                c
            }
        }
    }

    fn parse(text: &str, path: &Path) -> Self {
        let d = Self::default();
        let on = |k: &str, or: bool| value(text, k).map_or(or, |v| v == "1");
        let number = |k: &str, or: u32| value(text, k).and_then(|v| v.parse().ok()).unwrap_or(or);
        let list = |k: &str| -> Vec<String> {
            let all = value(text, k).unwrap_or_default().split(',');
            all.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
        };
        Self {
            path: path.into(),
            auto: on("AutoSwitch", d.auto),
            games: list("Games"),
            return_delay: number("ReturnDelay", d.return_delay).clamp(DELAY_MIN, DELAY_MAX),
            skip: list("SkipArgs"),
            hide: on("HideWindows", d.hide),
            exclude: list("Exclude"),
            profiles: on("Profiles", d.profiles),
            profile: [("ProfileDesktop", d.profile[0]), ("ProfileGame", d.profile[1])].map(|(k, or)| number(k, or).clamp(1, 2)),
            start: number("StartMode", d.start).min(2),
            theme: number("Theme", d.theme).min(2),
            language: number("Language", d.language).min(2),
        }
    }

    fn text(&self) -> String {
        let bit = |b: bool| if b { '1' } else { '0' };
        format!(
            "\
; DualMode settings. The program window changes them, editing by hand works too

; 1 - switch to the fast mode while a game from the list is running, and back after it closes
AutoSwitch = {}

; Games: exe names, comma separated. Their windows are never minimized or moved
Games = {}

; Seconds to wait after a game closes before switching back
ReturnDelay = {}

; Ignore games started with these command line keys, comma separated
SkipArgs = {}

; 1 - in the fast mode the windows of the monitor stay minimized and return to their places after it; 0 - they stay visible
HideWindows = {}

; Programs whose windows are left alone: exe names, comma separated
Exclude = {}

; 1 - together with the mode load a picture profile saved in the monitor; below is its number for each mode
Profiles = {}
ProfileDesktop = {}
ProfileGame = {}

; Mode after the PC starts: 0 - the one it was shut down in, 1 - desktop, 2 - fast
StartMode = {}

; Theme: 0 - as in Windows, 1 - dark, 2 - light
Theme = {}

; Language: 0 - as in Windows, 1 - English, 2 - Russian
Language = {}
",
            bit(self.auto),
            self.games.join(", "),
            self.return_delay,
            self.skip.join(", "),
            bit(self.hide),
            self.exclude.join(", "),
            bit(self.profiles),
            self.profile[0],
            self.profile[1],
            self.start,
            self.theme,
            self.language,
        )
    }

    /// Записывает настройки заменой файла: другой процесс не прочитает его недописанным.
    pub fn save(&self) -> bool {
        let new = self.path.with_extension("new");
        fs::write(&new, self.text()).and_then(|()| fs::rename(&new, &self.path)).is_ok()
    }

    pub fn is_game(&self, exe: &str) -> bool {
        has(&self.games, exe)
    }

    /// Окна этой программы остаются как есть.
    pub fn leaves_alone(&self, exe: &str) -> bool {
        self.is_game(exe) || has(&self.exclude, exe)
    }

    /// Режим, который включать к загрузке ПК; `None` - не трогать.
    pub fn start_mode(&self) -> Option<Mode> {
        match self.start {
            1 => Some(Mode::Desktop),
            2 => Some(Mode::Game),
            _ => None,
        }
    }

    /// Профиль монитора для режима; `None` - менять только режим.
    pub fn profile_of(&self, m: Mode) -> Option<u32> {
        self.profiles.then_some(self.profile[m as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let c = Config::parse("", Path::new("x.ini"));
        assert_eq!(c, Config { path: "x.ini".into(), ..Config::default() });
    }

    #[test]
    fn saved_text_reads_back() {
        let c = Config {
            path: "x.ini".into(),
            auto: false,
            games: vec!["doom.exe".into(), "Wow.exe".into()],
            return_delay: 10,
            skip: vec!["-editor".into()],
            hide: false,
            exclude: vec!["obs64.exe".into()],
            profiles: true,
            profile: [2, 1],
            start: 2,
            theme: 2,
            language: 1,
        };
        assert_eq!(Config::parse(&c.text(), Path::new("x.ini")), c);
    }

    #[test]
    fn bad_values_fall_back() {
        let c = Config::parse("autoswitch = 0\n; Theme = 2\nTheme = x\nReturnDelay = 0\nProfileGame = 9\n", Path::new("x"));
        assert_eq!((c.auto, c.theme, c.return_delay, c.profile), (false, 0, DELAY_MIN, [1, 2]));
    }

    #[test]
    fn game_windows_are_left_alone() {
        let c = Config::parse("Games = doom.exe\nExclude = obs64.exe\n", Path::new("x"));
        assert!(c.is_game("DOOM.EXE") && c.leaves_alone("doom.exe") && c.leaves_alone("OBS64.exe"));
        assert!(!c.is_game("obs64.exe") && !c.leaves_alone("chrome.exe"));
    }
}
