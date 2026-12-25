//! Значок в трее: режим монитора видно сразу, меню по правому щелчку.

use crate::lang::t;
use crate::layout::Mode;
use crate::monitors::Dual;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, w};

pub const OPEN: usize = 1;
pub const GAME: usize = 2;
pub const DESKTOP: usize = 3;
pub const EXIT: usize = 4;

pub struct Tray {
    window: HWND,
    message: u32,
    icon: HICON,
}

fn fill<const N: usize>(dst: &mut [u16; N], s: &str) {
    for (d, c) in dst.iter_mut().zip(s.encode_utf16().take(N - 1).chain([0])) {
        *d = c;
    }
}

/// Какая доля точки лежит внутри квадрата со скруглёнными углами.
fn cover(x: i32, y: i32, size: i32) -> f32 {
    let (half, r) = (size as f32 / 2.0, size as f32 * 0.22);
    let d = |v: i32| ((v as f32 + 0.5 - half).abs() - (half - r)).max(0.0);
    (r - d(x).hypot(d(y)) + 0.5).clamp(0.0, 1.0)
}

/// Скруглённый квадрат с подписью режима: обычный синий, быстрый зелёный. Монитора нет - серый с вопросом.
fn draw(dual: Option<&Dual>, dpi: u32) -> HICON {
    let label = dual.map_or("?", |d| d.spec(d.mode).name());
    let color = match dual.map(|d| d.mode) {
        Some(Mode::Desktop) => 0x00EB_6F2F,
        Some(Mode::Game) => 0x0061_9D1F,
        None => 0x0070_7070,
    };
    unsafe {
        let size = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
        let old = SelectObject(dc, bmp.into());
        let mut r = RECT { left: 0, top: 0, right: size, bottom: size };
        let brush = CreateSolidBrush(COLORREF(color));
        FillRect(dc, &r, brush);
        let mut lf =
            LOGFONTW { lfHeight: -(size * 11 / 16), lfWeight: 700, lfQuality: ANTIALIASED_QUALITY, ..Default::default() };
        fill(&mut lf.lfFaceName, "Segoe UI");
        let font = CreateFontIndirectW(&lf);
        SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut t: Vec<u16> = label.encode_utf16().collect();
        DrawTextW(dc, &mut t, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP);
        let _ = GdiFlush();
        if !bits.is_null() {
            let points = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
            for (i, p) in points.iter_mut().enumerate() {
                let alpha = cover(i as i32 % size, i as i32 / size, size) * 255.0;
                *p = *p & 0x00FF_FFFF | (alpha as u32) << 24;
            }
        }
        SelectObject(dc, old);
        let mask = CreateBitmap(size, size, 1, 1, Some(vec![0u8; (size * size) as usize].as_ptr() as *const _));
        let info = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: bmp, ..Default::default() };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteDC(dc);
        for o in [bmp.into(), mask.into(), font.into(), HGDIOBJ::from(brush)] {
            let _ = DeleteObject(o);
        }
        ReleaseDC(None, screen);
        icon
    }
}

impl Tray {
    pub fn new(window: HWND, message: u32) -> Self {
        let mut t = Self { window, message, icon: HICON::default() };
        t.update(None, 96);
        t
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.window, uID: 1, ..Default::default() }
    }

    /// Показывает режим. Значка ещё нет (вход в Windows, перезапуск проводника) - добавляет его.
    pub fn update(&mut self, dual: Option<&Dual>, dpi: u32) {
        let icon = draw(dual, dpi);
        let mut d = self.data();
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = self.message;
        d.hIcon = icon;
        let state = dual.map_or_else(|| t("monitor not found", "монитор не найден").into(), |d| d.label(d.mode));
        fill(&mut d.szTip, &format!("DualMode: {state}"));
        unsafe {
            if !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
                let _ = Shell_NotifyIconW(NIM_ADD, &d);
            }
            let _ = DestroyIcon(self.icon);
        }
        self.icon = icon;
    }

    pub fn balloon(&self, text: &str) {
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = NIIF_WARNING;
        fill(&mut d.szInfoTitle, "DualMode");
        fill(&mut d.szInfo, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

/// Меню в теме Windows: тёмное у тёмной. Функция SetPreferredAppMode в uxtheme.dll имени не имеет, только номер.
pub fn follow_windows_theme() {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const ALLOW_DARK: i32 = 1;
    unsafe {
        let Ok(lib) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(f) = GetProcAddress(lib, PCSTR(SET_PREFERRED_APP_MODE as *const u8)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(ALLOW_DARK);
        }
    }
}

/// Меню у курсора; возвращает номер выбранного пункта или 0. Режимы, которые программа включить не может, серые.
pub fn menu(window: HWND, dual: Option<&Dual>) -> usize {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        let add = |id: usize, text: &str, flags: MENU_ITEM_FLAGS| {
            let _ = AppendMenuW(m, MF_STRING | flags, id, &HSTRING::from(text));
        };
        let line = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        add(OPEN, t("Open DualMode", "Открыть DualMode"), MF_ENABLED);
        line();
        for (id, mode) in [(DESKTOP, Mode::Desktop), (GAME, Mode::Game)] {
            let Some(d) = dual else { continue };
            let can = if d.control.is_some() { MF_ENABLED } else { MF_GRAYED };
            add(id, &d.label(mode), can | if d.mode == mode { MF_CHECKED } else { MF_UNCHECKED });
        }
        if dual.is_some() {
            line();
        }
        add(EXIT, t("Exit", "Выход"), MF_ENABLED);
        let _ = SetMenuDefaultItem(m, OPEN as u32, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // без активного окна меню не закрывается щелчком мимо
        let _ = SetForegroundWindow(window);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, window, None);
        let _ = DestroyMenu(m);
        r.0 as usize
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}
