//! Реестр выдуманного рабочего стола: в нём есть только описания мониторов.

use windows::Win32::System::Registry::HKEY;
use windows::world::world;

/// Разъём двухрежимного монитора.
const PORT: &str = "5&2";

pub fn keys(_: HKEY, path: &str) -> Vec<String> {
    if path.ends_with("DISPLAY") { world().registry.iter().map(|r| r.0.clone()).collect() } else { vec![PORT.into()] }
}

pub fn bytes(_: HKEY, path: &str, _: &str) -> Option<Vec<u8>> {
    world().registry.iter().find(|r| path.contains(&r.0)).map(|r| r.1.clone())
}
