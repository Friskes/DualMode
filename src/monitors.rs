//! Мониторы рабочего стола и узнавание двухрежимного среди них.
//!
//! В каждом режиме такой монитор для Windows - другое устройство со своей моделью и родным разрешением. Общие у них
//! название и разъём: по ним режимы собираются в один монитор, а какой включён, видно по родному разрешению.

use crate::ddc::{self, Control};
use crate::edid::{self, maker};
use crate::known;
use crate::lang::t;
use crate::layout::{Mode, Screen, Spec};
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, LUID, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::{BOOL, HSTRING};

/// Что известно о мониторе, кроме его места на рабочем столе.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub name: String,
    /// Код производителя и модели: `AUSAA37`.
    pub model: String,
    /// Родное разрешение; ноль - не известно.
    pub native: (u32, u32),
    /// Частота, которая стоит сейчас.
    pub hz: f64,
    gdi: String,
    handle: isize,
}

/// Двухрежимный монитор, которым управляет программа.
#[derive(Clone, Debug, PartialEq)]
pub struct Dual {
    /// Его номер среди `Setup::screens`.
    at: usize,
    pub name: String,
    pub mode: Mode,
    /// Что он умеет в каждом режиме, в порядке `Mode::ALL`.
    pub specs: [Spec; 2],
    /// Чем переключается; `None` - только своей кнопкой.
    pub control: Option<Control>,
    /// Умеет загружать сохранённые в нём профили картинки.
    pub profiles: bool,
}

impl Dual {
    pub fn spec(&self, m: Mode) -> Spec {
        self.specs[m as usize]
    }

    /// "4K 240 Гц".
    pub fn label(&self, m: Mode) -> String {
        let s = self.spec(m);
        if s.hz > 0 { format!("{s} {}", t("Hz", "Гц")) } else { s.to_string() }
    }
}

/// Мониторы рабочего стола в один момент времени.
#[derive(Clone, Debug)]
pub struct Setup {
    pub screens: Vec<Screen>,
    /// О каждом мониторе из `screens`.
    pub infos: Vec<Info>,
    /// `None`, пока монитор пропал или ещё не опознан.
    pub dual: Option<Dual>,
}

/// Сравнивается то, от чего двигаются окна. Частота к этому не относится: её меняет и игра на весь экран.
impl PartialEq for Setup {
    fn eq(&self, other: &Self) -> bool {
        (&self.screens, self.mode(), self.handle()) == (&other.screens, other.mode(), other.handle())
    }
}

struct Path {
    gdi: String,
    device: String,
    name: String,
    native: (u32, u32),
    hz: f64,
}

pub fn text(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}

fn header<T>(kind: DISPLAYCONFIG_DEVICE_INFO_TYPE, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size_of::<T>() as u32, adapterId: adapter, id }
}

fn active_paths() -> Option<Vec<Path>> {
    let (mut np, mut nm) = (0, 0);
    let (mut paths, mut modes);
    // между двумя вызовами раскладка может смениться, тогда размеры берутся заново
    let mut tries = 0;
    loop {
        unsafe {
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
                return None;
            }
            paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
            modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
            let r = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None);
            if r == ERROR_SUCCESS {
                break;
            }
        }
        tries += 1;
        if tries == 5 {
            return None;
        }
    }
    paths.truncate(np as usize);
    let read = |p: &DISPLAYCONFIG_PATH_INFO| unsafe {
        let (s, t) = (p.sourceInfo, p.targetInfo);
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, s.adapterId, s.id),
            ..Default::default()
        };
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, t.adapterId, t.id),
            ..Default::default()
        };
        DisplayConfigGetDeviceInfo(&mut source.header);
        DisplayConfigGetDeviceInfo(&mut target.header);
        let hz = t.refreshRate;
        let device = text(&target.monitorDevicePath);
        Path {
            gdi: text(&source.viewGdiDeviceName),
            native: native(&device, t.adapterId, t.id),
            device,
            name: text(&target.monitorFriendlyDeviceName),
            hz: if hz.Denominator == 0 { 0.0 } else { hz.Numerator as f64 / hz.Denominator as f64 },
        }
    };
    let out: Vec<Path> = paths.iter().map(read).collect();
    NATIVE.lock().unwrap_or_else(PoisonError::into_inner).retain(|device, _| out.iter().any(|p| p.device == *device));
    Some(out)
}

