//! Чтение реестра Windows.

use crate::monitors::text;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY, KEY_READ, RRF_RT_ANY, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW};
use windows::core::{HSTRING, PWSTR};

/// Имена разделов внутри `path`.
pub fn keys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut key = HKEY::default();
    unsafe {
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 256], 256);
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(text(&name));
        }
        let _ = RegCloseKey(key);
    }
    out
}

pub fn bytes(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    let mut out = vec![0u8; 4096];
    let mut n = out.len() as u32;
    let r = unsafe { RegGetValueW(root, &path, &name, RRF_RT_ANY, None, Some(out.as_mut_ptr().cast()), Some(&mut n)) };
    out.truncate(n as usize);
    (r == ERROR_SUCCESS).then_some(out)
}

pub fn string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let wide: Vec<u16> = bytes(root, path, name)?.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    Some(text(&wide))
}
