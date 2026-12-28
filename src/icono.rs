//! Adapta cualquier ícono de Windows a la misma placa redondeada.
//! El problema: cada programa trae su ícono con otro margen, otra forma y otra resolución. Acá se
//! recorta el aire, se detecta si ya es una placa (entonces llena el cuadro) o un dibujo suelto
//! (entonces va centrado sobre una placa que contrasta) y se iguala el tamaño visual.
use crate::shell::Bitmap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Estilo {
    Placa,
    Vidrio,
    Mono,
}

impl Estilo {
    pub fn from(n: u8) -> Estilo {
        match n { 1 => Estilo::Vidrio, 2 => Estilo::Mono, _ => Estilo::Placa }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
struct Forma {
    x: i32, y: i32, w: i32, h: i32,
    placa: bool,
}

fn at(b: &Bitmap, x: i32, y: i32) -> [f32; 4] {
    if x < 0 || y < 0 || x >= b.w || y >= b.h { return [0.0; 4] }
    let i = ((y * b.w + x) * 4) as usize;
    [b.px[i] as f32, b.px[i + 1] as f32, b.px[i + 2] as f32, b.px[i + 3] as f32]
}

fn medir(b: &Bitmap) -> Option<Forma> {
    let (mut x0, mut y0, mut x1, mut y1) = (b.w, b.h, -1, -1);
    for y in 0..b.h {
        for x in 0..b.w {
            if at(b, x, y)[3] > 40.0 { x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y) }
        }
    }
    if x1 < x0 { return None }
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    let solid = (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).filter(|(x, y)| at(b, *x, *y)[3] > 128.0).count() as f32 / (w * h) as f32;
    // un círculo cubre 0,785 de su caja; una placa redondeada pasa de 0,9
    let sq = w.min(h) as f32 / w.max(h) as f32;
    // y además sus cuatro lados son rectos: el medio de cada borde tiene un tramo largo opaco
    let run = |f: &dyn Fn(i32) -> (i32, i32), n: i32| (0..n).filter(|i| { let (x, y) = f(*i); at(b, x, y)[3] > 128.0 }).count() as f32 / n as f32;
    let k = (w.min(h) / 24).max(1);
    let sides = [run(&|i| (x0 + i, y0 + k), w), run(&|i| (x0 + i, y1 - k), w), run(&|i| (x0 + k, y0 + i), h), run(&|i| (x1 - k, y0 + i), h)];
    Some(Forma { x: x0, y: y0, w, h, placa: sq > 0.93 && solid > 0.88 && sides.iter().all(|s| *s > 0.42) })
}

/// Windows dibuja los íconos chicos en el centro de un cuadro grande con un borde tenue. Se saca el borde.
pub fn sin_marco(mut b: Bitmap) -> Bitmap {
    let (w, h) = (b.w, b.h);
    if w < 64 || w != h { return b }
    let empty = |b: &Bitmap, d: i32| (d..w - d).all(|i| [(i, d), (i, h - 1 - d), (d, i), (w - 1 - d, i)].iter().all(|(x, y)| at(b, *x, *y)[3] < 12.0));
    let used = |b: &Bitmap, r: std::ops::Range<i32>| r.clone().any(|d| !empty(b, d));
    // borde pegado al filo, y después un anillo vacío ancho antes del dibujo
    let Some(d) = (1..w / 8).find(|d| (*d..d + w / 16).all(|k| empty(&b, k))) else { return b };
    if !used(&b, 0..d) || !used(&b, d..w / 2) { return b }
    for y in 0..h { for x in 0..w { if x < d || y < d || x >= w - d || y >= h - d { let i = ((y * w + x) * 4) as usize; b.px[i..i + 4].fill(0) } } }
    b
}

/// Saca un fondo liso que cubre todo el cuadro, si adentro queda un dibujo.
pub fn sin_fondo(b: Bitmap) -> Bitmap {
    let (w, h) = (b.w, b.h);
    let bg = at(&b, 1, 1);
    if w < 16 || bg[3] < 250.0 { return b }
    let far = |x: i32, y: i32| { let p = at(&b, x, y); (0..3).map(|k| (p[k] - bg[k]).abs()).fold(0.0, f32::max) };
    let e = (w / 16).max(1);
    if (0..w).any(|i| (0..e).any(|d| [far(i, d), far(i, h - 1 - d), far(d, i.min(h - 1)), far(w - 1 - d, i.min(h - 1))].iter().any(|v| *v > 6.0))) { return b }
    let mut o = Bitmap { w, h, px: vec![0; b.px.len()] };
    let mut any = false;
    for y in 0..h { for x in 0..w {
        if far(x, y) <= 6.0 { continue }
        any = true;
        let p = at(&b, x, y);
        // adentro del dibujo es opaco; en el contorno se deshace la mezcla con el fondo
        let inside = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|(i, j)| far(x + i, y + j) > 6.0);
        let a = if inside { 1.0 } else { (0..3).map(|k| if p[k] > bg[k] { (p[k] - bg[k]) / (255.0 - bg[k]) } else { (bg[k] - p[k]) / bg[k].max(1.0) }).fold(0.0, f32::max) };
        let i = ((y * w + x) * 4) as usize;
        for k in 0..3 { o.px[i + k] = (p[k] - bg[k] * (1.0 - a)).round().clamp(0.0, a * 255.0) as u8 }
        o.px[i + 3] = (a * 255.0).round() as u8;
    } }
    if any { o } else { b }
}