/// Родное разрешение подключённых сейчас мониторов. Пропавший забывается: он может вернуться в другом режиме под тем же
/// именем.
static NATIVE: Mutex<BTreeMap<String, (u32, u32)>> = Mutex::new(BTreeMap::new());

/// Родное разрешение. Спрашивается один раз за подключение: запрос на 1 мс останавливает оконные вызовы всех программ.
fn native(device: &str, adapter: LUID, id: u32) -> (u32, u32) {
    let mut known = NATIVE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(size) = known.get(device) {
        return *size;
    }
    let mut mode = DISPLAYCONFIG_TARGET_PREFERRED_MODE {
        header: header::<DISPLAYCONFIG_TARGET_PREFERRED_MODE>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE, adapter, id),
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut mode.header) } == 0 && mode.width > 0 && !device.is_empty() {
        known.insert(device.into(), (mode.width, mode.height));
    }
    (mode.width, mode.height)
}

unsafe extern "system" fn collect(h: HMONITOR, _dc: HDC, _r: *mut RECT, p: LPARAM) -> BOOL {
    unsafe { (*(p.0 as *mut Vec<HMONITOR>)).push(h) };
    true.into()
}

pub fn setup() -> Setup {
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize));
    }
    let paths = active_paths().unwrap_or_default();
    let mut out = Setup { screens: Vec::new(), infos: Vec::new(), dual: None };
    for h in handles {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let (mut dpi, mut dpi_y) = (0, 0);
        unsafe {
            if !GetMonitorInfoW(h, &raw mut mi as *mut MONITORINFO).as_bool() {
                continue;
            }
            let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        }
        let gdi = text(&mi.szDevice);
        let Some(p) = paths.iter().find(|p| p.gdi == gdi) else { continue };
        let mut device = p.device.split('#').skip(1);
        let (model, port) = (device.next().unwrap_or_default(), device.next().unwrap_or(&gdi));
        out.screens.push(Screen {
            id: edid::id(model, &p.name, port),
            dual: false,
            rect: mi.monitorInfo.rcMonitor.into(),
            dpi: dpi.max(96),
            primary: mi.monitorInfo.dwFlags & 1 != 0,
        });
        out.infos.push(Info {
            name: p.name.clone(),
            model: model.into(),
            native: p.native,
            hz: p.hz,
            gdi,
            handle: h.0 as isize,
        });
    }
    out.recognize();
    out
}

/// Разрешение без оглядки на то, как повёрнут монитор.
fn upright((w, h): (u32, u32)) -> (u32, u32) {
    (w.max(h), w.min(h))
}

impl Info {
    /// Наибольшая частота, которую Windows предлагает в родном разрешении.
    fn best_hz(&self) -> u32 {
        let gdi = HSTRING::from(&self.gdi);
        let mut best = 0;
        for i in 0.. {
            let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            if !unsafe { EnumDisplaySettingsW(&gdi, ENUM_DISPLAY_SETTINGS_MODE(i), &mut m) }.as_bool() {
                break;
            }
            if upright((m.dmPelsWidth, m.dmPelsHeight)) == upright(self.native) {
                best = best.max(m.dmDisplayFrequency);
            }
        }
        best
    }
}

impl Setup {
    fn dual_at(&self, at: usize) -> Option<Dual> {
        let (id, info) = (&self.screens[at].id, &self.infos[at]);
        let e = known::about(id);
        let (mode, specs) = e.modes(&info.model, info.native, &known::recorded(id))?;
        Some(Dual { at, name: info.name.clone(), mode, specs, control: e.control, profiles: e.profiles })
    }

    /// Находит двухрежимный монитор по тому, что о мониторах уже известно. Если таких несколько, берёт основной.
    fn recognize(&mut self) {
        let all = (0..self.screens.len()).filter_map(|i| self.dual_at(i));
        self.dual = all.min_by_key(|d| !self.screens[d.at].primary);
        for (i, s) in self.screens.iter_mut().enumerate() {
            s.dual = self.dual.as_ref().is_some_and(|d| d.at == i);
        }
    }

