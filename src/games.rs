//! Игры: какая из списка сейчас идёт, когда запустилась и закрылась, какие вообще есть на этом ПК.

use crate::config::{Config, has};
use crate::monitors::text;
use crate::registry;
use crate::starts::{self, Starts};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, HANDLE, UNICODE_STRING, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, SetEvent,
    WaitForMultipleObjects,
};

/// Перебор процессов, когда сообщений ядра нет: сразу после закрытия игры и без прав администратора.
const POLL: Duration = Duration::from_secs(1);
/// Закрытие игры не отследить (античит не даёт её открыть): проверять, жива ли она, с таким шагом.
const POLL_BLIND: Duration = Duration::from_secs(3);
const COMMAND_LINE: PROCESSINFOCLASS = PROCESSINFOCLASS(60);

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub pid: u32,
    pub exe: String,
}

/// Идущая игра из списка `games`, кроме запущенных с ключами `skip`.
pub fn running(games: &[String], skip: &[String]) -> Option<Game> {
    if games.is_empty() {
        return None;
    }
    let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut more = unsafe { Process32FirstW(list, &mut e) }.is_ok();
    let mut found = None;
    while more && found.is_none() {
        let game = Game { pid: e.th32ProcessID, exe: text(&e.szExeFile) };
        found = Some(game).filter(|g| has(games, &g.exe) && !is_skipped(g.pid, skip));
        more = unsafe { Process32NextW(list, &mut e) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(list);
    }
    found
}

fn is_skipped(pid: u32, skip: &[String]) -> bool {
    !skip.is_empty() && command_line(pid).is_some_and(|c| c.split_whitespace().any(|key| has(skip, key)))
}

/// Командная строка процесса; `None` - её не отдают, как у игры под античитом.
fn command_line(pid: u32) -> Option<String> {
    let mut buf = vec![0u64; 8192];
    let mut n = 0;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let r = NtQueryInformationProcess(p, COMMAND_LINE, buf.as_mut_ptr().cast(), size_of_val(&*buf) as u32, &mut n);
        let _ = CloseHandle(p);
        r.ok().ok()?;
        let s = &*buf.as_ptr().cast::<UNICODE_STRING>();
        (!s.Buffer.is_null()).then(|| String::from_utf16_lossy(std::slice::from_raw_parts(s.Buffer.0, s.Length as usize / 2)))
    }
}

/// Поток, который следит за играми из настроек.
pub struct Watch {
    config: Arc<Mutex<Config>>,
    wake: isize,
}

impl Watch {
    /// `changed` получает игру, когда она запустилась, и `None`, когда закрылась. Застать игру уже идущей - не событие.
    pub fn new(config: Config, changed: impl Fn(Option<Game>) + Send + 'static) -> Option<Self> {
        let wake = unsafe { CreateEventW(None, false, false, None) }.ok()?.0 as isize;
        let config = Arc::new(Mutex::new(config));
        let shared = config.clone();
        std::thread::spawn(move || follow(&shared, HANDLE(wake as *mut _), changed));
        Some(Self { config, wake })
    }

    /// Настройки сменились. Поток будит только то, что касается игр: проснувшись, он принимает идущую игру как есть.
    pub fn set(&self, config: Config) {
        let mut now = self.config.lock().unwrap_or_else(PoisonError::into_inner);
        let same = (now.auto, &now.games, &now.skip) == (config.auto, &config.games, &config.skip);
        *now = config;
        if !same {
            unsafe {
                let _ = SetEvent(HANDLE(self.wake as *mut _));
            }
        }
    }
}

/// Сеанс сообщений ядра сам с программой не закрывается.
impl Drop for Watch {
    fn drop(&mut self) {
        starts::stop();
    }
}

/// Ждёт запуска игры по сообщениям ядра, а её закрытия - на самом процессе. Пока игра идёт, не работает ничего: ни
/// сеанс сообщений, ни этот поток.
fn follow(config: &Mutex<Config>, wake: HANDLE, changed: impl Fn(Option<Game>)) {
    let Ok(started) = (unsafe { CreateEventW(None, false, false, None) }) else { return };
    let mut starts: Option<Starts> = None;
    let mut playing: Option<Game> = None;
    let mut fresh = true;
    loop {
        let c = config.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let watched = c.auto && !c.games.is_empty();
        if fresh {
            starts = None;
        }
        if watched && playing.is_none() && starts.is_none() {
            starts = Starts::new(c.games.clone(), started);
        }
        let now = if watched { running(&c.games, &c.skip) } else { None };
        if !fresh && now.is_some() != playing.is_some() {
            changed(now.clone());
        }
        playing = now;
        if playing.is_some() {
            starts = None;
        }
        let game = playing.as_ref().and_then(|g| unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, g.pid) }.ok());
        let limit = match (watched, &playing) {
            (false, _) => None,
            (true, Some(_)) => game.is_none().then_some(POLL_BLIND),
            (true, None) => starts.is_none().then_some(POLL),
        };
        let handles = [Some(wake), Some(started), game];
        let handles: Vec<HANDLE> = handles.into_iter().flatten().collect();
        let ms = limit.map_or(INFINITE, |t| t.as_millis() as u32);
        fresh = unsafe { WaitForMultipleObjects(&handles, false, ms) } == WAIT_OBJECT_0;
        if let Some(h) = game {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

/// Папки, в которых лежат сами игры.
const SHELVES: [&str; 8] =
    ["common", "Games", "Epic Games", "GOG Games", "Program Files", "Program Files (x86)", "Local", "Programs"];

/// Название игры по её папке: `C:\Games\Need for Speed\speed.exe` - "Need for Speed".
pub fn title(exe: &Path) -> String {
    let folders: Vec<&str> = exe.parent().into_iter().flat_map(Path::iter).filter_map(|f| f.to_str()).collect();
    let on_shelf = folders.iter().rposition(|f| SHELVES.iter().any(|s| s.eq_ignore_ascii_case(f)));
    on_shelf.map_or(folders.last(), |i| folders.get(i + 1)).map_or(String::new(), |f| f.to_string())
}

/// Игры, которые Windows сама узнала на этом ПК (список Xbox Game Bar): пути к exe, которые ещё на месте.
pub fn installed() -> Vec<PathBuf> {
    const GAMES: &str = r"System\GameConfigStore\Children";
    let keys = registry::keys(HKEY_CURRENT_USER, GAMES).into_iter();
    let path = |key: String| registry::string(HKEY_CURRENT_USER, &format!(r"{GAMES}\{key}"), "MatchedExeFullPath");
    let mut out: Vec<PathBuf> = keys.filter_map(path).map(PathBuf::from).collect();
    out.retain(|p| p.is_file());
    out.sort_by_key(|p| p.file_name().unwrap_or_default().to_ascii_lowercase());
    out.dedup_by_key(|p| p.file_name().unwrap_or_default().to_ascii_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_the_game_folder() {
        for (path, want) in [
            (r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life\bin\win64\hl.exe", "Half-Life"),
            (r"D:\Games\Need for Speed\speed.exe", "Need for Speed"),
            (r"C:\Users\me\AppData\Local\WarThunder\win64\aces.exe", "WarThunder"),
            (r"E:\Doom\doom.exe", "Doom"),
            (r"C:\Games\solo.exe", ""),
        ] {
            assert_eq!(title(Path::new(path)), want);
        }
    }
}
