//! Смена режима командой по видеокабелю (DDC/CI). Общего стандарта для неё нет, у каждого производителя своя.

use crate::history;
use std::thread::sleep;
use std::time::Duration;
use windows::Win32::Devices::Display::*;
use windows::Win32::Graphics::Gdi::HMONITOR;

/// ASUS: переключатели, "Frame Rate Boost" среди них. Какие есть у монитора, он сообщает в наибольшем значении.
const TOGGLES: u8 = 0xFD;
const FRAME_RATE_BOOST: u32 = 0x100;
const PIXEL_CLEANING: u32 = 0x10;
/// ASUS: профили картинки (MyFavorite > Customized Setting). Чтение: биты сохранённых профилей. Запись: 2 и 4 загружают
/// профиль 1 и 2, а соседние 1 и 3 СОХРАНЯЮТ в них текущие настройки, поэтому писать сюда можно только через `load`.
const PROFILES: u8 = 0xFA;
/// LG: команда без ответа, прочитать режим нельзя. Проверена владельцами 45GX950A, источник - ColorControl 10.4.
const LG_DUAL_MODE: u8 = 0xB1;
const LG_FAST: u32 = 0x2100;
const LG_DESKTOP: u32 = 0x2200;
/// KTC M27P6S: 0 - обычный режим, 1 - быстрый. Источник - KTC-M27P6S-Control-Center.
const KTC_DUAL_MODE: u8 = 0xE5;
const KTC_SIGNATURE: u8 = 0xEF;
const KTC_SIGNATURE_IS: u32 = 0x55CC;
const GAP: Duration = Duration::from_millis(50);

/// Чем монитор меняет режим.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Asus,
    Lg,
    Ktc,
}

impl Control {
    pub fn name(self) -> &'static str {
        match self {
            Self::Asus => "asus",
            Self::Lg => "lg",
            Self::Ktc => "ktc",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [Self::Asus, Self::Lg, Self::Ktc].into_iter().find(|c| c.name() == name)
    }

    /// Сколько миллисекунд ждать, что монитор послушается. ASUS пропадает через 0.7 с после смены частоты и через 1.3 с
    /// после загрузки профиля, у остальных время не замерено.
    pub fn patience(self) -> u64 {
        if self == Self::Asus { 3500 } else { 8000 }
    }
}

/// Что монитор ответил о своих режимах.
pub struct Found {
    pub control: Control,
    pub profiles: bool,
    /// Включён ли быстрый режим; `None` - монитор этого не говорит.
    pub fast: Option<bool>,
}

struct Monitor(Vec<PHYSICAL_MONITOR>);

impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyPhysicalMonitors(&self.0);
        }
    }
}

impl Monitor {
    fn open(h: HMONITOR) -> Option<Self> {
        let mut n = 0;
        unsafe {
            GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut n).ok()?;
            let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
            GetPhysicalMonitorsFromHMONITOR(h, &mut v).ok()?;
            (n > 0).then_some(Self(v))
        }
    }

    fn get(&self, code: u8) -> Option<(u32, u32)> {
        let (mut cur, mut max) = (0, 0);
        let ok = unsafe { GetVCPFeatureAndVCPFeatureReply(self.0[0].hPhysicalMonitor, code, None, &mut cur, Some(&mut max)) };
        (ok != 0).then_some((cur, max))
    }

    fn set(&self, code: u8, value: u32) -> bool {
        unsafe { SetVCPFeature(self.0[0].hPhysicalMonitor, code, value) != 0 }
    }

    /// Значение, прочитанное одинаково дважды подряд: канал иногда теряет или портит ответы.
    fn read(&self, code: u8, tries: u32, valid: impl Fn(u32, u32) -> bool) -> Option<u32> {
        let mut last = None;
        for i in 0..tries {
            if i > 0 {
                sleep(GAP);
            }
            let Some(answer) = self.get(code).filter(|(cur, max)| valid(*cur, *max)) else { continue };
            if last == Some(answer) {
                return Some(answer.0);
            }
            last = Some(answer);
        }
        None
    }

    fn toggles(&self, tries: u32) -> Option<u32> {
        self.read(TOGGLES, tries, |cur, mask| cur & !mask == 0 && mask & FRAME_RATE_BOOST != 0)
    }

    fn profiles(&self, tries: u32) -> Option<u32> {
        self.read(PROFILES, tries, |cur, mask| cur & !mask == 0 && mask == 3)
    }
}

