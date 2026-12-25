//! Значок и сведения о версии для обоих exe.

#[path = "src/logo.rs"]
mod logo;

use std::path::Path;

/// Одна картинка файла ico: точки BGRA снизу вверх и пустая маска.
fn image(size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [40, size, size * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    let points = logo::rgba(size);
    for row in points.chunks((size * 4) as usize).rev() {
        out.extend(row.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
    }
    out.resize(out.len() + (size.div_ceil(32) * 4 * size) as usize, 0);
    out
}

fn icon(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|s| image(*s)).collect();
    let mut out = Vec::new();
    for v in [0u16, 1, sizes.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    let mut at = 6 + 16 * sizes.len() as u32;
    for (size, bytes) in sizes.iter().zip(&images) {
        out.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += bytes.len() as u32;
    }
    out.extend(images.concat());
    out
}

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=src/logo.rs");
    let path = Path::new(&std::env::var("OUT_DIR").unwrap_or_default()).join("dualmode.ico");
    std::fs::write(&path, icon(&[16, 20, 24, 32, 40, 48, 64, 128, 256]))?;
    winresource::WindowsResource::new().set_icon(&path.to_string_lossy()).set("ProductName", "DualMode").compile()
}
