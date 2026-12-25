//! Программа в трее: скрытое окно, значок, редкие события окон, завершение Windows.

use crate::config::Config;
use crate::engine::{Engine, Event, Job};
use crate::games::{Game, Watch};
use crate::history::{self, By};
use crate::lang::{self, t};
use crate::layout::{Mode, WINDOW_EXE};
use crate::log;
use crate::monitors::{self, Dual};
use crate::signals::SIGNALS;
use crate::tray::{self, Tray};
use crate::{autostart, ddc, journal, known, wins};
use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOW, WTSQuerySessionInformationW,
    WTSRegisterSessionNotification, WTSSessionInfo,
};
use windows::Win32::System::Threading::SetProcessShutdownParameters;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const CLASS: PCWSTR = w!("DualModeApp");
/// Окно программы: класс, который даёт ему winit, и заголовок.
const WINDOW: (PCWSTR, PCWSTR) = (w!("Window Class"), w!("DualMode"));

const WM_TRAY: u32 = WM_APP + 1;
const WM_EVENT: u32 = WM_APP + 2;
const WM_GAME: u32 = WM_APP + 3;
/// Команда от другого процесса: wParam - `Command`, lParam - 1, если она из окна программы.
const WM_COMMAND_LINE: u32 = WM_APP + 4;
/// Окно сохранило настройки.
const WM_SETTINGS: u32 = WM_APP + 5;
const TIMER_SNAPSHOT: usize = 1;
const TIMER_RETURN: usize = 2;
const TIMER_GAME: usize = 3;
const TIMER_LOGON: usize = 4;
/// Программу запустил вход в Windows, если он был не раньше.
const LOGON_LIMIT: Duration = Duration::from_secs(180);
const LOGON_POLL: u32 = 1000;
const GAME_POLL: u32 = 300;
/// Сколько ждать окно запущенной игры: иногда оно появляется через 20 с.
const GAME_LIMIT: Duration = Duration::from_secs(120);
/// Сколько ждать запуска программы в трее, чтобы открыть её окно.
const START_LIMIT: Duration = Duration::from_secs(5);
/// Сколько ждать её закрытия: сначала она вернёт окна на места.
const STOP_LIMIT: Duration = Duration::from_secs(30);
const SNAPSHOT_DELAY: u32 = 700;
const SPI_WORK_AREA: usize = 0x2F;
/// При выключении ПК закрываться после других программ: смена режима двигает окна, а они ещё запоминают свои места.
const CLOSE_LAST: u32 = 0x100;

#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    Toggle = 1,
    Desktop = 2,
    Game = 3,
    Exit = 4,
    Status = 5,
    Open = 6,
}

struct App {
    config: Config,
    tray: Tray,
    dual: Option<Dual>,
    dpi: u32,
    watch: Option<Watch>,
    /// Игра, которая идёт или закрылась последней.
    game: Option<Game>,
    /// Когда она запустилась; `None` - закрыта.
    started: Option<Instant>,
    /// До игры был обычный режим: вернуть его, когда она закроется.
    back: bool,
    taskbar_created: u32,
}

/// Отдельно от `APP`: задания должны доходить и тогда, когда открыто меню.
static JOBS: OnceLock<Sender<Job>> = OnceLock::new();

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn send(job: Job) {
    if let Some(j) = JOBS.get() {
        let _ = j.send(job);
    }
}

fn switch(to: Option<Mode>, by: By) {
    SIGNALS.busy.store(true, Ordering::Relaxed);
    send(Job::Switch(to, by));
}

pub fn folder() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Into::into)).unwrap_or_default()
}

pub fn journal_path() -> PathBuf {
    folder().join("dualmode.log")
}

pub fn config_path() -> PathBuf {
    folder().join("dualmode.ini")
}

pub fn monitors_path() -> PathBuf {
    folder().join("monitors.txt")
}

fn find(class: PCWSTR, title: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowW(class, title) }.ok().filter(|h| !h.is_invalid())
}

/// Скрытое окно программы в трее.
pub fn running() -> Option<HWND> {
    find(CLASS, PCWSTR::null())
}

/// Показывает уже открытое окно программы; `false` - его нет.
pub fn show_window() -> bool {
    let Some(h) = find(WINDOW.0, WINDOW.1) else { return false };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
    true
}

/// Передаёт команду программе в трее; ответ - биты: 1 занята, 2 обычный режим, 4 быстрый.
pub fn ask(h: HWND, c: Command, from_window: bool) -> Option<usize> {
    let mut out = 0usize;
    let (c, by) = (WPARAM(c as usize), LPARAM(from_window.into()));
    let r = unsafe { SendMessageTimeoutW(h, WM_COMMAND_LINE, c, by, SMTO_ABORTIFHUNG, 2000, Some(&mut out)) };
    (r.0 != 0).then_some(out)
}

