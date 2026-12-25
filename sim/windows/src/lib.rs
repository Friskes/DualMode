//! Подмена крейта `windows` для симулятора: типы настоящие, а каждая функция работает с выдуманным рабочим столом из
//! `world`. До настоящей Windows отсюда не достать.

#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]

pub mod world;

pub mod core {
    pub use real::core::{BOOL, Error, HRESULT, HSTRING, PCWSTR, PWSTR, Result};
}

fn failed<T>() -> core::Result<T> {
    const E_FAIL: i32 = -2147467259;
    Err(core::Error::from_hresult(core::HRESULT(E_FAIL)))
}

/// Пишет строку с нулём на конце в буфер Windows.
fn put(to: &mut [u16], text: &str) {
    for (d, c) in to.iter_mut().zip(text.encode_utf16().chain([0])) {
        *d = c;
    }
}

pub mod Win32 {
    pub mod Foundation {
        pub use real::Win32::Foundation::{
            ERROR_ACCESS_DENIED, ERROR_SUCCESS, HANDLE, HWND, LPARAM, LRESULT, LUID, POINT, RECT, WIN32_ERROR, WPARAM,
        };

        pub unsafe fn CloseHandle(_: HANDLE) -> crate::core::Result<()> {
            Ok(())
        }
    }

    pub mod Globalization {
        pub unsafe fn GetUserDefaultUILanguage() -> u16 {
            const ENGLISH_US: u16 = 0x409;
            ENGLISH_US
        }
    }

    pub mod Graphics {
        pub mod Dwm {
            use crate::Win32::Foundation::HWND;
            pub use real::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWINDOWATTRIBUTE};
            use std::ffi::c_void;

            pub unsafe fn DwmGetWindowAttribute(
                _: HWND,
                _: DWMWINDOWATTRIBUTE,
                out: *mut c_void,
                _: u32,
            ) -> crate::core::Result<()> {
                unsafe { *(out as *mut u32) = 0 };
                Ok(())
            }
        }

        pub mod Gdi {
            use crate::Win32::Foundation::{HWND, LPARAM, RECT};
            use crate::core::{BOOL, HSTRING};
            use crate::put;
            use crate::world::{Rect, State, world};
            pub use real::Win32::Graphics::Gdi::{
                DEVMODEW, ENUM_DISPLAY_SETTINGS_MODE, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_FROM_FLAGS,
                MONITORENUMPROC, MONITORINFO, MONITORINFOEXW,
            };

            pub unsafe fn MonitorFromWindow(h: HWND, _: MONITOR_FROM_FLAGS) -> HMONITOR {
                let w = world();
                let at = w.find(h.0 as isize).map_or(Rect::default(), |x| if x.state == State::Min { x.normal } else { x.rect });
                HMONITOR(w.monitor_of(at).map_or(0, |m| m.handle) as *mut _)
            }

            pub unsafe fn EnumDisplayMonitors(_: Option<HDC>, _: Option<*const RECT>, f: MONITORENUMPROC, p: LPARAM) -> BOOL {
                let all: Vec<isize> = world().monitors.iter().map(|m| m.handle).collect();
                let f = f.expect("функция перебора");
                for h in all {
                    let _ = unsafe { f(HMONITOR(h as *mut _), HDC::default(), std::ptr::null_mut(), p) };
                }
                true.into()
            }

            pub unsafe fn GetMonitorInfoW(h: HMONITOR, out: *mut MONITORINFO) -> BOOL {
                let w = world();
                let Some(m) = w.monitors.iter().find(|m| m.handle == h.0 as isize) else { return false.into() };
                let out = unsafe { &mut *(out as *mut MONITORINFOEXW) };
                let r = RECT { left: m.rect.l, top: m.rect.t, right: m.rect.r, bottom: m.rect.b };
                (out.monitorInfo.rcMonitor, out.monitorInfo.rcWork) = (r, r);
                out.monitorInfo.dwFlags = u32::from(m.primary);
                put(&mut out.szDevice, m.gdi);
                true.into()
            }

