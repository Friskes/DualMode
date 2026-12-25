//! Значок программы: белый монитор на скруглённом квадрате, от синего (обычный режим) к зелёному (быстрый). Рисуется
//! кодом: им же сборка делает значок exe.

const BLUE: [f32; 3] = [47.0, 111.0, 235.0];
const GREEN: [f32; 3] = [31.0, 157.0, 97.0];

/// Расстояние от точки до скруглённого прямоугольника: внутри отрицательное. Всё в долях стороны значка.
fn distance(p: (f32, f32), center: (f32, f32), half: (f32, f32), r: f32) -> f32 {
    let (x, y) = ((p.0 - center.0).abs() - half.0 + r, (p.1 - center.1).abs() - half.1 + r);
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - r
}

/// Точки RGBA значка со стороной `size`.
pub fn rgba(size: u32) -> Vec<u8> {
    let side = size as f32;
    let cover = |d: f32| (0.5 - d * side).clamp(0.0, 1.0);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for i in 0..size * size {
        let p = (((i % size) as f32 + 0.5) / side, ((i / size) as f32 + 0.5) / side);
        let screen = distance(p, (0.5, 0.43), (0.31, 0.215), 0.06).abs() - 0.034;
        let leg = distance(p, (0.5, 0.70), (0.04, 0.055), 0.0);
        let foot = distance(p, (0.5, 0.765), (0.15, 0.03), 0.02);
        let white = cover(screen.min(leg).min(foot));
        let t = ((p.0 + p.1) / 2.0).clamp(0.0, 1.0);
        for c in 0..3 {
            let back = BLUE[c] + (GREEN[c] - BLUE[c]) * t;
            out.push((back + (255.0 - back) * white) as u8);
        }
        out.push((cover(distance(p, (0.5, 0.5), (0.5, 0.5), 0.22)) * 255.0) as u8);
    }
    out
}
