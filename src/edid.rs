//! EDID - описание, которое монитор сообщает компьютеру. Windows хранит в реестре последнее описание каждого монитора на
//! каждом разъёме, в том числе того режима, который сейчас выключен.

use crate::layout::Spec;
use crate::registry;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const DISPLAYS: &str = r"SYSTEM\CurrentControlSet\Enum\DISPLAY";
const BASE: usize = 128;

/// Монитор из реестра: имя, как в `id`, код модели и то, что он умеет в этом режиме.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub id: String,
    pub model: String,
    pub spec: Spec,
}

/// Производитель по коду модели `AUSAA37`.
pub fn maker(model: &str) -> &str {
    model.get(..3).unwrap_or(model)
}

/// Постоянное имя монитора: производитель, название и разъём. Код модели и разрешение у каждого режима свои.
pub fn id(model: &str, name: &str, port: &str) -> String {
    format!("{} {name} {port}", maker(model))
}

/// Название, родное разрешение и наибольшая частота из первых 128 байт описания: больше Windows обычно не хранит. Ширину
/// от 4096 точек в них не записать, поэтому у таких мониторов разрешение здесь меньше настоящего.
pub fn parse(b: &[u8]) -> Option<(String, Spec)> {
    if b.len() < BASE || b[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let (mut name, mut size, mut hz) = (String::new(), None, 0);
    for d in b[54..126].as_chunks::<18>().0 {
        let number = |low: u8, high: u8| u32::from(low) | u32::from(high >> 4) << 8;
        match (d[0] | d[1], d[3]) {
            (0, 0xFC) => name = d[5..].iter().take_while(|c| **c != b'\n').map(|c| *c as char).collect(),
            (0, 0xFD) => hz = u32::from(d[6]) + if d[4] & 2 != 0 { 255 } else { 0 },
            (0, _) => {}
            _ => size = size.or(Some((number(d[2], d[4]), number(d[5], d[7])))),
        }
    }
    size.map(|(w, h)| (name.trim().to_string(), Spec { w, h, hz }))
}

/// Все мониторы, которые Windows видела на этом ПК.
pub fn recorded() -> Vec<Record> {
    let mut out = Vec::new();
    for model in registry::keys(HKEY_LOCAL_MACHINE, DISPLAYS) {
        for port in registry::keys(HKEY_LOCAL_MACHINE, &format!(r"{DISPLAYS}\{model}")) {
            let path = format!(r"{DISPLAYS}\{model}\{port}\Device Parameters");
            let edid = registry::bytes(HKEY_LOCAL_MACHINE, &path, "EDID").unwrap_or_default();
            if let Some((name, spec)) = parse(&edid) {
                out.push(Record { id: id(&model, &name, &port), model: model.clone(), spec });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Описание с одним разрешением, пределами частоты и названием.
    fn edid(w: u32, h: u32, flags: u8, hz: u8, name: &str) -> Vec<u8> {
        let mut b = vec![0u8; BASE];
        b[1..7].fill(255);
        b[54..62].copy_from_slice(&[1, 1, w as u8, 0, (w >> 8 << 4) as u8, h as u8, 0, (h >> 8 << 4) as u8]);
        b[72..79].copy_from_slice(&[0, 0, 0, 0xFD, flags, 48, hz]);
        b[90..95].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
        b[95..108].fill(b' ');
        b[95..95 + name.len()].copy_from_slice(name.as_bytes());
        b[95 + name.len()] = b'\n';
        b
    }

    #[test]
    fn both_modes_are_read() {
        let desktop = parse(&edid(3840, 2160, 0x0C, 240, "DUAL 27"));
        assert_eq!(desktop, Some(("DUAL 27".into(), Spec { w: 3840, h: 2160, hz: 240 })));
        let fast = parse(&edid(1920, 1080, 0x0E, 225, "DUAL 27"));
        assert_eq!(fast, Some(("DUAL 27".into(), Spec { w: 1920, h: 1080, hz: 480 })));
    }

    #[test]
    fn garbage_is_refused() {
        assert_eq!(parse(&[0; 128]), None);
        assert_eq!(parse(&edid(1920, 1080, 0, 60, "X")[..100]), None);
    }
}
