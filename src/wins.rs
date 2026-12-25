//! Окна других программ: снимок, сворачивание, возврат на место.

use crate::config::Config;
use crate::geom::Rect;
use crate::layout::{Layout, Place, Screen, Show, WINDOW_EXE, Win, WinId, screen_of};
use crate::monitors::text;
use std::collections::HashMap;
use std::ffi::c_void;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

fn hwnd(id: WinId) -> HWND {
    HWND(id.hwnd as *mut c_void)
}

fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}

pub fn alive(id: WinId) -> bool {
    unsafe { IsWindow(Some(hwnd(id))).as_bool() && pid(hwnd(id)) == id.pid }
}

pub fn exe_name(pid: u32) -> String {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return "?".into() };
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if !ok {
            return "?".into();
        }
    }
    let path = String::from_utf16_lossy(&buf[..n as usize]);
    path.rsplit('\\').next().unwrap_or("?").to_string()
}

fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    unsafe { GetClassNameW(h, &mut b) };
    text(&b)
}

fn rect(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r.into()
}

fn placement(h: HWND) -> WINDOWPLACEMENT {
    let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe {
        let _ = GetWindowPlacement(h, &mut wp);
    }
    wp
}

fn show(h: HWND) -> Show {
    unsafe {
        if IsIconic(h).as_bool() {
            Show::Min
        } else if IsZoomed(h).as_bool() {
            Show::Max
        } else {
            Show::Normal
        }
    }
}

/// Есть рамка: в полном экране программы её убирают.
fn framed(h: HWND) -> bool {
    WINDOW_STYLE(unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32).contains(WS_THICKFRAME)
}

fn has(h: HWND, style: WINDOW_EX_STYLE) -> bool {
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32).contains(style)
}

fn area(r: Rect) -> i64 {
    r.overlap(r)
}

/// Окно, которое видит пользователь. Скрытые оболочкой (приостановленные приложения из магазина, другой рабочий стол)
/// не берутся: попытка их свернуть или вернуть показала бы их на экране.
fn is_user_window(h: HWND) -> bool {
    let shown = unsafe { IsWindowVisible(h) }.as_bool() && area(rect(h)) > 0;
    if !shown || has(h, WS_EX_NOACTIVATE) || has(h, WS_EX_TRANSPARENT) || SHELL_CLASSES.contains(&class(h).as_str()) {
        return false;
    }
    let mut cloaked = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &raw mut cloaked as *mut c_void, size_of::<u32>() as u32);
    }
    cloaked == 0
}

/// Окно, которое нельзя сворачивать отдельно: диалог прячется вместе с хозяином, а у плавающей панели нет кнопки на
/// панели задач. У окна со скрытым хозяином хозяина всё равно что нет.
fn depends(h: HWND) -> bool {
    let owner = unsafe { GetWindow(h, GW_OWNER) }.ok().filter(|o| !o.is_invalid());
    (has(h, WS_EX_TOOLWINDOW) && !has(h, WS_EX_APPWINDOW)) || owner.is_some_and(is_user_window)
}

