//! Задача Планировщика: запускает программу при входе в Windows и даёт ей права администратора без вопросов. Без них
//! Windows не позволяет двигать окна программ, которые сами запущены от администратора.

use crate::app::folder;
use crate::monitors::text;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, E_FAIL, VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BSTR, HSTRING, Interface, PCWSTR, Result, w};

const TASK: &str = "DualMode";

fn exe() -> PathBuf {
    folder().join("dualmode.exe")
}

fn scheduler() -> Result<(ITaskService, ITaskFolder)> {
    let none = VARIANT::default();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        service.Connect(&none, &none, &none, &none)?;
        let root = service.GetFolder(&BSTR::from("\\"))?;
        Ok((service, root))
    }
}

fn task() -> Result<IRegisteredTask> {
    unsafe { scheduler()?.1.GetTask(&BSTR::from(TASK)) }
}

/// Задача есть и запускает эту программу, а не её копию из другой папки.
pub fn is_installed() -> bool {
    let read = || -> Result<String> {
        let mut path = BSTR::new();
        unsafe { task()?.Definition()?.Actions()?.get_Item(1)?.cast::<IExecAction>()?.Path(&mut path)? };
        Ok(text(&path))
    };
    read().is_ok_and(|p| p.trim_matches('"').eq_ignore_ascii_case(&exe().to_string_lossy()))
}

/// Создаёт задачу для пользователя `user` и запускает по ней программу. Выключенный раньше автозапуск не включает.
pub fn install(user: &str) -> Result<()> {
    let (none, user) = (VARIANT::default(), BSTR::from(user));
    let on = is_on().unwrap_or(true);
    let (service, root) = scheduler()?;
    unsafe {
        let task = service.NewTask(0)?;
        task.RegistrationInfo()?.SetDescription(&BSTR::from("Switches a dual mode monitor and keeps windows in place"))?;
        let principal = task.Principal()?;
        principal.SetUserId(&user)?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;
        let logon: ILogonTrigger = task.Triggers()?.Create(TASK_TRIGGER_LOGON)?.cast()?;
        logon.SetUserId(&user)?;
        logon.SetEnabled(variant(on))?;
        let action: IExecAction = task.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        action.SetPath(&BSTR::from(&*exe().to_string_lossy()))?;
        action.SetArguments(&BSTR::from("tray"))?;
        action.SetWorkingDirectory(&BSTR::from(&*folder().to_string_lossy()))?;
        let settings = task.Settings()?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
        settings.SetPriority(5)?;
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
        settings.SetRestartInterval(&BSTR::from("PT1M"))?;
        settings.SetRestartCount(3)?;
        let (name, how) = (BSTR::from(TASK), TASK_LOGON_INTERACTIVE_TOKEN);
        let task = root.RegisterTaskDefinition(&name, &task, TASK_CREATE_OR_UPDATE.0, &none, &none, how, &none)?;
        task.Run(&none).map(|_| ())
    }
}

pub fn remove() -> Result<()> {
    unsafe { scheduler()?.1.DeleteTask(&BSTR::from(TASK), 0) }
}

fn variant(on: bool) -> VARIANT_BOOL {
    if on { VARIANT_TRUE } else { VARIANT_FALSE }
}

/// Запускается ли программа при входе; `None` - задачи нет.
pub fn is_on() -> Option<bool> {
    let read = || -> Result<bool> {
        let mut on = VARIANT_FALSE;
        unsafe { task()?.Definition()?.Triggers()?.get_Item(1)?.Enabled(&mut on)? };
        Ok(on.as_bool())
    };
    read().ok()
}

/// Включает и выключает запуск при входе. Сама задача остаётся: через неё программа открывается с правами.
pub fn set(on: bool) -> Result<()> {
    let none = VARIANT::default();
    let (_, root) = scheduler()?;
    unsafe {
        let definition = task()?.Definition()?;
        definition.Triggers()?.get_Item(1)?.SetEnabled(variant(on))?;
        let (name, how) = (BSTR::from(TASK), TASK_LOGON_INTERACTIVE_TOKEN);
        root.RegisterTaskDefinition(&name, &definition, TASK_UPDATE.0, &none, &none, how, &none).map(|_| ())
    }
}

/// Запускает закрытую программу.
pub fn start() -> Result<()> {
    unsafe { task()?.Run(&VARIANT::default()).map(|_| ()) }
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Имя пользователя для задачи: `ПК\имя`.
pub fn user() -> String {
    let var = |name| std::env::var(name).unwrap_or_default();
    format!(r"{}\{}", var("USERDOMAIN"), var("USERNAME"))
}

/// Выполняет свою команду с правами администратора: Windows спросит разрешения. Имя пользователя передаётся, потому что
/// подтвердить может и другой, а задача нужна этому.
pub fn elevated(command: &str) -> Result<()> {
    let (exe, args) = (HSTRING::from(exe().as_path()), HSTRING::from(format!("{command} \"{}\"", user())));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let mut code = 1;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteExW(&mut info)?;
        WaitForSingleObject(info.hProcess, INFINITE);
        let read = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        read?;
    }
    if code == 0 { Ok(()) } else { Err(E_FAIL.into()) }
}