    /// Запоминает, в каких режимах мониторы стоят сейчас, и спрашивает у незнакомого, чем он переключается. `true` -
    /// о двухрежимном узнали новое.
    pub fn learn(&mut self) -> bool {
        let old = self.dual.clone();
        for (at, (s, i)) in self.screens.iter().zip(&self.infos).enumerate() {
            if i.native.0 == 0 {
                continue;
            }
            let spec = Spec { w: i.native.0, h: i.native.1, hz: i.best_hz() };
            known::update(&s.id, |e| e.see(&i.model, spec));
            if known::about(&s.id).control.is_some() {
                continue;
            }
            let handle = HMONITOR(i.handle as *mut _);
            if let Some(found) = ddc::find(handle, maker(&i.model), self.dual_at(at).is_some()) {
                known::update(&s.id, |e| {
                    (e.control, e.profiles) = (Some(found.control), found.profiles);
                    e.lone = found.fast.map(|fast| if fast { Mode::Game } else { Mode::Desktop });
                });
            }
        }
        self.recognize();
        self.dual != old
    }

    pub fn mode(&self) -> Option<Mode> {
        self.dual.as_ref().map(|d| d.mode)
    }

    /// Двухрежимный монитор на рабочем столе.
    pub fn dual_screen(&self) -> Option<&Screen> {
        self.screens.get(self.dual.as_ref()?.at)
    }

    pub fn handle(&self) -> Option<HMONITOR> {
        let info = self.infos.get(self.dual.as_ref()?.at)?;
        Some(HMONITOR(info.handle as *mut _))
    }

    /// В каком режиме здесь стоял монитор, который двухрежимный в `now`: о втором режиме тогда могли ещё не знать.
    pub fn mode_of(&self, now: &Self) -> Option<Mode> {
        let (dual, screen) = (now.dual.as_ref()?, now.dual_screen()?);
        let at = self.screens.iter().position(|s| s.id == screen.id)?;
        Mode::ALL.into_iter().find(|m| (dual.spec(*m).w, dual.spec(*m).h) == self.infos[at].native)
    }

    /// Основной монитор тот же и на том же месте: Windows раздвигает окна вслед за ним, значит, сейчас не станет.
    pub fn same_main(&self, before: &Self) -> bool {
        let main = |s: &Self| s.screens.iter().find(|s| s.primary && !s.dual).map(|s| (s.id.clone(), s.rect, s.dpi));
        main(self).is_some() && main(self) == main(before)
    }

    /// Двухрежимный монитор, который был в `before`, готов: разрешение родное или прежнее для этого режима (`size`), и
    /// остальные мониторы на месте. `late` - Windows уже не успеет вернуть ему звание основного, если он им был.
    pub fn ready(&self, before: &Self, size: Option<(i32, i32)>, late: bool) -> bool {
        let (Some(dual), Some(now)) = (&self.dual, self.dual_screen()) else { return false };
        let old = before.screens.iter().find(|s| s.id == now.id);
        let is = (now.rect.w(), now.rect.h());
        let native = upright(self.infos[dual.at].native) == upright((is.0 as u32, is.1 as u32));
        let main = late || old.is_none_or(|old| old.primary == now.primary);
        main && (native || size == Some(is)) && self.screens.len() >= before.screens.len()
    }
}

/// Мониторы для журнала, звёздочкой отмечен основной.
impl std::fmt::Display for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, (s, about)) in self.screens.iter().zip(&self.infos).enumerate() {
            let (gap, main) = (if i > 0 { "; " } else { "" }, if s.primary { "*" } else { "" });
            let (w, h, scale) = (s.rect.w(), s.rect.h(), s.dpi * 100 / 96);
            let (x, y) = (s.rect.l, s.rect.t);
            write!(f, "{gap}{main}{} {} {w}x{h}@{:.0} {scale}% ({x},{y})", about.name, about.model, about.hz)?;
        }
        Ok(())
    }
}
