//! Íconos propios, dibujados por código: placa con degradado y luz arriba, y encima piezas en relieve con sombra.
//! Son diseños originales de eterDesk para sus programas y para las herramientas que trae Windows.
use crate::shell::Bitmap;
use tiny_skia::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icono { Inicio, Archivos, Recursos, Papelera, PapeleraLlena, Ajustes, Notas, Calculadora, Terminal, Correo, Calendario, Fotos, Musica, Camara, Reloj, Pintura, Tienda, Grabadora, Recorte, Escudo, Video, Mapa, Clima, Ayuda }
use Icono::*;
pub const TODOS: [Icono; 24] = [Inicio, Archivos, Recursos, Papelera, PapeleraLlena, Ajustes, Notas, Calculadora, Terminal, Correo, Calendario, Fotos, Musica, Camara, Reloj, Pintura, Tienda, Grabadora, Recorte, Escudo, Video, Mapa, Clima, Ayuda];

/// El que corresponde a una herramienta de Windows, por su identificador o su ejecutable.
pub fn para(id: &str) -> Option<Icono> {
    let l = id.to_lowercase();
    let exe = l.rsplit(['\\', '/']).next().unwrap_or("");
    // la demo usa accesos directos de mentira, uno por dibujo
    #[cfg(feature = "demo")]
    if let Some(i) = TODOS.into_iter().find(|i| exe == format!("{i:?}.exe").to_lowercase()) { return Some(i) }
    let e = match exe {
        "notepad.exe" => Notas, "calc.exe" => Calculadora, "mspaint.exe" => Pintura, "explorer.exe" => Archivos, "snippingtool.exe" => Recorte,
        "cmd.exe" | "powershell.exe" | "pwsh.exe" | "wt.exe" | "windowsterminal.exe" => Terminal, "taskmgr.exe" | "resmon.exe" | "perfmon.exe" => Recursos, "control.exe" | "systemsettings.exe" => Ajustes,
        _ => return [
            ("microsoft.windowsnotepad", Notas), ("microsoft.microsoftstickynotes", Notas), ("microsoft.windowscalculator", Calculadora), ("microsoft.windowsterminal", Terminal), ("microsoft.windowscommunicationsapps", Correo),
            ("microsoft.windows.photos", Fotos), ("microsoft.zunemusic", Musica), ("microsoft.zunevideo", Video), ("microsoft.windowscamera", Camara), ("microsoft.windowsalarms", Reloj), ("microsoft.paint", Pintura), ("microsoft.windowsstore", Tienda),
            ("microsoft.windowssoundrecorder", Grabadora), ("microsoft.screensketch", Recorte), ("sechealthui", Escudo), ("microsoft.windowsmaps", Mapa), ("microsoft.bingweather", Clima), ("microsoft.gethelp", Ayuda), ("windows.immersivecontrolpanel", Ajustes),
        ].into_iter().find(|(k, _)| l.contains(k)).map(|x| x.1),
    };
    Some(e)
}

type C = [u8; 3];
fn col(c: C, a: f32) -> Color { Color::from_rgba8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8) }

struct Lienzo { p: Pixmap, mask: Mask }

/// La misma forma que la placa de las demás apps: lados rectos y esquina continua.
fn squircle(n: f32) -> Path {
    let (mut b, m, r) = (PathBuilder::new(), n / 2.0, n * 0.27);
    for i in 0..=240 {
        let t = i as f32 / 240.0 * std::f32::consts::TAU;
        let f = |v: f32| v.signum() * (m - r + r * v.abs().powf(2.0 / 2.4));
        let (x, y) = (m + f(t.cos()), m + f(t.sin()));
        if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
    }
    b.close();
    b.finish().unwrap()
}
fn rr(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w / 2.0).min(h / 2.0);
    let (mut b, k) = (PathBuilder::new(), r * 0.448);
    b.move_to(x + r, y);
    b.line_to(x + w - r, y); b.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    b.line_to(x + w, y + h - r); b.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h); b.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    b.line_to(x, y + r); b.cubic_to(x, y + k, x + k, y, x + r, y);
    b.close();
    b.finish().unwrap()
}
fn circ(x: f32, y: f32, r: f32) -> Path { PathBuilder::from_circle(x, y, r).unwrap() }
/// Polígono; con `q` las esquinas se redondean esa cantidad.
fn poli(v: &[(f32, f32)], q: f32) -> Path {
    let mut b = PathBuilder::new();
    let n = v.len();
    let toward = |a: (f32, f32), c: (f32, f32)| { let (dx, dy) = (c.0 - a.0, c.1 - a.1); let l = dx.hypot(dy).max(0.01); let k = q.min(l / 2.0) / l; (a.0 + dx * k, a.1 + dy * k) };
    for i in 0..n {
        let (a, prev, next) = (v[i], v[(i + n - 1) % n], v[(i + 1) % n]);
        let (s, e) = (toward(a, prev), toward(a, next));
        if i == 0 { b.move_to(s.0, s.1) } else { b.line_to(s.0, s.1) }
        b.quad_to(a.0, a.1, e.0, e.1);
    }
    b.close();
    b.finish().unwrap()
}

