//! Carteles de notificaciones dibujados por eterDesk.
//! Windows muestra los suyos en una ventana de ShellExperienceHost. Cuando aparece, se la corre fuera de la
//! pantalla y se dibuja el nuestro. No se cambia ninguna configuración: si eterDesk se cierra, Windows vuelve a
//! ubicar su cartel solo. Si Windows no muestra uno (no molestar, app silenciada), acá tampoco aparece.
use super::*;
use eterdesk::avisos::{self, Aviso};
use std::collections::HashSet;
use std::sync::{Condvar, Mutex};

const MSG_NUEVO: u32 = WM_APP + 1;
const T: usize = 1;
const MAX: usize = 3;
/// Ancho del cartel y márgenes, sin escalar
const W: f32 = 364.0;
const M: f32 = 14.0;
const VIDA: f32 = 6.0;
const LEJOS: i32 = -32000;

pub static ON: AtomicBool = AtomicBool::new(true);
static VENTANA: AtomicIsize = AtomicIsize::new(0);
static COLA: Mutex<Vec<(Aviso, Option<Bitmap>)>> = Mutex::new(vec![]);
static AVISO: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Llamadas, alarmas y seguridad necesitan los botones de Windows: esos quedan como están.
fn de_windows(a: &Aviso) -> bool {
    let id = a.aumid.to_lowercase();
    let t = format!("{} {}", a.titulo, a.texto).to_lowercase();
    ["securityandmaintenance", "sechealthui", "windows.defender", "windowsalarms", "bthquickpair", "autoplay", "devicepairing", "deviceconsent", "consentux"].iter().any(|x| id.contains(x))
        || ["llamada entrante", "videollamada entrante", "te está llamando", "incoming call", "incoming video call", "incoming voice call", "is calling"].iter().any(|x| t.contains(x))
}

/// El cartel de Windows, si está a la vista. EnumWindows no lo lista: hay que buscarlo por clase.
unsafe fn el_de_windows() -> Option<(HWND, RECT)> {
    let mut h = HWND::default();
    loop {
        h = FindWindowExW(None, Some(h).filter(|h| !h.is_invalid()), w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()).ok().filter(|h| !h.is_invalid())?;
        let mut t = [0u16; 96];
        let n = GetWindowTextW(h, &mut t);
        let t = from_wide(&t[..n as usize]).to_lowercase();
        // "Nueva notificación", "New notification"; el centro de notificaciones no
        if !t.contains("notific") || t.contains("cent") || !IsWindowVisible(h).as_bool() { continue }
        let mut tapada = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut tapada as *mut _ as _, 4);
        if tapada != 0 { continue }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if !process_exe(pid).0.to_lowercase().ends_with("\\shellexperiencehost.exe") { continue }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_ok() { return Some((h, r)) }
    }
}
unsafe fn mover(h: HWND, x: i32, y: i32) {
    let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
}

/// Apareció una ventana del sistema: mirar ya, sin esperar la próxima vuelta.
pub unsafe fn aparecio(h: HWND) {
    if ON.load(SeqCst) && class_name(h) == "Windows.UI.Core.CoreWindow" {
        *AVISO.0.lock().unwrap() = true;
        AVISO.1.notify_one();
    }
}

static PIDEN: Mutex<Vec<u32>> = Mutex::new(vec![]);
/// Los permisos que siguen esperando. true = apareció uno nuevo. Los carteles se van solos al resolverse.
pub fn permisos(h: &[isize]) -> bool {
    let h: Vec<u32> = h.iter().map(|x| *x as u32).collect();
    let antes = std::mem::replace(&mut *PIDEN.lock().unwrap(), h.clone());
    let nuevos: Vec<u32> = h.into_iter().filter(|x| !antes.contains(x)).collect();
    if ON.load(SeqCst) && !nuevos.is_empty() {
        // uno solo alcanza, aunque lleguen varios juntos
        mostrar(Aviso { id: nuevos[0], app: "Windows".into(), aumid: PERMISO.into(), titulo: "Piden permiso de administrador".into(), texto: "Tocá acá para ver qué programa es y decidir.".into(), cuando: 0 });
    }
    !nuevos.is_empty()
}