/// Promedio de área al achicar, bilineal al agrandar. Todo premultiplicado.
fn muestra(b: &Bitmap, x: f32, y: f32, paso: f32) -> [f32; 4] {
    let mut o = [0.0; 4];
    if paso > 1.0 {
        let n = paso.ceil().min(8.0) as i32;
        for j in 0..n {
            for i in 0..n {
                let p = at(b, (x + paso * ((i as f32 + 0.5) / n as f32 - 0.5)).floor() as i32, (y + paso * ((j as f32 + 0.5) / n as f32 - 0.5)).floor() as i32);
                for k in 0..4 { o[k] += p[k] }
            }
        }
        return o.map(|v| v / (n * n) as f32);
    }
    let (fx, fy) = ((x - 0.5).floor(), (y - 0.5).floor());
    let (tx, ty) = (x - 0.5 - fx, y - 0.5 - fy);
    for (dx, dy, w) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
        let p = at(b, fx as i32 + dx, fy as i32 + dy);
        for k in 0..4 { o[k] += p[k] * w }
    }
    o
}

/// Cobertura (0..1) de la placa redondeada en el píxel dado.
fn placa(x: f32, y: f32, n: f32) -> f32 {
    let (r, m) = (n * 0.27, n / 2.0);
    let (dx, dy) = (((x - m).abs() - (m - r)).max(0.0), ((y - m).abs() - (m - r)).max(0.0));
    // exponente 2,4: esquina continua, no un arco pegado a una recta
    let d = (dx.powf(2.4) + dy.powf(2.4)).powf(1.0 / 2.4) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

/// Un logo redondo de color parejo (Spotify, Telegram): devuelve el color de su borde, para llenar la placa
/// con él en vez de dejar un círculo sobre blanco. Los de varios colores, como Chrome, quedan como son.
fn disco(b: &Bitmap, f: Forma) -> Option<Vec<[f32; 3]>> {
    let (w, h) = (f.w as f32, f.h as f32);
    if w.min(h) / w.max(h) < 0.95 { return None }
    let (cx, cy) = (f.x as f32 + w / 2.0, f.y as f32 + h / 2.0);
    let ring = |r: f32| (0..48).map(|i| { let t = i as f32 / 48.0 * std::f32::consts::TAU; at(b, (cx + t.cos() * r * w) as i32, (cy + t.sin() * r * h) as i32) }).collect::<Vec<_>>();
    // redondo: opaco justo adentro del borde, vacío en las esquinas
    let v = ring(0.44);
    if v.iter().any(|p| p[3] < 250.0) || [(0.09, 0.09), (0.91, 0.09), (0.09, 0.91), (0.91, 0.91)].iter().any(|(x, y)| at(b, f.x + (w * x) as i32, f.y + (h * y) as i32)[3] > 60.0) { return None }
    for k in 0..3 {
        let (a, z) = v.iter().fold((255.0f32, 0.0f32), |(a, z), p| (a.min(p[k]), z.max(p[k])));
        if z - a > 80.0 { return None }
    }
    Some(v.iter().map(|p| [p[0], p[1], p[2]]).collect())
}

pub fn adaptar(b: &Bitmap, n: i32, e: Estilo) -> Bitmap {
    let mut out = Bitmap { w: n, h: n, px: vec![0; (n * n * 4) as usize] };
    let Some(f) = medir(b) else { return out };
    let nf = n as f32;
    // color medio y luz del dibujo, pesados por opacidad
    let (mut sum, mut a) = ([0.0f32; 3], 0.0f32);
    for y in f.y..f.y + f.h {
        for x in f.x..f.x + f.w { let p = at(b, x, y); a += p[3]; for k in 0..3 { sum[k] += p[k] } }
    }
    let mean = sum.map(|v| v / a.max(1.0)); // 0..1, BGR
    let luma = mean[2] * 0.3 + mean[1] * 0.59 + mean[0] * 0.11;
    let sat = mean.iter().fold(0.0f32, |m, v| m.max(*v)) - mean.iter().fold(1.0f32, |m, v| m.min(*v));

    let disco = if e == Estilo::Placa && !f.placa { disco(b, f) } else { None };
    let full = f.placa && e != Estilo::Vidrio;
    // tamaño visual parejo: lo alargado va más grande que lo macizo
    let side = f.w.max(f.h) as f32;
    let fill = (f.w * f.h) as f32 / (side * side);
    let k = if full { 1.0 } else if e == Estilo::Vidrio { if f.placa { 0.80 } else { 0.80 + 0.05 * (1.0 - fill) } } else if disco.is_some() { 0.98 } else { 0.80 + 0.05 * (1.0 - fill) };
    let size = nf * k;
    // un ícono chico no se infla hasta quedar borroso
    let scale = if full { nf / f.w.min(f.h) as f32 } else { (size / side).min(4.5) };
    let (cx, cy) = (f.x as f32 + f.w as f32 / 2.0, f.y as f32 + f.h as f32 / 2.0);

    // placa blanca con un toque del color del dibujo; oscura si el dibujo es casi blanco
    let base = if luma > 0.80 && sat < 0.25 { [66.0, 60.0, 58.0] } else { let t = 0.03; [255.0, 255.0, 255.0].map(|v: f32| v).iter().zip(mean).map(|(v, m)| v * (1.0 - t) + m * 255.0 * t).collect::<Vec<_>>().try_into().unwrap() };
    // detrás de una placa ajena, su propio borde: las esquinas no dejan huecos
    let edge = if full {
        let (mut s, mut c) = ([0.0f32; 3], 0.0);
        for i in 0..f.w { for y in [f.y + f.h / 12, f.y + f.h - 1 - f.h / 12] { let p = at(b, f.x + i, y); if p[3] > 200.0 { for k in 0..3 { s[k] += p[k] * 255.0 / p[3] } c += 1.0 } } }
        s.map(|v| v / f32::max(c, 1.0))
    } else { base };

    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut p = muestra(b, cx + (fx - nf / 2.0) / scale, cy + (fy - nf / 2.0) / scale, 1.0 / scale);
            if !full && ((fx - nf / 2.0).abs() > size / 2.0 + 1.0 || (fy - nf / 2.0).abs() > size / 2.0 + 1.0) { p = [0.0; 4] }
            if e == Estilo::Mono {
                // blanco translúcido según la luz: conserva el dibujo sin su color
                let l = (p[2] * 0.3 + p[1] * 0.59 + p[0] * 0.11) / p[3].max(1.0);
                let l = if full { l } else { 0.42 + 0.58 * ((l - luma) * 0.9 + 0.62).clamp(0.0, 1.0) };
                let v = p[3] * l;
                p = [v, v, v, if full { p[3].max(v) * 0.92 } else { v }];
            }
            let m = placa(fx, fy, nf);
            let i = ((y * n + x) * 4) as usize;
            // luz suave de arriba hacia abajo, para que la placa no quede plana
            let luz = if full { 1.0 } else { 1.0 - 0.09 * y as f32 / nf };
            let back = if e != Estilo::Placa { None } else if let Some(anillo) = &disco {
                let (dx, dy) = (fx - nf / 2.0, fy - nf / 2.0);
                let a = (dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0) * anillo.len() as f32;
                let (i, t) = (a as usize % anillo.len(), a.fract());
                let q = anillo[(i + 1) % anillo.len()];
                // del borde hacia adentro manda el dibujo; afuera sigue su mismo color
                if dx.hypot(dy) > size * 0.46 { p = [0.0; 4] }
                Some([0, 1, 2].map(|k| anillo[i][k] * (1.0 - t) + q[k] * t))
            } else { Some(edge.map(|v| v * luz)) };
            for k in 0..3 {
                let v = p[k] + back.map_or(0.0, |c| c[k]) * (1.0 - p[3] / 255.0);
                out.px[i + k] = (v * m).round().clamp(0.0, 255.0) as u8;
            }
            out.px[i + 3] = (if back.is_some() { 255.0 } else { p[3] } * m).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod t {
    use super::*;
    fn dib(n: i32, f: impl Fn(f32, f32) -> bool) -> Bitmap {
        let mut b = Bitmap { w: n, h: n, px: vec![0; (n * n * 4) as usize] };
        for y in 0..n { for x in 0..n { if f(x as f32 + 0.5, y as f32 + 0.5) { let i = ((y * n + x) * 4) as usize; b.px[i..i + 4].copy_from_slice(&[40, 90, 220, 255]) } } }
        b
    }
    #[test]
    fn redondo_llena_la_placa() {
        let mut b = dib(256, |x, y| (x - 128.0).hypot(y - 128.0) < 120.0);
        let a = adaptar(&b, 160, Estilo::Placa);
        let px = |b: &Bitmap, x: usize, y: usize| b.px[(y * 160 + x) * 4..][..4].to_vec();
        assert_eq!(px(&a, 80, 2), [40, 90, 220, 255]);
        assert_eq!(px(&a, 18, 18), [40, 90, 220, 255]);
        // de dos colores: queda sobre la placa blanca
        for (i, p) in b.px.chunks_exact_mut(4).enumerate() { if p[3] > 0 && i % 256 < 128 { p[..3].copy_from_slice(&[230, 200, 20]) } }
        assert!(px(&adaptar(&b, 160, Estilo::Placa), 80, 4)[0] > 200);
    }
    #[test]
    fn saca_el_marco_y_agranda() {
        // lo que devuelve Windows para un ícono de 48: borde tenue de 1 px y el dibujo en el centro
        let mut b = dib(256, |x, y| (x - 128.0).hypot(y - 128.0) < 24.0);
        for i in 0..256 { for (x, y) in [(i, 0), (i, 255), (0, i), (255, i)] { b.px[((y * 256 + x) * 4 + 3) as usize] = 60 } }
        assert_eq!(medir(&b).unwrap().w, 256);
        let f = medir(&sin_marco(b)).unwrap();
        assert_eq!((f.w, f.h), (48, 48));
        // un ícono común no se toca
        let c = dib(256, |x, y| (x - 128.0).hypot(y - 128.0) < 127.0);
        assert_eq!(sin_marco(c.clone()).px, c.px);
        // ni una placa de borde a borde
        let c = dib(256, |x, y| placa(x, y, 256.0) > 0.5);
        assert_eq!(sin_marco(c.clone()).px, c.px);
    }
    #[test]
    fn saca_el_fondo_de_acento() {
        let mut b = dib(256, |x, y| (x - 128.0).hypot(y - 128.0) < 40.0);
        for p in b.px.chunks_exact_mut(4) { if p[3] == 0 { p.copy_from_slice(&[70, 68, 152, 255]) } }
        let f = sin_fondo(b);
        assert_eq!(f.px[3], 0);
        let i = (128 * 256 + 128) * 4;
        assert_eq!(f.px[i..i + 4], [40, 90, 220, 255]);
        assert_eq!(medir(&f).unwrap().w, 80);
    }
    #[test]
    fn distingue_placa_de_dibujo() {
        assert!(medir(&dib(256, |x, y| placa(x - 20.0, y - 20.0, 216.0) > 0.5 && x > 20.0 && y > 20.0 && x < 236.0 && y < 236.0)).unwrap().placa);
        // una placa con la esquina suavizada, a la resolución de un ícono viejo
        for n in [32, 48, 256] {
            let nf = n as f32;
            let mut b = Bitmap { w: n, h: n, px: vec![0; (n * n * 4) as usize] };
            for y in 0..n { for x in 0..n { b.px[((y * n + x) * 4 + 3) as usize] = (placa(x as f32 + 0.5, y as f32 + 0.5, nf) * 255.0) as u8 } }
            assert!(medir(&b).unwrap().placa, "placa {n}");
            assert!(!medir(&dib(n, |x, y| (x - nf / 2.0).hypot(y - nf / 2.0) < nf * 0.47)).unwrap().placa, "círculo {n}");
        }
        assert!(!medir(&dib(256, |x, y| (x - 128.0).hypot(y - 128.0) < 120.0)).unwrap().placa);
        assert!(!medir(&dib(256, |x, y| (x - 128.0).abs() < 30.0 && (y - 128.0).abs() < 110.0)).unwrap().placa);
    }
    #[test]
    fn mismo_tamano_con_o_sin_margen() {
        // el mismo círculo, enorme o perdido en un lienzo grande, tiene que quedar igual de grande
        let ancho = |b: &Bitmap| { let o = adaptar(b, 128, Estilo::Vidrio); medir(&o).unwrap().w };
        let (a, b) = (ancho(&dib(256, |x, y| (x - 128.0).hypot(y - 128.0) < 126.0)), ancho(&dib(256, |x, y| (x - 128.0).hypot(y - 128.0) < 40.0)));
        assert!((a - b).abs() <= 3, "{a} {b}");
    }
    #[test]
    fn placa_llena_sin_huecos() {
        let o = adaptar(&dib(64, |x, y| x > 6.0 && y > 6.0 && x < 58.0 && y < 58.0), 128, Estilo::Placa);
        assert_eq!(at(&o, 64, 1)[3], 255.0);
        assert_eq!(at(&o, 0, 0)[3], 0.0);
    }
}