unsafe extern "system" fn collect(h: HWND, p: LPARAM) -> BOOL {
    unsafe { (*(p.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

/// Снимок всех окон пользователя, кроме тех, которые по настройкам не трогать. Место свёрнутого окна Windows хранит в
/// его собственном масштабе, а он бывает от прошлого режима: в снимке размер уже пересчитан на масштаб монитора.
pub fn snapshot(screens: &[Screen], config: &Config) -> Layout {
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut wins = Vec::new();
    for h in top_level().into_iter().filter(|h| is_user_window(*h)) {
        let pid = pid(h);
        let exe = names.entry(pid).or_insert_with(|| exe_name(pid)).clone();
        if config.leaves_alone(&exe) {
            continue;
        }
        let wp = placement(h);
        let (state, own, stored) = (show(h), own_dpi(h), Rect::from(wp.rcNormalPosition));
        let normal_on = |s: &Screen| own.map_or(stored, |own| stored.resized(own, s.dpi));
        let screen = screen_of(screens, |s| if state == Show::Min { normal_on(s) } else { rect(h) });
        let normal = screen.map_or(stored, |i| normal_on(&screens[i]));
        wins.push(Win {
            id: WinId { hwnd: h.0 as isize, pid },
            exe,
            show: state,
            to_max: state != Show::Normal && wp.flags.contains(WPF_RESTORETOMAXIMIZED),
            normal,
            rect: if state == Show::Min { normal } else { rect(h) },
            spot: if state == Show::Min { stored } else { rect(h) },
            owned: depends(h),
            full: state != Show::Min && !framed(h) && screen.is_some_and(|i| rect(h).near(screens[i].rect, 2)),
            screen,
        });
    }
    let active = front().filter(|a| wins.iter().any(|w| w.id == *a));
    Layout { screens: screens.to_vec(), wins, active }
}

/// Программы с открытыми окнами и заголовки этих окон, по алфавиту.
pub fn programs() -> Vec<(String, String)> {
    let title = |h: HWND| {
        let mut b = [0u16; 256];
        unsafe { GetWindowTextW(h, &mut b) };
        text(&b)
    };
    let windows = top_level().into_iter().filter(|h| is_user_window(*h));
    let mut all: Vec<_> = windows.map(|h| (exe_name(pid(h)), title(h))).collect();
    all.retain(|(exe, _)| exe != "?" && exe != WINDOW_EXE);
    all.sort_by_key(|(exe, title)| (exe.to_lowercase(), title.is_empty()));
    all.dedup_by(|a, b| a.0 == b.0);
    all
}

/// Самое большое видимое окно процесса: у игры рядом с ним бывают консоль и заставка.
pub fn main_window(of: u32) -> Option<WinId> {
    let mine = top_level().into_iter().filter(|h| pid(*h) == of && is_user_window(*h));
    mine.max_by_key(|h| area(rect(*h))).map(|h| WinId { hwnd: h.0 as isize, pid: of })
}

/// Снимок сделан раньше, чем Windows начала двигать окна: каждое видимое ещё в масштабе своего монитора.
pub fn is_calm(l: &Layout) -> bool {
    let calm = |w: &Win| match (own_dpi(hwnd(w.id)), w.screen) {
        (Some(own), Some(i)) => own == l.screens[i].dpi,
        _ => true,
    };
    l.wins.iter().filter(|w| w.show != Show::Min).all(calm)
}

/// Место окна не зависит от того, какие сейчас мониторы. У свёрнутых окон и программ, которые Windows растягивает
/// сама, она пересчитывает его при чтении.
pub fn is_truthful(w: &Win) -> bool {
    w.show != Show::Min && own_dpi(hwnd(w.id)).is_some()
}

/// Активное окно, если это окно пользователя: не рабочий стол, не панель задач и не свёрнутое.
pub fn front() -> Option<WinId> {
    let h = unsafe { GetForegroundWindow() };
    (is_user_window(h) && show(h) != Show::Min).then(|| WinId { hwnd: h.0 as isize, pid: pid(h) })
}

pub fn show_of(id: WinId) -> Show {
    show(hwnd(id))
}

/// Место курсора и нажата ли кнопка мыши или Win: окна двигают ими. Счётчик простоя Windows не годится, его сбивают и
/// пустые события мыши, которая просто лежит на столе.
pub fn hand() -> ((i32, i32), bool) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        let down = [VK_LBUTTON, VK_LWIN, VK_RWIN].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
        ((p.x, p.y), down)
    }
}

/// На время жизни выключает анимацию сворачивания: иначе десяток окон складывается заметно дольше.
pub struct NoAnimation(i32);

impl NoAnimation {
    pub fn start() -> Self {
        let mut a = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETANIMATION, a.cbSize, Some(&raw mut a as *mut c_void), Default::default());
        }
        let old = a.iMinAnimate;
        Self::set(0);
        Self(old)
    }

    fn set(on: i32) {
        let mut a = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: on };
        unsafe {
            let _ = SystemParametersInfoW(SPI_SETANIMATION, a.cbSize, Some(&raw mut a as *mut c_void), Default::default());
        }
    }
}

impl Drop for NoAnimation {
    fn drop(&mut self) {
        Self::set(self.0);
    }
}

/// Просит окна свернуться, не дожидаясь ответа: зависшая программа не должна остановить переключение.
pub fn minimize(ids: &[WinId]) {
    for id in ids {
        unsafe {
            let _ = ShowWindowAsync(hwnd(*id), SW_SHOWMINNOACTIVE);
        }
    }
}

/// Ждёт, пока окна свернутся; возвращает имена тех, кто не послушался.
pub fn wait_minimized(ids: &[WinId], limit: Duration) -> Vec<String> {
    let end = Instant::now() + limit;
    loop {
        let left: Vec<&WinId> = ids.iter().filter(|id| alive(**id) && show(hwnd(**id)) != Show::Min).collect();
        if left.is_empty() || Instant::now() > end {
            return left.into_iter().map(|id| exe_name(id.pid)).collect();
        }
        sleep(Duration::from_millis(5));
    }
}

/// Масштаб, в котором окно само считает свои размеры; `None` - его растягивает Windows.
fn own_dpi(h: HWND) -> Option<u32> {
    unsafe {
        let ctx = GetWindowDpiAwarenessContext(h);
        (GetAwarenessFromDpiAwarenessContext(ctx) == DPI_AWARENESS_PER_MONITOR_AWARE).then(|| GetDpiForWindow(h))
    }
}

