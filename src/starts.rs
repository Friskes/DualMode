//! Сообщения ядра Windows о запуске программ (ETW). С ними не нужно раз за разом перебирать список процессов, а в нём
//! их бывает больше тысячи.

use crate::config::has;
use crate::wins::exe_name;
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Threading::SetEvent;
use windows::core::{GUID, PCWSTR, PWSTR, w};

const SESSION: PCWSTR = w!("DualMode");
/// Поставщик событий Microsoft-Windows-Kernel-Process.
const PROVIDER: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);
const KEYWORD_PROCESS: u64 = 0x10;
const PROCESS_START: u16 = 1;
/// EVENT_TRACE_USE_MS_FLUSH_TIMER: без него сообщения приходят не чаще раза в секунду.
const FLUSH_IN_MS: u32 = 0x10;
const FLUSH: u32 = 200;

/// Описание сеанса; имя Windows дописывает сразу за ним.
#[repr(C)]
struct Properties {
    head: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}

impl Properties {
    fn new() -> Self {
        let mut p = Self { head: EVENT_TRACE_PROPERTIES::default(), name: [0; 64] };
        p.head.Wnode.BufferSize = size_of::<Self>() as u32;
        p.head.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        p.head.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | FLUSH_IN_MS;
        p.head.FlushTimer = FLUSH;
        p.head.LoggerNameOffset = offset_of!(Self, name) as u32;
        p
    }

    fn pointer(&mut self) -> *mut EVENT_TRACE_PROPERTIES {
        (self as *mut Self).cast()
    }
}

/// Закрывает сеанс, и оставшийся от прошлого запуска тоже.
pub fn stop() {
    unsafe {
        let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), SESSION, Properties::new().pointer(), EVENT_TRACE_CONTROL_STOP);
    }
}

struct Wanted {
    names: Vec<String>,
    event: HANDLE,
}

unsafe extern "system" fn on_event(e: *mut EVENT_RECORD) {
    unsafe {
        let (e, wanted) = (&*e, &*(*e).UserContext.cast::<Wanted>());
        if e.EventHeader.EventDescriptor.Id == PROCESS_START && e.UserDataLength >= 4 {
            let pid = e.UserData.cast::<u32>().read_unaligned();
            if has(&wanted.names, &exe_name(pid)) {
                let _ = SetEvent(wanted.event);
            }
        }
    }
}

/// Сеанс слежения. Живёт, только пока ждём игру: во время самой игры его нет.
pub struct Starts(());

impl Starts {
    /// Сигналит `event`, когда запускается программа из `names`. `None` - сеанс не открылся, обычно без прав
    /// администратора.
    pub fn new(names: Vec<String>, event: HANDLE) -> Option<Self> {
        let mut session = CONTROLTRACE_HANDLE::default();
        let mut start = || unsafe { StartTraceW(&mut session, SESSION, Properties::new().pointer()) };
        let mut result = start();
        if result == ERROR_ALREADY_EXISTS {
            stop();
            result = start();
        }
        if result != ERROR_SUCCESS {
            return None;
        }
        let opened = Self(());
        let enable = EVENT_CONTROL_CODE_ENABLE_PROVIDER.0;
        let level = TRACE_LEVEL_INFORMATION as u8;
        if unsafe { EnableTraceEx2(session, &PROVIDER, enable, level, KEYWORD_PROCESS, 0, 0, None) } != ERROR_SUCCESS {
            return None;
        }
        let wanted = Box::into_raw(Box::new(Wanted { names, event })) as usize;
        std::thread::spawn(move || unsafe {
            let mut log = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(SESSION.0.cast_mut()), ..Default::default() };
            log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            log.Anonymous2.EventRecordCallback = Some(on_event);
            log.Context = wanted as *mut c_void;
            let trace = OpenTraceW(&mut log);
            let _ = ProcessTrace(&[trace], None, None);
            let _ = CloseTrace(trace);
            drop(Box::from_raw(wanted as *mut Wanted));
        });
        Some(opened)
    }
}

impl Drop for Starts {
    fn drop(&mut self) {
        stop();
    }
}