const N: f32 = 256.0;
impl Lienzo {
    fn placa(top: C, bottom: C) -> Lienzo {
        let mut p = Pixmap::new(256, 256).unwrap();
        let s = squircle(N);
        let mut mask = Mask::new(256, 256).unwrap();
        mask.fill_path(&s, FillRule::Winding, true, Transform::identity());
        let mut l = Lienzo { p: p.clone(), mask };
        p.fill(Color::TRANSPARENT);
        l.g(&s, top, bottom, 0.0, N);
        // luz en el borde de arriba y sombra apenas en el de abajo
        let mut st = Stroke::default();
        st.width = 5.0;
        let mut q = Paint { anti_alias: true, ..Default::default() };
        q.shader = LinearGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, N), vec![GradientStop::new(0.0, col([255; 3], 0.60)), GradientStop::new(0.35, col([255; 3], 0.08)), GradientStop::new(0.7, col([0; 3], 0.0)), GradientStop::new(1.0, col([0; 3], 0.20))], SpreadMode::Pad, Transform::identity()).unwrap();
        l.p.stroke_path(&s, &q, &st, Transform::identity(), Some(&l.mask));
        l
    }
    /// Relleno en degradado vertical entre y0 e y1.
    fn g(&mut self, s: &Path, a: C, b: C, y0: f32, y1: f32) { self.ga(s, (a, 1.0), (b, 1.0), y0, y1) }
    fn ga(&mut self, s: &Path, a: (C, f32), b: (C, f32), y0: f32, y1: f32) {
        let mut q = Paint { anti_alias: true, ..Default::default() };
        q.shader = LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1.max(y0 + 1.0)), vec![GradientStop::new(0.0, col(a.0, a.1)), GradientStop::new(1.0, col(b.0, b.1))], SpreadMode::Pad, Transform::identity()).unwrap();
        self.p.fill_path(s, &q, FillRule::Winding, Transform::identity(), Some(&self.mask));
    }
    fn f(&mut self, s: &Path, c: C) { self.g(s, c, c, 0.0, N) }
    fn linea(&mut self, s: &Path, c: C, w: f32) {
        let mut q = Paint { anti_alias: true, ..Default::default() };
        q.set_color(col(c, 1.0));
        self.p.stroke_path(s, &q, &Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }, Transform::identity(), Some(&self.mask));
    }
    /// Sombra difusa de una pieza: copias cada vez más grandes y más tenues.
    fn sombra(&mut self, s: &Path) {
        let mut q = Paint { anti_alias: true, ..Default::default() };
        for i in (0..8).rev() {
            q.set_color(col([0; 3], 0.035));
            let t = Transform::from_translate(0.0, 7.0);
            self.p.fill_path(s, &q, FillRule::Winding, t, Some(&self.mask));
            self.p.stroke_path(s, &q, &Stroke { width: 2.0 + i as f32 * 3.0, line_join: LineJoin::Round, ..Default::default() }, t, Some(&self.mask));
        }
    }
    /// Pieza en relieve: sombra, degradado y filo de luz.
    fn pieza(&mut self, s: &Path, a: C, b: C) {
        self.sombra(s);
        let r = s.bounds();
        self.g(s, a, b, r.top(), r.bottom());
        let mut q = Paint { anti_alias: true, ..Default::default() };
        q.shader = LinearGradient::new(Point::from_xy(0.0, r.top()), Point::from_xy(0.0, r.bottom()), vec![GradientStop::new(0.0, col([255; 3], 0.75)), GradientStop::new(0.4, col([255; 3], 0.0)), GradientStop::new(1.0, col([255; 3], 0.0))], SpreadMode::Pad, Transform::identity()).unwrap();
        self.p.stroke_path(s, &q, &Stroke { width: 2.5, ..Default::default() }, Transform::identity(), Some(&self.mask));
    }
}