fn icono_de(a: &Aviso) -> Option<Bitmap> {
    if a.aumid == PERMISO { return Some(dibujo::dibujar(Icono::Escudo, Tema::load().accent)) }
    if a.aumid.is_empty() { return shell::app_icon(&std::env::current_exe().ok()?.display().to_string()) }
    let t = format!("shell:AppsFolder\\{}", a.aumid);
    if !shell::existe(&t) { return None }
    shell::app_icon_for(&t)
}

pub fn mostrar(a: Aviso) {
    let ic = icono_de(&a);
    COLA.lock().unwrap().push((a, ic));
    let h = VENTANA.load(SeqCst);
    if h != 0 { unsafe { let _ = PostMessageW(Some(hw(h)), MSG_NUEVO, WPARAM(0), LPARAM(0)); } }
}

/// Hilo que lee las notificaciones: cuenta para la campana y decide de quién es cada cartel.
pub fn vigilar() {
    shell::com_init();
    // el permiso es de Windows y lo pide una sola vez; si se niega, sigue todo como antes
    if ON.load(SeqCst) { let _ = avisos::leer(true); }
    let mut vistos: Option<HashSet<u32>> = None;
    let mut pend: Vec<(Aviso, Instant)> = vec![];
    // (desde cuándo está a la vista, de quién es: Some(true) = nuestro)
    let mut ses: Option<(Instant, Option<bool>)> = None;
    let mut lugar: Option<(isize, RECT)> = None;
    loop {
        let puede = ON.load(SeqCst) && vistos.is_some();
        let b = if puede { unsafe { el_de_windows() } } else { None };
        match b {
            Some((h, r)) => {
                let s = ses.get_or_insert((Instant::now(), None));
                if s.1 != Some(false) && r.left > LEJOS / 2 {
                    lugar = Some((h.0 as isize, r));
                    unsafe { mover(h, LEJOS, LEJOS) }
                }
            }
            None => ses = None,
        }
        match avisos::leer(false) {
            Ok(v) => {
                AVISOS.store(v.len() as isize, SeqCst);
                let ids: HashSet<u32> = v.iter().map(|a| a.id).collect();
                if let Some(ya) = &vistos {
                    // vienen de más nueva a más vieja
                    for a in v.into_iter().rev().filter(|a| !ya.contains(&a.id)) {
                        let nuestro = !de_windows(&a);
                        // la más nueva manda, aunque la anterior se le haya dejado a Windows
                        if let Some(s) = &mut ses { s.1 = Some(nuestro) }
                        if nuestro { pend.push((a, Instant::now())) }
                    }
                }
                vistos = Some(ids);
            }
            Err(_) => { AVISOS.store(-1, SeqCst); vistos = None }
        }
        pend.retain(|p| p.1.elapsed() < Duration::from_secs(8));
        if let Some(s) = &mut ses {
            if s.1 != Some(false) && !pend.is_empty() {
                s.1 = Some(true);
                for (a, _) in pend.drain(..) { mostrar(a) }
            }
            // no figura entre las notificaciones: no se puede dibujar, así que se devuelve
            if s.1.is_none() && s.0.elapsed() > Duration::from_millis(700) || vistos.is_none() { s.1 = Some(false) }
            if s.1 == Some(false) { if let Some((h, r)) = lugar.take() { unsafe { mover(hw(h), r.left, r.top) } } }
        }
        let g = AVISO.0.lock().unwrap();
        let ms = if ses.is_some() { 100 } else if ON.load(SeqCst) { 1500 } else { 5000 };
        let (mut g, _) = AVISO.1.wait_timeout_while(g, Duration::from_millis(ms), |x| !*x).unwrap();
        *g = false;
    }
}