impl Place {
    /// Место обычного состояния в текущем масштабе окна: до цели его дотянет само окно, когда сменит масштаб.
    /// Окну, которое займёт весь экран, Windows это место не пересчитывает, поэтому оно задаётся сразу готовым.
    fn normal_now(&self, h: HWND) -> Rect {
        if self.show == Show::Max {
            return self.normal;
        }
        self.normal.resized(self.dpi, own_dpi(h).unwrap_or(self.dpi))
    }

    /// Где окно сейчас; у свёрнутого - куда оно развернётся.
    pub fn spot(&self) -> Rect {
        let h = hwnd(self.id);
        if self.is_minimized() { placement(h).rcNormalPosition.into() } else { rect(h) }
    }

    /// Окно уже в масштабе монитора, на котором стоит. Свёрнутое его не меняет, ждать нечего.
    pub fn is_scaled(&self) -> bool {
        let h = hwnd(self.id);
        let (mut x, mut y) = (0, 0);
        let known = unsafe {
            GetDpiForMonitor(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut x, &mut y).is_ok()
        };
        !known || self.is_minimized() || own_dpi(h).is_none_or(|own| own == x)
    }

    pub fn is_minimized(&self) -> bool {
        show(hwnd(self.id)) == Show::Min
    }

    /// Программа разбирает свои сообщения: прошлые команды до неё уже дошли.
    pub fn answers(&self) -> bool {
        let flags = SMTO_ABORTIFHUNG | SMTO_BLOCK;
        unsafe { SendMessageTimeoutW(hwnd(self.id), WM_NULL, WPARAM(0), LPARAM(0), flags, 10, None).0 != 0 }
    }

    /// Состояние (обычное, развёрнуто, свёрнуто) то, что задумано: иначе его уже сменил пользователь.
    pub fn same_show(&self) -> bool {
        !alive(self.id) || self.owned || show(hwnd(self.id)) == self.show
    }

    /// Окно уже там, где должно быть.
    pub fn done(&self) -> bool {
        let h = hwnd(self.id);
        if !alive(self.id) {
            return true;
        }
        let now = show(h);
        let on_screen = || rect(h).overlap(self.screen) * 2 > area(rect(h));
        if self.left_full() {
            return now != Show::Min && on_screen();
        }
        if now != self.show {
            return self.owned;
        }
        match now {
            Show::Normal => rect(h).near(self.rect, 2),
            Show::Max => on_screen(),
            Show::Min => self.owned || Rect::from(placement(h).rcNormalPosition).near(self.normal_now(h), 2),
        }
    }

    /// Программа сама вышла из полного экрана.
    pub fn left_full(&self) -> bool {
        self.full && alive(self.id) && framed(hwnd(self.id))
    }

    /// Команда окну встать на место. Видимое переносится как есть: программа получает честную смену масштаба и сама
    /// пересчитывает размер, поэтому он задан в её нынешнем масштабе. Свёрнутое показывается в два шага: развернуться
    /// на весь экран без фокуса оно может только по пометке WPF_RESTORETOMAXIMIZED, сделанной заранее.
    pub fn step(&self) {
        let h = hwnd(self.id);
        if !alive(self.id) || unsafe { IsHungAppWindow(h).as_bool() } {
            return;
        }
        let now = show(h);
        if self.owned || (now != Show::Min && (now == self.show || self.full)) {
            let scales = now == Show::Normal && !self.full;
            let r = if scales { self.rect.resized(self.dpi, own_dpi(h).unwrap_or(self.dpi)) } else { self.rect };
            let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
            unsafe {
                let _ = SetWindowPos(h, None, r.l, r.t, r.w(), r.h(), flags);
            }
            return;
        }
        self.set_placement(SW_SHOWMINNOACTIVE);
        if self.show != Show::Min {
            unsafe {
                let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            }
        }
    }

    /// Развёрнутое окно уже на своём мониторе: вернуть и место, куда оно встанет, если его уменьшить. `false` - оно
    /// и так верное.
    pub fn fix_normal(&self) -> bool {
        let stored = || Rect::from(placement(hwnd(self.id)).rcNormalPosition);
        let wrong = self.show == Show::Max && alive(self.id) && !stored().near(self.normal, 2);
        if wrong {
            self.set_placement(SW_SHOWNA);
        }
        wrong
    }

    fn set_placement(&self, show: SHOW_WINDOW_CMD) {
        let h = hwnd(self.id);
        let max = if self.to_max { WPF_RESTORETOMAXIMIZED } else { WINDOWPLACEMENT_FLAGS(0) };
        let wp = WINDOWPLACEMENT {
            flags: WPF_ASYNCWINDOWPLACEMENT | max,
            showCmd: show.0 as u32,
            rcNormalPosition: self.normal_now(h).into(),
            ..placement(h)
        };
        unsafe {
            let _ = SetWindowPlacement(h, &wp);
        }
    }
}