fn trazo(v: &[(f32, f32)]) -> Path { let mut b = PathBuilder::new(); for (i, (x, y)) in v.iter().enumerate() { if i == 0 { b.move_to(*x, *y) } else { b.line_to(*x, *y) } } b.finish().unwrap() }

const W: C = [255, 255, 255];
const GRIS: C = [214, 218, 226];
const TINTA: C = [30, 31, 36];

/// `acento`: el color que eligió el usuario, para lo que es de eterDesk.
pub fn dibujar(i: Icono, acento: C) -> Bitmap {
    let osc = |c: C, k: f32| c.map(|v| (v as f32 * k) as u8);
    let mut l;
    match i {
        Inicio => {
            l = Lienzo::placa([252, 252, 253], [222, 225, 232]);
            l.pieza(&rr(52.0, 52.0, 70.0, 70.0, 22.0), [70, 74, 86], TINTA);
            l.pieza(&circ(169.0, 87.0, 36.0), acento, osc(acento, 0.80));
            l.pieza(&rr(52.0, 134.0, 70.0, 70.0, 22.0), [70, 74, 86], TINTA);
            l.pieza(&rr(134.0, 134.0, 70.0, 70.0, 22.0), [70, 74, 86], TINTA);
        }
        Archivos => {
            l = Lienzo::placa([110, 200, 255], [24, 112, 236]);
            l.pieza(&poli(&[(46.0, 66.0), (110.0, 66.0), (128.0, 86.0), (210.0, 86.0), (210.0, 180.0), (46.0, 180.0)], 16.0), [214, 238, 255], [150, 204, 250]);
            l.pieza(&rr(72.0, 78.0, 112.0, 70.0, 8.0), W, [236, 242, 250]);
            l.pieza(&poli(&[(40.0, 112.0), (216.0, 112.0), (206.0, 196.0), (50.0, 196.0)], 18.0), W, [206, 230, 252]);
            l.f(&rr(98.0, 166.0, 60.0, 8.0, 4.0), [96, 170, 238]);
        }
        Recursos => {
            l = Lienzo::placa([74, 78, 90], [26, 27, 32]);
            for (k, h) in [62.0, 104.0, 82.0, 138.0].into_iter().enumerate() {
                let x = 50.0 + k as f32 * 42.0;
                l.ga(&rr(x, 58.0, 30.0, 142.0, 11.0), (W, 0.10), (W, 0.05), 58.0, 200.0);
                l.pieza(&rr(x, 200.0 - h, 30.0, h, 11.0), acento, osc(acento, 0.66));
            }
        }
        Papelera | PapeleraLlena => {
            l = Lienzo::placa([246, 248, 251], [204, 210, 220]);
            if i == PapeleraLlena {
                l.pieza(&poli(&[(92.0, 52.0), (138.0, 40.0), (150.0, 96.0), (100.0, 104.0)], 6.0), W, GRIS);
                l.pieza(&poli(&[(132.0, 56.0), (176.0, 66.0), (162.0, 110.0), (124.0, 98.0)], 6.0), acento, osc(acento, 0.85));
            } else {
                l.pieza(&rr(104.0, 48.0, 48.0, 22.0, 10.0), [150, 158, 174], [118, 126, 142]);
                l.pieza(&rr(60.0, 62.0, 136.0, 22.0, 11.0), [186, 193, 206], [138, 146, 162]);
            }
            l.pieza(&poli(&[(68.0, 92.0), (188.0, 92.0), (176.0, 212.0), (80.0, 212.0)], 18.0), [170, 178, 193], [104, 112, 128]);
            for (a, b) in [(104.0, 108.0), (128.0, 128.0), (152.0, 148.0)] { l.linea(&trazo(&[(a, 116.0), (b, 188.0)]), [222, 227, 235], 7.0) }
        }
        Ajustes => {
            l = Lienzo::placa([176, 183, 196], [96, 103, 118]);
            for (k, x) in [0.68, 0.30, 0.56].into_iter().enumerate() {
                let y = 74.0 + k as f32 * 54.0;
                l.f(&rr(48.0, y - 8.0, 160.0, 16.0, 8.0), [62, 67, 79]);
                l.f(&rr(48.0, y - 8.0, 160.0 * x, 16.0, 8.0), acento);
                l.pieza(&circ(48.0 + 160.0 * x, y, 21.0), W, GRIS);
            }
        }
        Notas => {
            l = Lienzo::placa([255, 255, 255], [232, 234, 238]);
            l.g(&rr(0.0, 0.0, 256.0, 66.0, 0.0), [255, 214, 92], [247, 183, 40], 0.0, 66.0);
            for k in 0..5 { l.pieza(&circ(48.0 + k as f32 * 40.0, 66.0, 8.0), [120, 124, 134], [70, 73, 82]) }
            for (k, w) in [150.0, 128.0, 96.0].into_iter().enumerate() { l.f(&rr(48.0, 106.0 + k as f32 * 34.0, w, 11.0, 5.5), [190, 195, 205]) }
            l.pieza(&poli(&[(140.0, 196.0), (196.0, 128.0), (218.0, 146.0), (162.0, 214.0), (136.0, 222.0)], 5.0), [255, 146, 84], [226, 88, 40]);
        }
        Calculadora => {
            l = Lienzo::placa([82, 86, 98], [30, 31, 37]);
            l.g(&rr(44.0, 42.0, 168.0, 50.0, 14.0), [206, 226, 214], [170, 198, 184], 42.0, 92.0);
            l.f(&rr(150.0, 60.0, 46.0, 14.0, 7.0), [50, 66, 58]);
            for y in 0..3 { for x in 0..4 {
                let r = rr(44.0 + x as f32 * 44.0, 108.0 + y as f32 * 38.0, 36.0, 30.0, 11.0);
                if x == 3 { l.pieza(&r, [255, 170, 74], [240, 118, 30]) } else { l.pieza(&r, [236, 238, 243], [190, 195, 206]) }
            } }
        }
        Terminal => {
            l = Lienzo::placa([58, 61, 72], [16, 17, 21]);
            l.g(&rr(0.0, 0.0, 256.0, 52.0, 0.0), [104, 109, 124], [78, 82, 95], 0.0, 52.0);
            l.linea(&trazo(&[(62.0, 100.0), (104.0, 136.0), (62.0, 172.0)]), acento, 19.0);
            l.linea(&trazo(&[(124.0, 176.0), (190.0, 176.0)]), W, 17.0);
        }
        Correo => {
            l = Lienzo::placa([255, 170, 110], [238, 84, 62]);
            l.pieza(&poli(&[(44.0, 104.0), (128.0, 44.0), (212.0, 104.0), (212.0, 200.0), (44.0, 200.0)], 12.0), [255, 226, 206], [250, 196, 170]);
            l.pieza(&rr(66.0, 70.0, 124.0, 96.0, 10.0), W, [240, 242, 247]);
            l.f(&rr(86.0, 90.0, 84.0, 10.0, 5.0), [240, 128, 92]);
            l.f(&rr(86.0, 110.0, 58.0, 10.0, 5.0), [208, 212, 221]);
            l.pieza(&poli(&[(44.0, 116.0), (128.0, 168.0), (212.0, 116.0), (212.0, 200.0), (44.0, 200.0)], 12.0), W, [246, 222, 208]);
        }
        Calendario => {
            l = Lienzo::placa([255, 255, 255], [230, 233, 238]);
            l.g(&rr(0.0, 0.0, 256.0, 72.0, 0.0), [116, 128, 246], [82, 84, 220], 0.0, 72.0);
            for x in [80.0, 176.0] { l.pieza(&rr(x - 8.0, 22.0, 16.0, 40.0, 8.0), W, GRIS) }
            for y in 0..3 { for x in 0..4 {
                let c = (62.0 + x as f32 * 44.0, 108.0 + y as f32 * 42.0);
                if (x, y) == (2, 1) { l.pieza(&circ(c.0, c.1, 19.0), [255, 130, 96], [236, 82, 58]) } else { l.f(&circ(c.0, c.1, 11.0), [200, 205, 215]) }
            } }
        }
        Fotos => {
            l = Lienzo::placa([142, 214, 255], [252, 226, 190]);
            l.pieza(&circ(178.0, 82.0, 27.0), [255, 244, 190], [255, 204, 84]);
            l.pieza(&poli(&[(-20.0, 280.0), (-20.0, 176.0), (84.0, 88.0), (190.0, 200.0), (230.0, 280.0)], 26.0), [122, 142, 226], [70, 80, 178]);
            l.pieza(&poli(&[(60.0, 280.0), (178.0, 130.0), (290.0, 230.0), (290.0, 290.0)], 26.0), [84, 206, 168], [30, 134, 122]);
        }
        Musica => {
            l = Lienzo::placa([190, 124, 255], [102, 52, 214]);
            for (k, h) in [52.0, 104.0, 146.0, 86.0, 122.0, 60.0].into_iter().enumerate() { l.pieza(&rr(42.0 + k as f32 * 30.0, 128.0 - h / 2.0, 20.0, h, 10.0), W, [222, 206, 255]) }
        }
        Camara => {
            l = Lienzo::placa([236, 239, 244], [178, 185, 198]);
            l.pieza(&circ(128.0, 134.0, 76.0), [84, 88, 101], [34, 36, 43]);
            l.g(&circ(128.0, 134.0, 55.0), [36, 66, 142], [96, 190, 238], 80.0, 190.0);
            l.g(&circ(128.0, 134.0, 29.0), [14, 20, 46], [36, 62, 128], 105.0, 163.0);
            l.ga(&circ(109.0, 113.0, 12.0), (W, 0.95), (W, 0.55), 100.0, 126.0);
            l.pieza(&circ(206.0, 52.0, 13.0), [255, 150, 90], [236, 90, 50]);
        }
        Reloj => {
            l = Lienzo::placa([66, 70, 82], [22, 23, 28]);
            l.pieza(&circ(128.0, 128.0, 88.0), W, [222, 226, 233]);
            for k in 0..12 { let t = k as f32 / 12.0 * std::f32::consts::TAU; l.f(&circ(128.0 + 70.0 * t.sin(), 128.0 - 70.0 * t.cos(), if k % 3 == 0 { 6.0 } else { 3.5 }), [140, 146, 158]) }
            l.linea(&trazo(&[(128.0, 128.0), (128.0, 76.0)]), TINTA, 11.0);
            l.linea(&trazo(&[(128.0, 128.0), (166.0, 148.0)]), TINTA, 11.0);
            l.pieza(&circ(128.0, 128.0, 11.0), acento, osc(acento, 0.8));
        }
        Pintura => {
            l = Lienzo::placa([255, 255, 255], [228, 231, 238]);
            for (k, c) in [[255u8, 108, 92], [255, 190, 62], [88, 204, 140], [84, 150, 255]].into_iter().enumerate() { l.pieza(&rr(38.0 + k as f32 * 46.0, 132.0 - (k % 2) as f32 * 22.0, 42.0, 170.0, 20.0), c, osc(c, 0.84)) }
            l.pieza(&poli(&[(112.0, 34.0), (146.0, 34.0), (150.0, 98.0), (108.0, 98.0)], 10.0), [176, 122, 80], [122, 78, 46]);
            l.pieza(&rr(98.0, 90.0, 62.0, 26.0, 7.0), GRIS, [150, 157, 170]);
        }
        Tienda => {
            l = Lienzo::placa([96, 224, 208], [14, 142, 160]);
            l.linea(&{ let mut b = PathBuilder::new(); b.move_to(94.0, 104.0); b.cubic_to(94.0, 34.0, 162.0, 34.0, 162.0, 104.0); b.finish().unwrap() }, [232, 252, 249], 14.0);
            l.pieza(&poli(&[(56.0, 90.0), (200.0, 90.0), (210.0, 206.0), (46.0, 206.0)], 20.0), W, [206, 240, 237]);
            l.pieza(&circ(128.0, 150.0, 23.0), [255, 170, 110], [240, 108, 66]);
        }
        Grabadora => {
            l = Lienzo::placa([255, 126, 120], [206, 38, 66]);
            l.linea(&{ let mut b = PathBuilder::new(); b.move_to(76.0, 122.0); b.cubic_to(76.0, 196.0, 180.0, 196.0, 180.0, 122.0); b.finish().unwrap() }, [255, 222, 222], 13.0);
            l.linea(&trazo(&[(128.0, 180.0), (128.0, 210.0)]), [255, 222, 222], 13.0);
            l.pieza(&rr(98.0, 44.0, 60.0, 106.0, 30.0), W, [240, 214, 218]);
        }
        Recorte => {
            l = Lienzo::placa([255, 255, 255], [226, 230, 237]);
            l.pieza(&rr(82.0, 82.0, 92.0, 92.0, 16.0), [130, 200, 255], [70, 126, 240]);
            for (a, b, c) in [((48.0, 94.0), (48.0, 48.0), (94.0, 48.0)), ((162.0, 48.0), (208.0, 48.0), (208.0, 94.0)), ((208.0, 162.0), (208.0, 208.0), (162.0, 208.0)), ((94.0, 208.0), (48.0, 208.0), (48.0, 162.0))] { l.linea(&trazo(&[a, b, c]), [66, 70, 82], 14.0) }
        }
        Escudo => {
            l = Lienzo::placa([112, 218, 156], [22, 136, 96]);
            let s = |k: f32| { let f = |x: f32, y: f32| (128.0 + (x - 128.0) * k, 126.0 + (y - 126.0) * k); let mut b = PathBuilder::new(); let m = f(128.0, 40.0); b.move_to(m.0, m.1); let (a, c) = (f(160.0, 62.0), f(200.0, 66.0)); b.quad_to(a.0, a.1, c.0, c.1); let (a, d, e) = (f(204.0, 146.0), f(176.0, 192.0), f(128.0, 214.0)); b.cubic_to(a.0, a.1, d.0, d.1, e.0, e.1); let (a, d, e) = (f(80.0, 192.0), f(52.0, 146.0), f(56.0, 66.0)); b.cubic_to(a.0, a.1, d.0, d.1, e.0, e.1); let a = f(96.0, 62.0); b.quad_to(a.0, a.1, m.0, m.1); b.close(); b.finish().unwrap() };
            l.pieza(&s(1.0), W, [206, 236, 220]);
            l.linea(&trazo(&[(96.0, 128.0), (120.0, 152.0), (162.0, 102.0)]), [30, 148, 104], 17.0);
        }
        Video => {
            l = Lienzo::placa([84, 92, 116], [28, 31, 42]);
            for y in 0..5 { for x in [22.0, 214.0] { l.f(&rr(x, 26.0 + y as f32 * 44.0, 20.0, 26.0, 7.0), [150, 158, 178]) } }
            l.pieza(&poli(&[(98.0, 74.0), (98.0, 182.0), (190.0, 128.0)], 16.0), [255, 176, 96], [240, 98, 70]);
        }
        Mapa => {
            l = Lienzo::placa([196, 236, 190], [120, 200, 146]);
            l.linea(&trazo(&[(-10.0, 190.0), (90.0, 150.0), (150.0, 210.0), (270.0, 160.0)]), W, 26.0);
            l.linea(&trazo(&[(60.0, -10.0), (86.0, 150.0)]), [250, 226, 150], 18.0);
            l.pieza(&{ let mut b = PathBuilder::new(); b.move_to(150.0, 184.0); b.cubic_to(96.0, 124.0, 100.0, 48.0, 150.0, 48.0); b.cubic_to(200.0, 48.0, 204.0, 124.0, 150.0, 184.0); b.close(); b.finish().unwrap() }, [255, 122, 104], [220, 52, 66]);
            l.f(&circ(150.0, 98.0, 18.0), W);
        }
        Clima => {
            l = Lienzo::placa([92, 172, 255], [34, 92, 214]);
            l.pieza(&circ(164.0, 94.0, 44.0), [255, 236, 150], [255, 184, 56]);
            let mut b = PathBuilder::new();
            b.move_to(84.0, 200.0); b.cubic_to(30.0, 200.0, 32.0, 134.0, 78.0, 138.0); b.cubic_to(86.0, 92.0, 150.0, 96.0, 156.0, 140.0); b.cubic_to(212.0, 134.0, 214.0, 200.0, 164.0, 200.0); b.close();
            l.pieza(&b.finish().unwrap(), W, [212, 230, 252]);
        }
        Ayuda => {
            l = Lienzo::placa([255, 214, 110], [244, 150, 40]);
            l.pieza(&poli(&[(44.0, 58.0), (212.0, 58.0), (212.0, 176.0), (124.0, 176.0), (84.0, 214.0), (84.0, 176.0), (44.0, 176.0)], 22.0), W, [255, 236, 208]);
            for x in 0..3 { l.f(&circ(88.0 + x as f32 * 40.0, 117.0, 12.0), [240, 146, 46]) }
        }
    }
    let mut b = Bitmap { w: 256, h: 256, px: l.p.data().to_vec() };
    for p in b.px.chunks_exact_mut(4) { p.swap(0, 2) }
    b
}
