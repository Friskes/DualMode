//! Общее между главным потоком, который получает сообщения Windows, и рабочим, который двигает окна.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::HWND;

pub static SIGNALS: Signals = Signals::new();

pub struct Signals {
    /// Когда панель задач последний раз заняла место: вслед за этим система сдвигает и окна.
    work_area: AtomicU64,
    window: AtomicIsize,
    /// Идёт переключение, видимые окна ещё не на местах.
    pub busy: AtomicBool,
    /// Окна, которые пользователь сам двигал с начала переключения.
    touched: Mutex<Vec<isize>>,
}

/// Миллисекунды от запуска программы.
pub fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

impl Signals {
    const fn new() -> Self {
        Self {
            work_area: AtomicU64::new(0),
            window: AtomicIsize::new(0),
            busy: AtomicBool::new(false),
            touched: Mutex::new(Vec::new()),
        }
    }

    pub fn set_window(&self, h: HWND) {
        self.window.store(h.0 as isize, Ordering::Relaxed);
    }

    pub fn window(&self) -> HWND {
        HWND(self.window.load(Ordering::Relaxed) as *mut _)
    }

    pub fn work_area_changed(&self) {
        self.work_area.store(now(), Ordering::Relaxed);
    }

    pub fn work_area_at(&self) -> u64 {
        self.work_area.load(Ordering::Relaxed)
    }

    pub fn touch(&self, hwnd: isize) {
        self.lock().push(hwnd);
    }

    pub fn clear_touched(&self) {
        self.lock().clear();
    }

    pub fn is_touched(&self, hwnd: isize) -> bool {
        self.lock().contains(&hwnd)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<isize>> {
        self.touched.lock().unwrap_or_else(|e| e.into_inner())
    }
}
