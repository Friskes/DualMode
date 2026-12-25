//! Программа в трее и её командная строка.

#![windows_subsystem = "windows"]

use dualmode::app::{self, Command};
use dualmode::config::Config;
use dualmode::lang::{self, t};
use dualmode::{known, monitors};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

const HELP: (&str, &str) = (
    "\
dualmode            open the window, starting the program first if it is closed
dualmode tray       start only the tray icon
dualmode toggle     switch to the other mode
dualmode desktop    desktop mode: more pixels, lower refresh rate
dualmode game       fast mode: fewer pixels, higher refresh rate
dualmode status     current mode
dualmode exit       close the program
dualmode install    start with Windows and with administrator rights; the first start does it by itself
dualmode uninstall  close the program and undo install
Mode commands wait until the switch is over. Exit code: 0 - the mode is on, 1 - it is not.",
    "\
dualmode            открыть окно, а закрытую программу сначала запустить
dualmode tray       запустить только значок в трее
dualmode toggle     сменить режим
dualmode desktop    обычный режим: точек больше, частота ниже
dualmode game       быстрый режим: точек меньше, частота выше
dualmode status     текущий режим
dualmode exit       закрыть программу
dualmode install    запускать вместе с Windows и с правами администратора; первый запуск делает это сам
dualmode uninstall  закрыть программу и отменить install
Команды режима ждут конца переключения. Код выхода: 0 - режим включён, 1 - нет.",
);

const LIMIT: Duration = Duration::from_secs(30);

/// Режим, в котором монитор сейчас.
fn describe() -> String {
    let dual = monitors::setup().dual;
    dual.map_or_else(|| t("monitor not found", "монитор не найден").into(), |d| d.label(d.mode))
}

/// Передаёт команду программе в трее и ждёт, пока она закончит.
fn command(c: Command) -> i32 {
    let Some(h) = app::running() else {
        println!("{}", t("the program is not running, start dualmode", "программа не запущена, запустите dualmode"));
        return 1;
    };
    let before = app::ask(h, Command::Status, false).unwrap_or(0) & 6;
    let want = match c {
        Command::Game => 4,
        Command::Desktop => 2,
        Command::Toggle => 6 & !before,
        _ => before,
    };
    if app::ask(h, c, false).is_none() {
        println!("{}", t("the tray program does not answer", "программа в трее не отвечает"));
        return 1;
    }
    if c == Command::Exit {
        return 0;
    }
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let state = app::ask(h, Command::Status, false).unwrap_or(1);
        if state & 1 == 0 || start.elapsed() > LIMIT {
            println!("{}", describe());
            return i32::from(state & 6 != want);
        }
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut args = std::env::args().skip(1);
    let arg = args.next().unwrap_or_default();
    match arg.as_str() {
        "" => return app::open(),
        "tray" => return app::run(false),
        _ => {}
    }
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    lang::set(Config::load(&app::config_path()).language);
    known::open(&app::monitors_path());
    let code = match arg.as_str() {
        "toggle" => command(Command::Toggle),
        "game" => command(Command::Game),
        "desktop" => command(Command::Desktop),
        "status" => command(Command::Status),
        "exit" => command(Command::Exit),
        "install" | "uninstall" => match app::install(arg == "install", args.next()) {
            Ok(()) => 0,
            Err(e) => {
                println!("{}", e.message());
                1
            }
        },
        _ => {
            println!("{}", t(HELP.0, HELP.1));
            0
        }
    };
    std::process::exit(code);
}
