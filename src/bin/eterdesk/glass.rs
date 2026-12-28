//! Vidrio y tarjetas. El vidrio es una malla que muestrea el fondo ya desenfocado y dobla la imagen
//! cerca del borde, como una lente. Las tarjetas se pintan una vez por CPU y quedan como textura.
use eframe::egui::{epaint::Vertex, *};
use eterdesk::tema::{Glow, GLOWS};
use tiny_skia as sk;

pub struct Wall {
    pub base: TextureHandle,
    pub blur: TextureHandle,
    /// 0..1, para decidir cuánto oscurecer
    pub luma: f32,
}

type Rgb = image::RgbImage;

fn wallpaper_path() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut b = [0u16; 1024];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, 1024, Some(b.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()? };
    let cached = dirs::config_dir().map(|d| d.join("Microsoft\\Windows\\Themes\\TranscodedWallpaper"));
    [Some(eterdesk::from_wide(&b).into()), cached].into_iter().flatten().find(|p: &std::path::PathBuf| p.is_file())
}

/// Cambia cuando el usuario cambia el fondo.
pub fn wall_stamp() -> Option<(std::path::PathBuf, std::time::SystemTime)> {
    let p = wallpaper_path()?;
    let t = std::fs::metadata(&p).ok()?.modified().ok()?;
    Some((p, t))
}

/// Trabajo pesado: llamar desde un hilo. `w`,`h` en píxeles reales.
pub fn load_wall(ctx: &Context, w: u32, h: u32, bg: u8, glow: usize) -> Wall {
    let img = wallpaper_path().filter(|_| bg == 0)
        .and_then(|p| image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.decode().ok())
        .map(|i| i.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgb8())
        .unwrap_or_else(|| if bg == 2 { Rgb::from_pixel(w, h, image::Rgb([15, 15, 17])) } else { own_wall(w, h, &GLOWS[glow]) });
    let small = image::imageops::resize(&img, (w / 6).max(1), (h / 6).max(1), image::imageops::FilterType::Triangle);
    let blur = image::imageops::fast_blur(&small, 2.6);
    let n = (small.width() * small.height()).max(1) as f32;
    let luma = small.pixels().map(|p| (p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11) / 255.0).sum::<f32>() / n;
    let up = |name: &str, i: &Rgb| ctx.load_texture(name, ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw()), TextureOptions::LINEAR);
    Wall { base: up("wall", &img), blur: up("wall-blur", &blur), luma }
}

/// Fondo propio si el escritorio es de color liso.
pub fn own_wall(w: u32, h: u32, gl: &Glow) -> Rgb {
    let k = 4;
    let s = Rgb::from_fn(w / k + 1, h / k + 1, |x, y| {
        let c = mesh((x * k) as f32 / w as f32 * 1.6, (y * k) as f32 / h as f32, 1.6, gl);
        image::Rgb(c.map(|v| (v * 255.0) as u8))
    });
    let mut i = image::imageops::resize(&s, w, h, image::imageops::FilterType::Triangle);
    let mut r = 7u32;
    for p in i.pixels_mut() {
        let g = grain(&mut r) * 9.0;
        p.0 = p.0.map(|v| (v as f32 + g).clamp(0.0, 255.0) as u8);
    }
    i
}

fn grain(r: &mut u32) -> f32 {
    *r ^= *r << 13;
    *r ^= *r >> 17;
    *r ^= *r << 5;
    (*r & 0xffff) as f32 / 65535.0 - 0.5
}