// ───────────────────────── dibujo ─────────────────────────

struct Uno { a: Aviso, ic: Option<Icon>, alto: f32, y: f32, x: f32, resto: f32, sale: bool }
struct Estado { h: HWND, v: Vec<Uno>, font: *mut GpFontFamily, bold: *mut GpFontFamily, mouse: Option<(f32, f32)>, antes: Instant }
thread_local! { static E: RefCell<Option<Estado>> = const { RefCell::new(None) }; }

pub unsafe fn crear(font: *mut GpFontFamily, bold: *mut GpFontFamily) {
    let hinst = GetModuleHandleW(None).unwrap();
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: w!("eterDesk.Carteles"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
    RegisterClassW(&wc);
    let Ok(h) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("eterDesk.Carteles"), w!("eterDesk Carteles"), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst.into()), None) else { return };
    E.with(|e| *e.borrow_mut() = Some(Estado { h, v: vec![], font, bold, mouse: None, antes: Instant::now() }));
    VENTANA.store(h.0 as isize, SeqCst);
}

unsafe fn texto(g: *mut GpGraphics, fam: *mut GpFontFamily, s: &str, r: RectF, size: f32, c: u32, varias: bool) -> f32 {
    let (mut f, mut fmt, mut b) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
    GdipCreateFont(fam, size, 0, UnitPixel, &mut f);
    GdipCreateStringFormat(if varias { 0x2000 } else { 0x1000 }, 0, &mut fmt); // solo líneas enteras / una sola línea
    GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
    let t = wide(s);
    let mut m = RectF::default();
    GdipMeasureString(g, PCWSTR(t.as_ptr()), -1, f, &r, fmt, &mut m, std::ptr::null_mut(), std::ptr::null_mut());
    if c != 0 {
        GdipCreateSolidFill(c, &mut b);
        GdipDrawString(g, PCWSTR(t.as_ptr()), -1, f, &r, fmt, b as _);
        GdipDeleteBrush(b as _);
    }
    GdipDeleteStringFormat(fmt);
    GdipDeleteFont(f);
    m.Height
}

impl Estado {
    /// Rectángulo del cartel `i` dentro de la ventana, sin escalar
    fn caja(&self, i: usize) -> (f32, f32) { let u = &self.v[i]; (M + (1.0 - u.x) * (W + 2.0 * M), M + u.y) }
    fn bajo_mouse(&self) -> Option<usize> {
        let (x, y) = self.mouse?;
        (0..self.v.len()).find(|i| { let (cx, cy) = self.caja(*i); x >= cx && x < cx + W && y >= cy && y < cy + self.v[*i].alto })
    }

    fn sumar(&mut self) {
        let medir = unsafe { Surface::new(8, 8) };
        for (a, ic) in COLA.lock().unwrap().drain(..) {
            let h = if a.texto.is_empty() { 0.0 } else { unsafe { texto(medir.g, self.font, &a.texto, RectF { X: 0.0, Y: 0.0, Width: W - 82.0, Height: 38.0 }, 13.0, 0, true) } };
            let alto = (54.0 + h).max(68.0);
            self.v.insert(0, Uno { a, ic: ic.and_then(to_icon), alto, y: 0.0, x: 0.0, resto: VIDA, sale: false });
        }
        for u in self.v.iter_mut().filter(|u| !u.sale && u.a.aumid != PERMISO).skip(MAX) { u.sale = true }
        self.antes = Instant::now();
        self.paso();
    }

