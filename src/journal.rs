//! Журнал `dualmode.log` рядом с настройками.

use crate::history::Day;
use std::fs::{OpenOptions, metadata, rename};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::SystemTimeToFileTime;

const LIMIT: u64 = 1024 * 1024;

static PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn open(path: PathBuf) {
    if metadata(&path).is_ok_and(|m| m.len() > LIMIT) {
        let _ = rename(&path, path.with_extension("old.log"));
    }
    let _ = PATH.set(path);
}

pub fn today() -> Day {
    let t = unsafe { GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay)
}

/// Сколько дней от `day` до `today`.
pub fn days_between(day: Day, today: Day) -> Option<u64> {
    let number = |day: Day| {
        let t = SYSTEMTIME { wYear: day.0, wMonth: day.1, wDay: day.2, ..Default::default() };
        let mut f = FILETIME::default();
        unsafe { SystemTimeToFileTime(&t, &mut f) }.ok()?;
        Some((u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime)) / (24 * 3600 * 10_000_000))
    };
    number(today)?.checked_sub(number(day)?)
}

pub fn line(s: &str) {
    let Some(p) = PATH.get() else { return };
    let t = unsafe { GetLocalTime() };
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
        let (year, month, day, hour) = (t.wYear, t.wMonth, t.wDay, t.wHour);
        let (min, sec, ms) = (t.wMinute, t.wSecond, t.wMilliseconds);
        let _ = writeln!(f, "{year}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}.{ms:03} {s}");
    }
}

/// Пишет строку по образцу из `history`: `log!(READY, ms, setup)`.
#[macro_export]
macro_rules! log {
    ($line:ident $(, $value:expr)*) => {
        $crate::journal::line(&$crate::history::fill($crate::history::$line, &[$(&$value),*]))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yesterday_may_be_in_another_month() {
        assert_eq!(days_between((2026, 12, 25), (2026, 12, 25)), Some(0));
        assert_eq!(days_between((2026, 12, 31), (2027, 1, 1)), Some(1));
        assert_eq!(days_between((2028, 2, 28), (2028, 3, 1)), Some(2));
        assert_eq!(days_between((2027, 1, 1), (2026, 12, 31)), None);
    }
}