/// Сообщает программе в трее, что настройки в файле изменились.
pub fn settings_changed(h: HWND) {
    unsafe {
        let _ = PostMessageW(Some(h), WM_SETTINGS, WPARAM(0), LPARAM(0));
    }
}

/// Ставит (`on`) или убирает задачу Планировщика; программа в трее закрывается, а новая задача запускает её снова. Нет
/// прав администратора - дело доделывает копия с правами: `user` есть только у неё, второй раз она прав не просит.
pub fn install(on: bool, user: Option<String>) -> windows::core::Result<()> {
    if user.is_none() && !autostart::is_admin() {
        return autostart::elevated(if on { "install" } else { "uninstall" });
    }
    let start = Instant::now();
    while let Some(h) = running().filter(|_| start.elapsed() < STOP_LIMIT) {
        ask(h, Command::Exit, false);
        std::thread::sleep(Duration::from_millis(100));
    }
    if on { autostart::install(&user.unwrap_or_else(autostart::user)) } else { autostart::remove() }
}

/// Программу запустили прямо из архива: он распакован во временную папку, и туда нельзя привязывать автозапуск.
fn ask_to_unpack() {
    lang::set(0);
    let text = t(
        "Unpack the whole archive first: dualmode-window.exe must lie next to this file",
        "Сначала распакуйте архив целиком: рядом с этим файлом должен лежать dualmode-window.exe",
    );
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("DualMode"), MB_ICONWARNING);
    }
}

/// Запуск пользователем: открывает окно, а закрытую программу сначала запускает через Планировщик. В первый раз Windows
/// спросит, дать ли права администратора; без них программа тоже работает, но двигает не все окна.
pub fn open() {
    if !folder().join(WINDOW_EXE).is_file() {
        return ask_to_unpack();
    }
    let start = || if autostart::is_installed() { autostart::start() } else { install(true, None) };
    if running().is_none() && start().is_err() {
        return run(true);
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let start = Instant::now();
    while running().and_then(|h| ask(h, Command::Open, false)).is_none() && start.elapsed() < START_LIMIT {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Работа в трее до выхода; `show` - сразу открыть окно.
pub fn run(show: bool) {
    if running().is_some() {
        return;
    }
    journal::open(journal_path());
    known::open(&monitors_path());
    let config = Config::load(&config_path());
    lang::set(config.language);
    let Some(window) = create_window() else {
        log!(FAILED, history::NO_TRAY);
        return;
    };
    SIGNALS.set_window(window);
    unsafe {
        let _ = SetProcessShutdownParameters(CLOSE_LAST, 0);
        let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
    }
    let (jobs, inbox) = channel();
    let _ = JOBS.set(jobs);
    let hwnd = window.0 as isize;
    let notify = move |e: Event| unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_EVENT, WPARAM(0), LPARAM(Box::into_raw(Box::new(e)) as isize));
    };
    std::panic::set_hook(Box::new(|p| log!(PANIC, p)));
    let engine = Engine::new(inbox, Box::new(notify), config.clone());
    let worker = std::thread::spawn(move || {
        if std::panic::catch_unwind(AssertUnwindSafe(|| engine.run())).is_err() {
            std::process::exit(1);
        }
    });
    tray::follow_windows_theme();
    let watch = Watch::new(config.clone(), move |game| unsafe {
        let game = Box::into_raw(Box::new(game)) as isize;
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_GAME, WPARAM(0), LPARAM(game));
    });
    let app = App {
        tray: Tray::new(window, WM_TRAY),
        dual: None,
        dpi: 96,
        watch,
        game: None,
        started: None,
        back: false,
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        config,
    };
    allow_messages(window, app.taskbar_created);
    APP.with(|a| *a.borrow_mut() = Some(app));
    on_logon(window);
    hook_events();
    if show {
        open_window();
    }
    let mut m = MSG::default();
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    send(Job::Quit);
    let _ = worker.join();
    APP.with(|a| *a.borrow_mut() = None);
    log!(EXIT);
}

fn create_window() -> Option<HWND> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let class =
            WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        let name = PCWSTR::null();
        CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, name, WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None).ok()
    }
}

/// Программа работает с правами администратора: без разрешения сообщения обычных программ до неё не доходят.
fn allow_messages(h: HWND, taskbar_created: u32) {
    for m in [WM_COMMAND_LINE, WM_SETTINGS, taskbar_created] {
        unsafe {
            let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None);
        }
    }
}

