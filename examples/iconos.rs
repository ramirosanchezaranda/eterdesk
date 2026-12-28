//! Exporta los íconos propios a PNG: `cargo run --example iconos -- carpeta`
use eterdesk::dibujo::{dibujar, TODOS};
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or("iconos".into()));
    std::fs::create_dir_all(&dir).unwrap();
    for i in TODOS {
        let mut b = dibujar(i, [214, 240, 90]);
        for p in b.px.chunks_exact_mut(4) { let a = p[3].max(1) as u32; for v in &mut p[..3] { *v = (*v as u32 * 255 / a).min(255) as u8 } p.swap(0, 2) }
        image::RgbaImage::from_raw(256, 256, b.px).unwrap().save(dir.join(format!("{i:?}.png").to_lowercase())).unwrap();
    }
}