fn wait_for(ms: u64, ready: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_millis(ms);
    while !ready() && Instant::now() < end {
        sleep(Duration::from_millis(10));
    }
}

/// Лечит мыло и размер у окна, свёрнутого на соседнем мониторе во время смены режима: программа рисует в чужом масштабе,
/// Windows растягивает картинку. Помогает только настоящая смена масштаба: окно на миг уходит за нижний край монитора
/// `other`, оставив там полоску в 2 точки, и возвращается на место из `p`.
pub fn refresh_scale(p: &Place, other: &Screen) {
    let h = hwnd(p.id);
    sleep(Duration::from_millis(200));
    let (true, Some(dpi)) = (alive(p.id) && show(h) != Show::Min, own_dpi(h)) else { return };
    if dpi == other.dpi {
        return;
    }
    let (max, edge) = (show(h) == Show::Max, other.rect);
    let back = if max { rect(h) } else { p.normal };
    let go = |r: Rect| unsafe {
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
        let _ = SetWindowPos(h, None, r.l, r.t, r.w(), r.h(), flags);
    };
    go(Rect::xywh(edge.l, edge.b - 2, back.w(), back.h()));
    wait_for(1000, || own_dpi(h) != Some(dpi));
    for _ in 0..3 {
        go(if max { back } else { back.resized(dpi, own_dpi(h).unwrap_or(dpi)) });
        wait_for(700, || own_dpi(h) == Some(dpi) && rect(h).near(back, 2));
        if rect(h).near(back, 2) {
            break;
        }
    }
}

fn top_level() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut all as isize));
    }
    all
}

/// Возвращает порядок окон друг над другом на каждом мониторе; `places` идут снизу вверх. Каждое окно ставится под
/// соседа: просьбу фоновой программы поднять чужое окно наверх Windows не выполняет. Окна "поверх всех" пропускаются,
/// иначе поставленное под них само стало бы таким. `false` - порядок и так верный.
pub fn stack(places: &[Place]) -> bool {
    let all = top_level();
    let mut screens: Vec<Rect> = places.iter().map(|p| p.screen).collect();
    screens.dedup();
    let mut changed = false;
    for s in screens {
        let takes_part = |p: &&Place| p.screen == s && p.show != Show::Min && !p.owned && alive(p.id);
        let mut want: Vec<&Place> = places.iter().rev().filter(takes_part).collect();
        want.retain(|p| !has(hwnd(p.id), WS_EX_TOPMOST));
        let have = all.iter().filter(|h| want.iter().any(|p| hwnd(p.id) == **h));
        if have.copied().eq(want.iter().map(|p| hwnd(p.id))) {
            continue;
        }
        changed = true;
        want.retain(|p| p.answers());
        for pair in want.windows(2) {
            let (above, h) = (hwnd(pair[0].id), hwnd(pair[1].id));
            unsafe {
                let _ = SetWindowPos(h, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
    changed
}

fn tap(keys: &[VIRTUAL_KEY]) {
    let key = |k: VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() } },
    };
    let all: Vec<INPUT> = keys.iter().flat_map(|k| [key(*k, KEYBD_EVENT_FLAGS(0)), key(*k, KEYEVENTF_KEYUP)]).collect();
    unsafe {
        SendInput(&all, size_of::<INPUT>() as i32);
    }
}

/// Впереди игра: не отнимать у неё фокус и не нажимать клавиши.
pub fn in_game(config: &Config) -> bool {
    config.is_game(&exe_name(pid(unsafe { GetForegroundWindow() })))
}

/// Делает окно активным. Windows разрешает это только тому, кто последним получил ввод, поэтому перед этим
/// нажимается клавиша, которой не существует.
pub fn activate(id: WinId) -> bool {
    let h = hwnd(id);
    if !alive(id) || unsafe { GetForegroundWindow() } == h {
        return alive(id);
    }
    tap(&[VIRTUAL_KEY(0xE8)]);
    unsafe {
        let _ = SetForegroundWindow(h);
    }
    for _ in 0..30 {
        if unsafe { GetForegroundWindow() } == h {
            return true;
        }
        sleep(Duration::from_millis(10));
    }
    false
}

/// Возвращает окно в полный экран клавишей F11, как это сделал бы пользователь. Клавиша достаётся активному окну,
/// поэтому фокус остаётся на нём, пока программа её не выполнит.
pub fn full_again(p: &Place) -> bool {
    if !activate(p.id) {
        return false;
    }
    sleep(Duration::from_millis(300));
    tap(&[VK_F11]);
    for _ in 0..30 {
        sleep(Duration::from_millis(50));
        if !p.left_full() {
            return true;
        }
    }
    false
}
