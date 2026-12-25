//! Язык программы: английский или русский. По умолчанию как в Windows, но его можно выбрать.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

/// Значения настройки `Language`; ноль - язык Windows.
pub const ENGLISH: u32 = 1;
pub const RUSSIAN: u32 = 2;

static IS_RUSSIAN: AtomicBool = AtomicBool::new(false);

/// Язык Windows. Младшие 10 бит его кода - сам язык, остальные - страна.
pub fn of_windows() -> u32 {
    const LANGUAGE: u16 = 0x3FF;
    const LANG_RUSSIAN: u16 = 0x19;
    let code = unsafe { GetUserDefaultUILanguage() };
    if code & LANGUAGE == LANG_RUSSIAN { RUSSIAN } else { ENGLISH }
}

pub fn set(choice: u32) {
    let language = if choice == 0 { of_windows() } else { choice };
    IS_RUSSIAN.store(language == RUSSIAN, Ordering::Relaxed);
}

pub fn is_russian() -> bool {
    IS_RUSSIAN.load(Ordering::Relaxed)
}

/// Строка на языке программы.
pub fn t(en: &'static str, ru: &'static str) -> &'static str {
    if is_russian() { ru } else { en }
}

/// То же с подстановками, как у `format!`.
#[macro_export]
macro_rules! tr {
    ($en:literal, $ru:literal $(, $arg:expr)* $(,)?) => {
        if $crate::lang::is_russian() { format!($ru $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