/// Eclipse: esfera oscura con borde naranja y halo azul sobre casi negro. `x` en 0..aspecto, `y` en 0..1.
pub fn mesh(x: f32, y: f32, aspect: f32, gl: &Glow) -> [f32; 3] {
    let mut c = [0.055, 0.058, 0.07];
    let mut add = |rgb: [f32; 3], k: f32| for i in 0..3 { c[i] += (rgb[i] - c[i] * 0.35) * k };
    let g = |d: f32, w: f32| (-(d / w) * (d / w)).exp();
    let blob = |cx: f32, cy: f32, r: f32| g(((x - cx).powi(2) + (y - cy).powi(2)).sqrt(), r);
    add(gl.sky, blob(aspect * 0.08, 0.02, 0.50) * 0.55);
    add([gl.halo[0] * 0.5 + gl.sky[0] * 0.6, gl.sky[1] * 0.85, gl.halo[2] * 0.45 + gl.sky[2] * 0.5], blob(aspect * 0.42, 0.12, 0.42) * 0.45);
    let (cx, cy, r) = (aspect * 1.05, 0.31, 0.46);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / r;
    add(gl.halo, g(d - 1.22, 0.24) * 0.80);
    add(gl.rim, g(d - 0.98, 0.17) * 0.98);
    add(gl.hot, g(d - 0.92, 0.075) * 0.55);
    if d < 1.0 { add(gl.core, (1.0 - d) * 0.75) }
    c.map(|v| v.clamp(0.0, 1.0))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Fill { Glow(usize), Flat(Color32) }

/// Camino cerrado con cada vértice redondeado con su propio radio: así salen las muescas y pestañas.
fn rounded(pts: &[(f32, f32, f32)]) -> Option<sk::Path> {
    let mut b = sk::PathBuilder::new();
    let n = pts.len();
    for i in 0..n {
        let (p, q, s) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let toward = |t: (f32, f32, f32)| {
            let (dx, dy) = (t.0 - q.0, t.1 - q.1);
            let l = (dx * dx + dy * dy).sqrt().max(0.001);
            let k = q.2.min(l / 2.0) / l;
            (q.0 + dx * k, q.1 + dy * k)
        };
        let (a, z) = (toward(p), toward(s));
        if i == 0 { b.move_to(a.0, a.1) } else { b.line_to(a.0, a.1) }
        // cúbica cerca de la esquina: curva continua, más suave que un arco
        let m = |u: (f32, f32), k: f32| (u.0 + (q.0 - u.0) * k, u.1 + (q.1 - u.1) * k);
        let (c1, c2) = (m(a, 0.62), m(z, 0.62));
        b.cubic_to(c1.0, c1.1, c2.0, c2.1, z.0, z.1);
    }
    b.close();
    b.finish()
}

pub fn card(ctx: &Context, name: &str, w: f32, h: f32, pts: &[(f32, f32, f32)], fill: Fill) -> TextureHandle {
    let k = ctx.pixels_per_point();
    let (pw, ph) = ((w * k).ceil().max(1.0) as u32, (h * k).ceil().max(1.0) as u32);
    let mut mask = sk::Mask::new(pw, ph).expect("máscara");
    let pts: Vec<_> = pts.iter().map(|p| (p.0 * k, p.1 * k, p.2 * k)).collect();
    if let Some(p) = rounded(&pts) {
        mask.fill_path(&p, sk::FillRule::Winding, true, sk::Transform::identity());
    }
    let mut r = 99u32;
    let asp = pw as f32 / ph as f32;
    let px = mask.data().iter().enumerate().map(|(i, &a)| {
        if a == 0 { return Color32::TRANSPARENT }
        let c = match fill {
            Fill::Flat(c) => c,
            Fill::Glow(n) => {
                let gl = &GLOWS[n.min(GLOWS.len() - 1)];
                let (x, y) = ((i as u32 % pw) as f32 / ph as f32, (i as u32 / pw) as f32 / ph as f32);
                let g = grain(&mut r) * 0.075;
                let c = mesh(x, y, asp, gl).map(|v| ((v + g).clamp(0.0, 1.0) * 255.0) as u8);
                Color32::from_rgb(c[0], c[1], c[2])
            }
        };
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
    }).collect();
    ctx.load_texture(name, ColorImage { size: [pw as usize, ph as usize], pixels: px }, TextureOptions::LINEAR)
}

const SEG: usize = 9;

/// Contorno del rectángulo redondeado hundido `d`, con su normal hacia afuera.
fn ring(r: Rect, rad: f32, d: f32) -> Vec<(Pos2, Vec2)> {
    let r = r.shrink(d);
    let q = (rad - d).clamp(0.5, r.width().min(r.height()).max(1.0) / 2.0);
    let c = [(r.right() - q, r.top() + q, -90.0f32), (r.right() - q, r.bottom() - q, 0.0), (r.left() + q, r.bottom() - q, 90.0), (r.left() + q, r.top() + q, 180.0)];
    c.iter().flat_map(|&(x, y, a0)| (0..=SEG).map(move |i| {
        let a = (a0 + 90.0 * i as f32 / SEG as f32).to_radians();
        let n = vec2(a.cos(), a.sin());
        (pos2(x, y) + n * q, n)
    })).collect()
}

/// Panel de vidrio. `shade` multiplica el fondo (menor = más oscuro).
pub fn glass(p: &Painter, wall: &Wall, scr: Rect, r: Rect, rad: f32, shade: u8, a: f32) {
    let bezel = (r.width().min(r.height()) * 0.24).min(30.0);
    let mut m = Mesh::with_texture(wall.blur.id());
    let col = Color32::from_rgb(shade, shade, shade.saturating_add(4)).gamma_multiply(a);
    let steps = [(-0.6, 0.0), (0.4, 1.0), (bezel * 0.12, 1.0), (bezel * 0.3, 1.0), (bezel * 0.6, 1.0), (bezel, 1.0)];
    let n = (SEG + 1) * 4;
    for (d, alpha) in steps {
        let t = (1.0 - (d.max(0.0) / bezel)).clamp(0.0, 1.0);
        for (q, nrm) in ring(r, rad, d) {
            let s = q - nrm * bezel * 2.1 * t * t; // la luz se dobla hacia adentro
            let uv = pos2(((s.x - scr.left()) / scr.width()).clamp(0.0, 1.0), ((s.y - scr.top()) / scr.height()).clamp(0.0, 1.0));
            m.vertices.push(Vertex { pos: q, uv, color: if alpha == 0.0 { Color32::TRANSPARENT } else { col } });
        }
    }
    let n32 = n as u32;
    for k in 0..steps.len() as u32 - 1 {
        for i in 0..n32 {
            let (a, b) = (k * n32 + i, k * n32 + (i + 1) % n32);
            m.add_triangle(a, b, a + n32);
            m.add_triangle(b, b + n32, a + n32);
        }
    }
    let last = (steps.len() as u32 - 1) * n32;
    for i in 1..n32 - 1 {
        m.add_triangle(last, last + i, last + i + 1);
    }
    p.add(m);
    // filo: más luz arriba a la izquierda y abajo a la derecha
    let e = ring(r, rad, 0.6);
    let light = vec2(-0.6, -0.8);
    for i in 0..n {
        let ((a0, n0), (b0, _)) = (e[i], e[(i + 1) % n]);
        let k = n0.dot(light);
        let v = (0.13 + 0.55 * k.max(0.0).powi(2) + 0.30 * (-k).max(0.0).powi(3)) * a;
        p.line_segment([a0, b0], Stroke::new(1.1_f32, Color32::from_white_alpha(0).lerp_to_gamma(Color32::WHITE, v)));
    }
}