    fn paso(&mut self) {
        let dt = self.antes.elapsed().as_secs_f32().min(0.25);
        self.antes = Instant::now();
        let anim = with(|d| d.tema.anim).unwrap_or(true);
        let quieto = self.bajo_mouse().is_some();
        let k = if anim { 1.0 - (-13.0 * dt).exp() } else { 1.0 };
        let (mut y, mut mueve) = (0.0, false);
        for u in &mut self.v {
            if u.a.aumid == PERMISO { if !PIDEN.lock().unwrap().contains(&u.a.id) { u.sale = true } }
            else if !u.sale && !quieto && u.x > 0.9 { u.resto -= dt; if u.resto <= 0.0 { u.sale = true } }
            let meta = if u.sale { 0.0 } else { 1.0 };
            // el que entra ya nace en su lugar; los de abajo se corren
            if u.x == 0.0 { u.y = y }
            u.x += (meta - u.x) * k;
            u.y += (y - u.y) * k;
            if (u.x - meta).abs() < 0.004 { u.x = meta }
            if (u.y - y).abs() < 0.4 { u.y = y }
            mueve |= u.x != meta || u.y != y;
            if !u.sale { y += u.alto + 9.0 }
        }
        self.v.retain(|u| !(u.sale && u.x == 0.0));
        self.dibujar();
        unsafe {
            if self.v.is_empty() { let _ = KillTimer(Some(self.h), T); let _ = ShowWindow(self.h, SW_HIDE); self.mouse = None; }
            else { SetTimer(Some(self.h), T, if mueve { 15 } else { 150 }, None); }
        }
    }