            pub unsafe fn EnumDisplaySettingsW(gdi: &HSTRING, i: ENUM_DISPLAY_SETTINGS_MODE, out: *mut DEVMODEW) -> BOOL {
                let w = world();
                let Some(m) = w.monitors.iter().find(|m| *gdi == *m.gdi) else { return false.into() };
                let modes = [(1024, 768, 60), (m.native.0, m.native.1, 60), (m.native.0, m.native.1, m.hz)];
                let Some((w, h, hz)) = modes.get(i.0 as usize) else { return false.into() };
                let out = unsafe { &mut *out };
                (out.dmPelsWidth, out.dmPelsHeight, out.dmDisplayFrequency) = (*w as u32, *h as u32, *hz);
                true.into()
            }
        }
    }

    pub mod Devices {
        pub mod Display {
            use crate::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, HANDLE, WIN32_ERROR};
            use crate::Win32::Graphics::Gdi::HMONITOR;
            use crate::put;
            use crate::world::{Monitor, world};
            pub use real::Win32::Devices::Display::{
                DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE, DISPLAYCONFIG_DEVICE_INFO_HEADER,
                DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_RATIONAL,
                DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DISPLAYCONFIG_TARGET_PREFERRED_MODE,
                DISPLAYCONFIG_TOPOLOGY_ID, MC_VCP_CODE_TYPE, PHYSICAL_MONITOR, QDC_ONLY_ACTIVE_PATHS, QUERY_DISPLAY_CONFIG_FLAGS,
            };
            use std::time::Duration;

            /// Столько идёт один обмен с монитором по кабелю.
            const EXCHANGE: Duration = Duration::from_millis(45);

            /// Подключённые мониторы; экран, который Windows держит без них, сюда не входит.
            fn plugged() -> Option<Vec<Monitor>> {
                let w = world();
                let all = || w.monitors.iter().filter(|m| !m.device.is_empty()).cloned().collect();
                (!w.locked).then(all)
            }

            pub unsafe fn GetDisplayConfigBufferSizes(
                _: QUERY_DISPLAY_CONFIG_FLAGS,
                paths: *mut u32,
                modes: *mut u32,
            ) -> WIN32_ERROR {
                let Some(all) = plugged() else { return ERROR_ACCESS_DENIED };
                unsafe { (*paths, *modes) = (all.len() as u32, all.len() as u32 * 2) };
                ERROR_SUCCESS
            }

            pub unsafe fn QueryDisplayConfig(
                _: QUERY_DISPLAY_CONFIG_FLAGS,
                n: *mut u32,
                paths: *mut DISPLAYCONFIG_PATH_INFO,
                _: *mut u32,
                _: *mut DISPLAYCONFIG_MODE_INFO,
                _: Option<*mut DISPLAYCONFIG_TOPOLOGY_ID>,
            ) -> WIN32_ERROR {
                let Some(all) = plugged() else { return ERROR_ACCESS_DENIED };
                let count = all.len().min(unsafe { *n } as usize);
                for (i, m) in all.iter().take(count).enumerate() {
                    let mut p = DISPLAYCONFIG_PATH_INFO::default();
                    (p.sourceInfo.id, p.targetInfo.id) = (i as u32, i as u32);
                    p.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: m.hz, Denominator: 1 };
                    unsafe { paths.add(i).write(p) };
                }
                unsafe { *n = count as u32 };
                ERROR_SUCCESS
            }

            pub unsafe fn DisplayConfigGetDeviceInfo(ask: *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) -> i32 {
                const ERROR_INVALID_PARAMETER: i32 = 87;
                let head = unsafe { *ask };
                let all = plugged().unwrap_or_default();
                let Some(m) = all.get(head.id as usize) else { return ERROR_INVALID_PARAMETER };
                match head.r#type {
                    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME => {
                        let out = unsafe { &mut *(ask as *mut DISPLAYCONFIG_SOURCE_DEVICE_NAME) };
                        put(&mut out.viewGdiDeviceName, m.gdi);
                    }
                    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME => {
                        let out = unsafe { &mut *(ask as *mut DISPLAYCONFIG_TARGET_DEVICE_NAME) };
                        put(&mut out.monitorDevicePath, &m.device);
                        put(&mut out.monitorFriendlyDeviceName, m.name);
                    }
                    _ => {
                        let out = unsafe { &mut *(ask as *mut DISPLAYCONFIG_TARGET_PREFERRED_MODE) };
                        (out.width, out.height) = (m.native.0 as u32, m.native.1 as u32);
                    }
                }
                0
            }

            pub unsafe fn GetNumberOfPhysicalMonitorsFromHMONITOR(h: HMONITOR, n: *mut u32) -> crate::core::Result<()> {
                if world().monitors.iter().any(|m| m.handle == h.0 as isize) {
                    unsafe { *n = 1 };
                    return Ok(());
                }
                crate::failed()
            }

            pub unsafe fn GetPhysicalMonitorsFromHMONITOR(h: HMONITOR, out: &mut [PHYSICAL_MONITOR]) -> crate::core::Result<()> {
                out[0].hPhysicalMonitor = HANDLE(h.0);
                Ok(())
            }

            pub unsafe fn DestroyPhysicalMonitors(_: &[PHYSICAL_MONITOR]) -> crate::core::Result<()> {
                Ok(())
            }

            pub unsafe fn GetVCPFeatureAndVCPFeatureReply(
                h: HANDLE,
                code: u8,
                _: Option<*mut MC_VCP_CODE_TYPE>,
                now: *mut u32,
                max: Option<*mut u32>,
            ) -> i32 {
                std::thread::sleep(EXCHANGE);
                let w = world();
                let dual = w.dual_monitor().filter(|m| m.handle == h.0 as isize);
                let Some((value, limit)) = dual.and_then(|_| w.read_register(code)) else { return 0 };
                unsafe {
                    *now = value;
                    if let Some(max) = max {
                        *max = limit;
                    }
                }
                1
            }

            pub unsafe fn SetVCPFeature(h: HANDLE, code: u8, value: u32) -> i32 {
                std::thread::sleep(EXCHANGE);
                let mut w = world();
                let is_dual = w.dual_monitor().is_some_and(|m| m.handle == h.0 as isize);
                i32::from(is_dual && w.write_register(code, value))
            }
        }
    }

    pub mod System {
        pub mod Registry {
            pub use real::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE};
        }

        pub mod Threading {
            use crate::Win32::Foundation::HANDLE;
            use crate::core::PWSTR;
            use crate::world::world;
            pub use real::Win32::System::Threading::{
                PROCESS_ACCESS_RIGHTS, PROCESS_NAME_FORMAT, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            };

            pub unsafe fn OpenProcess(_: PROCESS_ACCESS_RIGHTS, _: bool, pid: u32) -> crate::core::Result<HANDLE> {
                Ok(HANDLE(pid as usize as *mut _))
            }

            pub unsafe fn QueryFullProcessImageNameW(
                process: HANDLE,
                _: PROCESS_NAME_FORMAT,
                out: PWSTR,
                n: *mut u32,
            ) -> crate::core::Result<()> {
                let w = world();
                let Some(x) = w.wins.iter().find(|x| x.pid as usize == process.0 as usize) else { return crate::failed() };
                let path: Vec<u16> = format!(r"C:\{}", x.exe).encode_utf16().collect();
                unsafe {
                    std::ptr::copy_nonoverlapping(path.as_ptr(), out.0, path.len());
                    *n = path.len() as u32;
                }
                Ok(())
            }
        }
    }

    pub mod UI {
        pub mod HiDpi {
            use crate::Win32::Foundation::HWND;
            use crate::Win32::Graphics::Gdi::HMONITOR;
            use crate::world::world;
            pub use real::Win32::UI::HiDpi::{
                DPI_AWARENESS, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_PER_MONITOR_AWARE, MDT_EFFECTIVE_DPI, MONITOR_DPI_TYPE,
            };

            pub unsafe fn GetDpiForWindow(h: HWND) -> u32 {
                world().find(h.0 as isize).map_or(0, |w| w.dpi)
            }

            pub unsafe fn GetWindowDpiAwarenessContext(_: HWND) -> DPI_AWARENESS_CONTEXT {
                DPI_AWARENESS_CONTEXT(1 as *mut _)
            }

            pub unsafe fn GetAwarenessFromDpiAwarenessContext(_: DPI_AWARENESS_CONTEXT) -> DPI_AWARENESS {
                DPI_AWARENESS_PER_MONITOR_AWARE
            }

            pub unsafe fn GetDpiForMonitor(
                h: HMONITOR,
                _: MONITOR_DPI_TYPE,
                x: *mut u32,
                y: *mut u32,
            ) -> crate::core::Result<()> {
                let w = world();
                let Some(m) = w.monitors.iter().find(|m| m.handle == h.0 as isize) else { return crate::failed() };
                unsafe { (*x, *y) = (m.dpi, m.dpi) };
                Ok(())
            }
        }

        pub mod Input {
            pub mod KeyboardAndMouse {
                use crate::world::{Ask, ms, world};
                pub use real::Win32::UI::Input::KeyboardAndMouse::{
                    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_F11,
                    VK_LBUTTON, VK_LWIN, VK_RWIN,
                };

                /// Рука на мыши или клавиатуре видна как нажатая Win.
                pub unsafe fn GetAsyncKeyState(key: i32) -> i16 {
                    let busy = key == i32::from(VK_LWIN.0) && world().input_at + 100 > ms();
                    if busy { -1 } else { 0 }
                }

                pub unsafe fn SendInput(all: &[INPUT], _: i32) -> u32 {
                    let down = |x: &INPUT| unsafe { x.Anonymous.ki.wVk == VK_F11 && x.Anonymous.ki.dwFlags != KEYEVENTF_KEYUP };
                    if all.iter().any(down) {
                        let mut w = world();
                        let front = w.front;
                        w.ask(front, Ask::F11);
                    }
                    all.len() as u32
                }
            }
        }

        pub mod WindowsAndMessaging {
            use crate::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
            use crate::core::{BOOL, Result};
            use crate::put;
            use crate::world::{Ask, OWN, Rect, State, Win, ms, world};
            pub use real::Win32::UI::WindowsAndMessaging::{
                ANIMATIONINFO, GET_WINDOW_CMD, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, SEND_MESSAGE_TIMEOUT_FLAGS, SET_WINDOW_POS_FLAGS,
                SHOW_WINDOW_CMD, SMTO_ABORTIFHUNG, SMTO_BLOCK, SPI_GETANIMATION, SPI_SETANIMATION, SW_SHOWMINNOACTIVE, SW_SHOWNA,
                SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
                SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE, WINDOW_LONG_PTR_INDEX,
                WINDOW_STYLE, WINDOWPLACEMENT, WINDOWPLACEMENT_FLAGS, WM_NULL, WNDENUMPROC, WPF_ASYNCWINDOWPLACEMENT,
                WPF_RESTORETOMAXIMIZED, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
                WS_THICKFRAME,
            };
            use std::ffi::c_void;
            use std::time::Duration;

            fn about<T>(h: HWND, read: impl FnOnce(&Win) -> T) -> Option<T> {
                world().find(h.0 as isize).map(read)
            }

            fn is(h: HWND, read: impl FnOnce(&Win) -> bool) -> BOOL {
                about(h, read).unwrap_or(false).into()
            }

            fn rect(r: Rect) -> RECT {
                RECT { left: r.l, top: r.t, right: r.r, bottom: r.b }
            }

            pub unsafe fn GetCursorPos(out: *mut POINT) -> Result<()> {
                unsafe { *out = POINT { x: 5, y: 5 } };
                Ok(())
            }

            pub unsafe fn GetWindowThreadProcessId(h: HWND, out: Option<*mut u32>) -> u32 {
                let pid = about(h, |w| w.pid).unwrap_or(0);
                if let Some(out) = out {
                    unsafe { *out = pid };
                }
                pid
            }

            pub unsafe fn IsWindow(h: Option<HWND>) -> BOOL {
                is(h.unwrap_or_default(), |_| true)
            }

            pub unsafe fn IsWindowVisible(h: HWND) -> BOOL {
                is(h, |w| w.visible)
            }

            pub unsafe fn IsIconic(h: HWND) -> BOOL {
                is(h, |w| w.state == State::Min)
            }

            pub unsafe fn IsZoomed(h: HWND) -> BOOL {
                is(h, |w| w.state == State::Max)
            }

            pub unsafe fn IsHungAppWindow(h: HWND) -> BOOL {
                is(h, |w| w.hung_until > ms())
            }

            pub unsafe fn GetWindowRect(h: HWND, out: *mut RECT) -> Result<()> {
                let Some(r) = about(h, |w| rect(w.rect)) else { return crate::failed() };
                unsafe { *out = r };
                Ok(())
            }

            pub unsafe fn GetWindowPlacement(h: HWND, out: *mut WINDOWPLACEMENT) -> Result<()> {
                let Some((normal, to_max, state)) = about(h, |w| (w.normal, w.to_max, w.state)) else { return crate::failed() };
                let out = unsafe { &mut *out };
                out.rcNormalPosition = rect(normal);
                let flag = to_max || state == State::Max;
                out.flags = if flag { WPF_RESTORETOMAXIMIZED } else { WINDOWPLACEMENT_FLAGS(0) };
                out.showCmd = match state {
                    State::Normal => 1,
                    State::Min => 2,
                    State::Max => 3,
                };
                Ok(())
            }

            pub unsafe fn SetWindowPlacement(h: HWND, p: *const WINDOWPLACEMENT) -> Result<()> {
                let p = unsafe { &*p };
                let show = SHOW_WINDOW_CMD(p.showCmd as i32);
                assert!([SW_SHOWMINNOACTIVE, SW_SHOWNA].contains(&show), "симулятор не знает показа {}", show.0);
                let r = p.rcNormalPosition;
                let normal = Rect { l: r.left, t: r.top, r: r.right, b: r.bottom };
                world().set_placement(h.0 as isize, normal, p.flags.contains(WPF_RESTORETOMAXIMIZED), show.0);
                Ok(())
            }

            pub unsafe fn ShowWindowAsync(h: HWND, show: SHOW_WINDOW_CMD) -> BOOL {
                assert!([SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE].contains(&show), "симулятор не знает показа {}", show.0);
                world().ask(h.0 as isize, Ask::Show(show.0));
                true.into()
            }

            pub unsafe fn SetWindowPos(
                h: HWND,
                after: Option<HWND>,
                x: i32,
                y: i32,
                w: i32,
                height: i32,
                flags: SET_WINDOW_POS_FLAGS,
            ) -> Result<()> {
                let mut world = world();
                if flags.contains(SWP_NOMOVE | SWP_NOSIZE) {
                    let above = after.map_or(0, |a| a.0 as isize);
                    assert!(above > 1, "поднять чужое окно наверх фоновая программа не может");
                    world.put_below(h.0 as isize, above);
                } else if h.0 as isize != OWN {
                    world.ask(h.0 as isize, Ask::Place(Rect::xywh(x, y, w, height)));
                }
                Ok(())
            }

            /// Программа отвечает, когда выполнила все прошлые просьбы.
            pub unsafe fn SendMessageTimeoutW(
                h: HWND,
                message: u32,
                _: WPARAM,
                _: LPARAM,
                _: SEND_MESSAGE_TIMEOUT_FLAGS,
                limit: u32,
                _: Option<*mut usize>,
            ) -> LRESULT {
                assert_eq!(message, WM_NULL);
                let start = ms();
                loop {
                    match about(h, |w| w.asks.is_empty() && w.hung_until <= ms()) {
                        Some(true) => return LRESULT(1),
                        Some(false) if ms() - start < u64::from(limit) => {}
                        _ => return LRESULT(0),
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }

            pub unsafe fn SetForegroundWindow(h: HWND) -> BOOL {
                world().activate(h.0 as isize);
                true.into()
            }

            pub unsafe fn GetForegroundWindow() -> HWND {
                HWND(world().front as *mut _)
            }

            pub unsafe fn GetWindowTextW(_: HWND, out: &mut [u16]) -> i32 {
                put(out, "");
                0
            }

            pub unsafe fn GetClassNameW(_: HWND, out: &mut [u16]) -> i32 {
                put(out, "x");
                1
            }

            pub unsafe fn GetWindowLongPtrW(h: HWND, what: WINDOW_LONG_PTR_INDEX) -> isize {
                let style = |w: &Win| if w.framed { WS_THICKFRAME.0 } else { 0 };
                about(h, |w| if what == GWL_EXSTYLE { w.ex } else { style(w) }).unwrap_or(0) as isize
            }

            pub unsafe fn GetWindow(h: HWND, _: GET_WINDOW_CMD) -> Result<HWND> {
                match about(h, |w| w.owner) {
                    Some(owner) if owner != 0 => Ok(HWND(owner as *mut _)),
                    _ => crate::failed(),
                }
            }

            pub unsafe fn EnumWindows(f: WNDENUMPROC, p: LPARAM) -> Result<()> {
                let all: Vec<isize> = world().wins.iter().map(|w| w.hwnd).collect();
                let f = f.expect("функция перебора");
                for h in all {
                    let _ = unsafe { f(HWND(h as *mut _), p) };
                }
                Ok(())
            }

            pub unsafe fn SystemParametersInfoW(
                action: SYSTEM_PARAMETERS_INFO_ACTION,
                _: u32,
                info: Option<*mut c_void>,
                _: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
            ) -> Result<()> {
                let info = unsafe { &mut *(info.expect("данные") as *mut ANIMATIONINFO) };
                let mut w = world();
                if action == SPI_GETANIMATION {
                    info.iMinAnimate = w.animation;
                } else {
                    w.animation = info.iMinAnimate;
                }
                Ok(())
            }
        }
    }
}