/// Только редкие события: смена активного окна, конец перетаскивания, сворачивание. Во время игры их нет.
fn hook_events() {
    for (from, to) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
    ] {
        unsafe {
            SetWinEventHook(from, to, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
    }
}

unsafe extern "system" fn on_event(_h: HWINEVENTHOOK, e: u32, w: HWND, _obj: i32, _child: i32, _thread: u32, _time: u32) {
    match e {
        EVENT_SYSTEM_MOVESIZESTART => SIGNALS.touch(w.0 as isize),
        EVENT_SYSTEM_MINIMIZEEND => send(Job::Opened(w.0 as isize)),
        _ => {}
    }
    unsafe {
        SetTimer(Some(SIGNALS.window()), TIMER_SNAPSHOT, SNAPSHOT_DELAY, None);
    }
}

/// Открывает окно программы отдельным процессом. Открыться поверх других Windows даёт только тому, кого запустила
/// программа на переднем плане, поэтому сначала туда выходит скрытое окно.
fn open_window() {
    send(Job::Look);
    if show_window() {
        return;
    }
    unsafe {
        let _ = SetForegroundWindow(SIGNALS.window());
    }
    match std::process::Command::new(folder().join(WINDOW_EXE)).spawn() {
        Ok(child) => unsafe {
            let _ = AllowSetForegroundWindow(child.id());
        },
        Err(e) => log!(FAILED, history::fill(history::NO_WINDOW, &[&e])),
    }
}

fn on_command(c: usize, from_window: bool) -> usize {
    let by = if from_window { By::Window } else { By::Command };
    let is = |x: Command| c == x as usize;
    if is(Command::Toggle) {
        switch(None, by);
    } else if is(Command::Desktop) {
        switch(Some(Mode::Desktop), by);
    } else if is(Command::Game) {
        switch(Some(Mode::Game), by);
    } else if is(Command::Open) {
        open_window();
    } else if is(Command::Exit) {
        unsafe { PostQuitMessage(0) };
    }
    let mode = match monitors::setup().mode() {
        Some(Mode::Desktop) => 2,
        Some(Mode::Game) => 4,
        None => 0,
    };
    mode | usize::from(SIGNALS.busy.load(Ordering::Relaxed))
}

fn on_tray(h: HWND, click: u32) {
    match click {
        WM_LBUTTONUP => open_window(),
        WM_MBUTTONUP => switch(None, By::Tray),
        WM_RBUTTONUP => on_menu(h),
        _ => {}
    }
}

fn on_menu(h: HWND) {
    let Some(dual) = with(|a| a.dual.clone()) else { return };
    match tray::menu(h, dual.as_ref()) {
        tray::OPEN => open_window(),
        tray::GAME => switch(Some(Mode::Game), By::Tray),
        tray::DESKTOP => switch(Some(Mode::Desktop), By::Tray),
        tray::EXIT => unsafe {
            let _ = DestroyWindow(h);
        },
        _ => {}
    }
}

/// Окно сохранило настройки: применить их без перезапуска.
fn on_settings() {
    with(|a| {
        let config = Config::load(&a.config.path);
        if config != a.config {
            lang::set(config.language);
            a.config = config;
            a.tray.update(a.dual.as_ref(), a.dpi);
            send(Job::Config(a.config.clone()));
            if let Some(w) = &a.watch {
                w.set(a.config.clone());
            }
        }
    });
}

fn on_engine(e: Event) {
    match e {
        Event::Monitor(dual, dpi) => {
            with(|a| {
                (a.dual, a.dpi) = (dual, dpi);
                a.tray.update(a.dual.as_ref(), dpi);
            });
        }
        Event::Failed(text) => {
            with(|a| a.tray.balloon(&history::say(&text)));
        }
    }
}

/// Игра из списка запустилась или закрылась (`None`). Режим после неё возвращается, только если она его и сменила:
/// кто и так сидел в быстром, в нём останется. Монитор без команд переключает сам пользователь.
fn on_game(h: HWND, game: Option<Game>) {
    let on = game.is_some();
    let state = with(|a| {
        a.started = on.then(Instant::now);
        let can = a.dual.as_ref().is_some_and(|d| d.control.is_some());
        a.back |= on && can && a.dual.as_ref().is_some_and(|d| d.mode == Mode::Desktop);
        a.game = game.or(a.game.take());
        (a.game.as_ref().map_or(String::new(), |g| g.exe.clone()), can, a.back, a.config.return_delay)
    });
    let Some((exe, can, back, delay)) = state else { return };
    if on {
        log!(GAME_ON, exe);
    } else {
        log!(GAME_OFF, exe);
    }
    unsafe {
        let _ = KillTimer(Some(h), TIMER_RETURN);
        if on && can {
            switch(Some(Mode::Game), By::Game(exe));
            SetTimer(Some(h), TIMER_GAME, GAME_POLL, None);
        } else if back {
            SetTimer(Some(h), TIMER_RETURN, delay * 1000, None);
        }
    }
}

/// Игра закрылась и за выдержку не открылась снова.
fn after_game() {
    let exe = with(|a| {
        a.back = false;
        a.game.as_ref().map(|g| g.exe.clone())
    });
    switch(Some(Mode::Desktop), By::Game(exe.flatten().unwrap_or_default()));
}

/// Ждёт окно запущенной игры и отдаёт ему фокус. Сама она его не получила бы: Windows отказывает новым программам,
/// если последний ввод был чужой, а при переключении он за DualMode.
fn wait_game(h: HWND) {
    let starting = |a: &mut App| a.started.filter(|t| t.elapsed() < GAME_LIMIT).and(a.game.as_ref()).map(|g| g.pid);
    let Some(pid) = with(starting).flatten() else { return };
    match wins::main_window(pid).filter(|_| !SIGNALS.busy.load(Ordering::Relaxed)) {
        Some(game) if wins::front() != Some(game) => {
            if wins::activate(game) {
                log!(FOCUSED);
            } else {
                log!(NOT_FOCUSED);
            }
        }
        Some(_) => {}
        None => unsafe {
            SetTimer(Some(h), TIMER_GAME, GAME_POLL, None);
        },
    }
}

/// Windows завершает работу: включить режим, выбранный для загрузки ПК. Так он готов ещё до входа, и программы сразу
/// запоминают верный масштаб.
fn on_shutdown() {
    let start = with(|a| a.config.start_mode().map(|m| (m, a.config.profile_of(m)))).flatten();
    let setup = monitors::setup();
    let (Some((mode, profile)), Some(dual), Some(handle)) = (start, &setup.dual, setup.handle()) else { return };
    let Some(control) = dual.control.filter(|_| dual.mode != mode) else { return };
    log!(SHUTDOWN, dual.spec(mode));
    let profile = profile.filter(|_| dual.profiles);
    if let Err(e) = ddc::Switch::prepare(handle, control, profile, mode == Mode::Game).and_then(|c| c.send()) {
        log!(FAILED, e);
    }
}

/// Сколько прошло после входа в Windows.
fn since_logon() -> Option<Duration> {
    let (mut buf, mut size) = (PWSTR::null(), 0);
    unsafe {
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfo, &mut buf, &mut size).ok()?;
        let info = buf.0.cast::<WTSINFOW>().read_unaligned();
        WTSFreeMemory(buf.0.cast());
        let ticks = u64::try_from(info.CurrentTime - info.LogonTime).ok()?;
        Some(Duration::from_nanos(ticks * 100))
    }
}