    fn dibujar(&self) {
        if self.v.is_empty() { return }
        let Some((mon, z, light, ac)) = with(|d| (d.mon, d.px(1.0), d.light, d.tema.accent)) else { return };
        let (cw, ch) = (W + 2.0 * M, self.v.iter().map(|u| u.y + u.alto).fold(0.0, f32::max) + 2.0 * M);
        let (sw, sh) = ((cw * z).ceil() as i32, (ch * z).ceil() as i32);
        let (fg, bg, line) = if light { (0x181717, 0xf8faed, 0x000000) } else { (0xf8faed, 0x181717, 0xffffff) };
        let acc = (ac[0] as u32) << 16 | (ac[1] as u32) << 8 | ac[2] as u32;
        let sobre = self.bajo_mouse();
        unsafe {
            let s = Surface::new(sw, sh);
            let g = s.g;
            let r = |x: f32, y: f32, w: f32, h: f32| RectF { X: x * z, Y: y * z, Width: w * z, Height: h * z };
            for i in (0..self.v.len()).rev() {
                let u = &self.v[i];
                let (x, y) = self.caja(i);
                for k in 1..=5 { let k = k as f32 * 2.0; fill_round(g, (x - k) * z, (y - k + 3.0) * z, (W + 2.0 * k) * z, (u.alto + 2.0 * k) * z, (20.0 + k) * z, argb(9, 0)) }
                fill_round(g, x * z, y * z, W * z, u.alto * z, 20.0 * z, argb(244, if sobre == Some(i) { mix(bg, fg, 0.05) } else { bg }));
                stroke_round(g, x * z + 0.5, y * z + 0.5, W * z - 1.0, u.alto * z - 1.0, 20.0 * z, argb(if light { 28 } else { 46 }, line), 1.0);
                match &u.ic {
                    Some(ic) => { GdipDrawImageRectI(g, ic.bmp as _, ((x + 14.0) * z) as i32, ((y + 15.0) * z) as i32, (38.0 * z) as i32, (38.0 * z) as i32); }
                    None => {
                        fill_round(g, (x + 14.0) * z, (y + 15.0) * z, 38.0 * z, 38.0 * z, 11.0 * z, argb(255, acc));
                        texto(g, self.bold, &u.a.app.chars().next().unwrap_or('•').to_uppercase().to_string(), r(x + 24.0, y + 23.0, 30.0, 24.0), 17.0 * z, argb(255, 0x181717), false);
                    }
                }
                let baja = if u.a.texto.is_empty() { 6.0 } else { 0.0 };
                texto(g, self.font, &u.a.app, r(x + 62.0, y + 11.0 + baja, W - 130.0, 17.0), 11.5 * z, argb(165, fg), false);
                if sobre == Some(i) {
                    fill_round(g, (x + W - 31.0) * z, (y + 9.0) * z, 21.0 * z, 21.0 * z, 10.5 * z, argb(38, fg));
                    let mut p = std::ptr::null_mut();
                    GdipCreatePen1(argb(230, fg), 1.5 * z, UnitPixel, &mut p);
                    let (a, b, c, d) = ((x + W - 24.0) * z, (y + 16.0) * z, (x + W - 17.0) * z, (y + 23.0) * z);
                    GdipDrawLine(g, p, a, b, c, d);
                    GdipDrawLine(g, p, a, d, c, b);
                    GdipDeletePen(p);
                } else { texto(g, self.font, "ahora", r(x + W - 47.0, y + 11.0, 44.0, 17.0), 11.5 * z, argb(130, fg), false); }
                texto(g, self.bold, if u.a.titulo.is_empty() { &u.a.app } else { &u.a.titulo }, r(x + 62.0, y + 27.0 + baja, W - 78.0, 20.0), 14.0 * z, argb(255, fg), false);
                if !u.a.texto.is_empty() { texto(g, self.font, &u.a.texto, r(x + 62.0, y + 45.0, W - 78.0, u.alto - 50.0), 13.0 * z, argb(215, fg), true); }
            }
            GdipFlush(g, FlushIntentionSync);
            #[cfg(feature = "demo")]
            if let Some(im) = image::RgbaImage::from_raw(sw as u32, sh as u32, std::slice::from_raw_parts(s.bits, (sw * sh * 4) as usize).chunks_exact(4).flat_map(|p| { let a = p[3].max(1) as u32; [2, 1, 0].map(|k| (p[k] as u32 * 255 / a).min(255) as u8).into_iter().chain([p[3]]) }).collect()) { let _ = im.save("C:\\carteles.png"); }
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.h, None, Some(&POINT { x: mon.right - sw, y: mon.top }), Some(&SIZE { cx: sw, cy: sh }), Some(s.dc), Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA);
            let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    fn clic(&mut self) {
        let Some(i) = self.bajo_mouse() else { return };
        let (cx, cy) = self.caja(i);
        let (x, y) = self.mouse.unwrap_or_default();
        let u = &mut self.v[i];
        u.sale = true;
        // la cruz solo saca el cartel: el aviso queda en la campana
        if !(x > cx + W - 38.0 && y < cy + 36.0) && !u.a.aumid.is_empty() {
            if u.a.aumid == PERMISO {
                let h = u.a.id as isize;
                self.mouse = None;
                self.paso();
                unsafe { ver_permiso(h) }
                return;
            }
            let a = u.a.clone();
            std::thread::spawn(move || {
                shell::com_init();
                if shell::launch(&format!("shell:AppsFolder\\{}", a.aumid), "", "", None).is_ok() { avisos::quitar(Some(a.id)) }
            });
        }
        self.mouse = None;
        self.paso();
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let e = |f: &mut dyn FnMut(&mut Estado)| E.with(|e| { if let Ok(mut e) = e.try_borrow_mut() { if let Some(e) = e.as_mut() { f(e) } } });
    match m {
        MSG_NUEVO => e(&mut |e| e.sumar()),
        WM_TIMER => e(&mut |e| e.paso()),
        WM_MOUSEMOVE => {
            let z = with(|d| d.px(1.0)).unwrap_or(1.0);
            e(&mut |e| {
                let antes = e.bajo_mouse();
                if e.mouse.is_none() {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                e.mouse = Some(((lp.0 & 0xffff) as i16 as f32 / z, (lp.0 >> 16 & 0xffff) as i16 as f32 / z));
                if e.bajo_mouse() != antes { e.dibujar() }
            });
        }
        WM_MOUSELEAVE => e(&mut |e| { e.mouse = None; e.dibujar() }),
        WM_LBUTTONUP => e(&mut |e| e.clic()),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    LRESULT(0)
}