/// Спрашивает у монитора, умеет ли он менять режим по команде; только чтение. `dual` - уже известно, что режимов два: о
/// втором режиме сам рассказывает только ASUS.
pub fn find(h: HMONITOR, maker: &str, dual: bool) -> Option<Found> {
    const TRIES: u32 = 5;
    match maker {
        "AUS" => {
            let monitor = Monitor::open(h)?;
            let fast = monitor.toggles(TRIES)? & FRAME_RATE_BOOST != 0;
            Some(Found { control: Control::Asus, profiles: monitor.profiles(TRIES).is_some(), fast: Some(fast) })
        }
        "GSM" if dual => Some(Found { control: Control::Lg, profiles: false, fast: None }),
        _ if dual => {
            let monitor = Monitor::open(h)?;
            monitor.read(KTC_SIGNATURE, TRIES, |_, max| max == KTC_SIGNATURE_IS)?;
            let fast = monitor.read(KTC_DUAL_MODE, TRIES, |cur, _| cur < 2)? == 1;
            Some(Found { control: Control::Ktc, profiles: false, fast: Some(fast) })
        }
        _ => None,
    }
}

/// Готовая к отправке команда: регистр прочитан заранее, чтобы запись ушла сразу, как только свернулись окна.
pub struct Switch {
    monitor: Monitor,
    code: u8,
    value: u32,
}

impl Switch {
    /// Включить режим загрузкой профиля монитора, а если такого профиля нет - сменой одного режима.
    pub fn prepare(h: HMONITOR, control: Control, profile: Option<u32>, fast: bool) -> Result<Self, String> {
        profile.and_then(|p| Self::load(h, p)).map_or_else(|| Self::plain(h, control, fast), Ok)
    }

    pub fn is_profile(&self) -> bool {
        self.code == PROFILES
    }

    /// Загрузить профиль монитора 1 или 2; `None` - в мониторе такого профиля нет.
    fn load(h: HMONITOR, profile: u32) -> Option<Self> {
        let slot = profile.checked_sub(1).filter(|s| *s < 2)?;
        let monitor = Monitor::open(h)?;
        let saved = monitor.profiles(15)?;
        sleep(GAP);
        (saved & 1 << slot != 0).then_some(Self { monitor, code: PROFILES, value: 2 + slot * 2 })
    }

    /// Сменить только режим. У ASUS в том же регистре лежат защиты OLED, остальные биты сохраняются как были.
    pub fn plain(h: HMONITOR, control: Control, fast: bool) -> Result<Self, String> {
        let monitor = Monitor::open(h).ok_or(history::SILENT)?;
        let (code, value) = match control {
            Control::Lg => (LG_DUAL_MODE, if fast { LG_FAST } else { LG_DESKTOP }),
            Control::Ktc => (KTC_DUAL_MODE, u32::from(fast)),
            Control::Asus => {
                let now = monitor.toggles(15).ok_or(history::SILENT)?;
                if now & PIXEL_CLEANING != 0 {
                    return Err(history::CLEANING.into());
                }
                sleep(GAP);
                (TOGGLES, if fast { now | FRAME_RATE_BOOST } else { now & !FRAME_RATE_BOOST })
            }
        };
        Ok(Self { monitor, code, value })
    }

    pub fn send(&self) -> Result<(), String> {
        for _ in 0..3 {
            if self.monitor.set(self.code, self.value) {
                return Ok(());
            }
            sleep(GAP);
        }
        Err(history::REFUSED.into())
    }
}