/// Режим для загрузки ПК не включился при выключении (ПК обесточили): включить его сразу после входа. Монитор может ещё
/// просыпаться, тогда проверить снова.
fn on_logon(h: HWND) {
    let Some(want) = with(|a| a.config.start_mode()).flatten() else { return };
    if since_logon().is_none_or(|t| t > LOGON_LIMIT) {
        return;
    }
    match monitors::setup().mode() {
        Some(mode) if mode != want => switch(Some(want), By::Start),
        Some(_) => {}
        None => unsafe {
            SetTimer(Some(h), TIMER_LOGON, LOGON_POLL, None);
        },
    }
}

unsafe extern "system" fn on_message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_TRAY => on_tray(h, lp.0 as u32),
        WM_EVENT => on_engine(*unsafe { Box::from_raw(lp.0 as *mut Event) }),
        WM_GAME => on_game(h, *unsafe { Box::from_raw(lp.0 as *mut Option<Game>) }),
        WM_SETTINGS => on_settings(),
        WM_COMMAND_LINE => return LRESULT(on_command(wp.0, lp.0 != 0) as isize),
        WM_DISPLAYCHANGE => send(Job::Display),
        WM_WTSSESSION_CHANGE if wp.0 as u32 == WTS_SESSION_UNLOCK => send(Job::Display),
        WM_SETTINGCHANGE if wp.0 == SPI_WORK_AREA => SIGNALS.work_area_changed(),
        WM_TIMER => {
            unsafe {
                let _ = KillTimer(Some(h), wp.0);
            }
            match wp.0 {
                TIMER_SNAPSHOT => send(Job::Snapshot),
                TIMER_RETURN => after_game(),
                TIMER_GAME => wait_game(h),
                TIMER_LOGON => on_logon(h),
                _ => {}
            }
        }
        WM_ENDSESSION if wp.0 != 0 => on_shutdown(),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {
            with(|a| {
                if m == a.taskbar_created {
                    a.tray.update(a.dual.as_ref(), a.dpi);
                }
            });
        }
    }
    unsafe { DefWindowProcW(h, m, wp, lp) }
}
