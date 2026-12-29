//! Widgets sobre el escritorio. Una sola ventana, siempre atrás de todo y recortada con la forma de los
//! widgets: fuera de ellos no existe, así que los clics llegan a los íconos del escritorio.
use crate::glass::{self, Wall};
use crate::host::{self, hot, Host, Puesto};
use crate::recursos::cpu_times;
use crate::widgets::{self, Act};
use crate::{apps, ui};
use eframe::egui::*;
use egui_phosphor::regular as ic;
use eterdesk::{config, shell, wide, EV_ESCRITORIO};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Escritorio {
    ctx: Context,
    hwnd: isize,
    v: Vec<Puesto>,
    h: Host,
    wall: Option<Wall>,
    wall_key: Option<(std::path::PathBuf, std::time::SystemTime)>,
    wall_size: (u32, u32),
    rx: mpsc::Receiver<Wall>,
    tx: mpsc::Sender<Wall>,
    drag: Option<(usize, Vec2)>,
    region: Vec<[i32; 5]>,
    cpu: ((u64, u64), f32, Instant),
    avisados: Vec<u64>,
    tema: Option<std::time::SystemTime>,
}

unsafe extern "system" fn atras(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if m == WM_WINDOWPOSCHANGING {
        // aunque reciba el foco para escribir, nunca pasa adelante de otra ventana
        let p = &mut *(lp.0 as *mut WINDOWPOS);
        p.hwndInsertAfter = HWND_BOTTOM;
        p.flags &= !SWP_NOZORDER;
    }
    windows::Win32::UI::Shell::DefSubclassProc(h, m, wp, lp)
}

impl Escritorio {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let hwnd = match cc.window_handle().map(|h| h.as_raw()) { Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(), _ => 0 };
        let h = HWND(hwnd as _);
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize));
            // dueño = el escritorio: así "Mostrar escritorio" no los tapa
            if let Ok(p) = FindWindowW(w!("Progman"), PCWSTR::null()) { SetWindowLongPtrW(h, GWLP_HWNDPARENT, p.0 as isize); }
            let _ = windows::Win32::UI::Shell::SetWindowSubclass(h, Some(atras), 1, 0);
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), SWP_NOACTIVATE);
            SetWindowRgn(h, Some(CreateRectRgn(0, 0, 0, 0)), true);
        }
        let ctx = cc.egui_ctx.clone();
        ctx.set_theme(Theme::Dark);
        let c = ctx.clone();
        std::thread::spawn(move || unsafe {
            use windows::Win32::System::Threading::*;
            let (a, b) = (wide(EV_ESCRITORIO), wide(format!("{EV_ESCRITORIO}.salir")));
            let (Ok(a), Ok(b)) = (CreateEventW(None, false, false, PCWSTR(a.as_ptr())), CreateEventW(None, false, false, PCWSTR(b.as_ptr()))) else { return };
            loop {
                // cada segundo alcanza para el reloj, los temporizadores y el uso del procesador
                match WaitForMultipleObjects(&[a, b], false, 1000) {
                    WAIT_EVENT(1) => std::process::exit(0), // todo se guarda en cada cambio
                    _ => c.request_repaint(),
                }
            }
        });
        let (tx, rx) = mpsc::channel();
        Escritorio { h: Host::new(&ctx), ctx, hwnd, v: config::load("escritorio.json"), wall: None, wall_key: None, wall_size: (0, 0), rx, tx, drag: None, region: vec![], cpu: (cpu_times(), 0.0, Instant::now()), avisados: vec![], tema: None }
    }

    fn save(&self) { config::save("escritorio.json", &self.v) }

    pub fn show(&mut self, ctx: &Context) {
        ui::follow(ctx, &mut self.tema);
        ctx.set_theme(Theme::Dark);
        let new: Vec<Puesto> = host::recibir("escritorio");
        if !new.is_empty() {
            for mut p in new { p.w.id = self.v.iter().map(|x| x.w.id).max().unwrap_or(0) + 1; self.v.push(p) }
            self.save();
        }
        if self.v.is_empty() { std::process::exit(0) }
        self.h.poll();
        while let Ok(w) = self.rx.try_recv() { self.wall = Some(w) }
        let scr = ctx.screen_rect();
        let px = scr.size() * ctx.pixels_per_point();
        let (size, key) = ((px.x.round() as u32, px.y.round() as u32), glass::wall_stamp());
        if size.0 > 600 && (size != self.wall_size || key != self.wall_key) {
            self.wall_size = size;
            self.wall_key = key;
            let (t, c, g) = (self.tx.clone(), ctx.clone(), ui::tema().glow);
            std::thread::spawn(move || { let _ = t.send(glass::load_wall(&c, size.0, size.1, 0, g)); c.request_repaint() });
        }
        if self.cpu.2.elapsed().as_millis() > 900 {
            let n = cpu_times();
            let (i, a) = (n.0 - self.cpu.0 .0, n.1 - self.cpu.0 .1);
            self.cpu = (n, if a > 0 { (1.0 - i as f32 / a as f32).clamp(0.0, 1.0) } else { self.cpu.1 }, Instant::now());
            let mut m = windows::Win32::System::SystemInformation::MEMORYSTATUSEX { dwLength: 64, ..Default::default() };
            unsafe { let _ = windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut m); }
            self.h.sys_vars(self.cpu.1, (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys));
            self.timers();
        }
        let Some(wall) = self.wall.take() else { return };
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| self.draw(ui, &wall, scr));
        self.wall = Some(wall);
    }

    fn timers(&mut self) {
        let n = widgets::now();
        for p in &self.v {
            if p.w.fin > 0 && p.w.fin <= n && n - p.w.fin < 60 && !self.avisados.contains(&p.w.fin) {
                self.avisados.push(p.w.fin);
                let t = p.w.spec.titulo.clone();
                std::thread::spawn(move || {
                    unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK); }
                    if !crate::win::aviso(&t, "Terminó el tiempo.") { shell::message("eterDesk", &format!("{t}: terminó el tiempo."), MB_ICONINFORMATION); }
                });
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect) {
        let s = host::escala(scr);
        let (mut save, mut out, mut back) = (false, None, None);
        for i in 0..self.v.len() {
            let z = host::medida(&self.v[i].w.spec, s);
            let max = scr.max - z;
            let at = pos2(self.v[i].x.clamp(scr.left(), max.x.max(scr.left())), self.v[i].y.clamp(scr.top(), max.y.max(scr.top())));
            let r = Rect::from_min_size(at, z);
            let id = self.v[i].w.id;
            let q = ui.interact(r, Id::new(("puesto", id)), Sense::click_and_drag());
            if q.drag_started_by(PointerButton::Primary) { self.drag = q.interact_pointer_pos().map(|p| (i, p - r.min)) }
            // las esquinas, fuera de la curva, siguen siendo el fondo de pantalla
            let uv = |p: Pos2| pos2((p.x - scr.left()) / scr.width(), (p.y - scr.top()) / scr.height());
            ui.painter().image(wall.base.id(), r, Rect::from_min_max(uv(r.min), uv(r.max)), Color32::WHITE);
            let mut w = self.v[i].w.clone();
            self.h.fetch(&w.spec);
            self.h.plate(ui, wall, scr, r, &w.spec.color, s);
            for a in self.h.paint(ui, r, &mut w, s, true) {
                match a {
                    Act::Save => save = true,
                    Act::Open(v) => { std::thread::spawn(move || {
                        shell::com_init();
                        let all = apps::list().into_iter().map(|a| (a.id.clone(), a)).collect();
                        match widgets::target(&v, &all) { Some(t) => { let _ = shell::launch(&t, "", "", None); } None => { shell::message("eterDesk", &format!("No encontré «{v}» entre tus apps."), MB_ICONINFORMATION); } }
                    }); }
                }
            }
            self.v[i].w = w;
            if ui.rect_contains_pointer(r) && self.drag.is_none() {
                for (k, (icon, tip)) in [(ic::X, "Quitar"), (ic::ARROW_U_UP_LEFT, "Devolver al Inicio")].into_iter().enumerate() {
                    let c = r.right_top() + vec2(-20.0 - 29.0 * k as f32, 20.0) * s;
                    let b = ui.interact(Rect::from_center_size(c, Vec2::splat(27.0 * s)), Id::new(("puesto-btn", id, k)), Sense::click());
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
                    ui.painter().circle_filled(c, 12.5 * s, if b.hovered() { hot() } else { Color32::from_black_alpha(190) });
                    ui.painter().text(c, Align2::CENTER_CENTER, icon, FontId::proportional(13.0 * s), if b.hovered() { ui::on(hot()) } else { Color32::WHITE });
                    if b.clicked() { if k == 0 { out = Some(i) } else { back = Some(i) } }
                }
            }
        }
        if let Some((i, g)) = self.drag {
            if let Some(m) = ui.input(|i| i.pointer.latest_pos()) {
                let z = host::medida(&self.v[i].w.spec, s);
                let p = (m - g).clamp(scr.min, scr.max - z);
                // se alinea solo con los bordes de los otros y deja la misma separación que el Inicio
                let gap = 16.0 * s;
                let snap = |v: f32, c: Vec<f32>| c.into_iter().min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).filter(|c| (c - v).abs() < 9.0 * s).unwrap_or(v);
                let others: Vec<Rect> = self.v.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, o)| Rect::from_min_size(pos2(o.x, o.y), host::medida(&o.w.spec, s))).collect();
                self.v[i].x = snap(p.x, others.iter().flat_map(|o| [o.left(), o.right() + gap, o.left() - gap - z.x, o.right() - z.x]).collect());
                self.v[i].y = snap(p.y, others.iter().flat_map(|o| [o.top(), o.bottom() + gap, o.top() - gap - z.y, o.bottom() - z.y]).collect());
            }
            if !ui.input(|i| i.pointer.primary_down()) { self.drag = None; save = true }
            ui.ctx().request_repaint();
        }
        if let Some(i) = back { if host::pasar("inicio", &self.v[i].w) { out = Some(i) } }
        if let Some(i) = out { self.v.remove(i); save = true; ui.ctx().request_repaint() }
        if save { self.save() }
        self.recortar(ui.ctx().pixels_per_point(), s, scr);
    }

    /// La ventana existe solo donde hay un widget.
    fn recortar(&mut self, k: f32, s: f32, scr: Rect) {
        let v: Vec<[i32; 5]> = self.v.iter().map(|p| {
            let z = host::medida(&p.w.spec, s);
            let (x, y) = (p.x.clamp(0.0, (scr.width() - z.x).max(0.0)), p.y.clamp(0.0, (scr.height() - z.y).max(0.0)));
            [(x * k).floor() as i32, (y * k).floor() as i32, ((x + z.x) * k).ceil() as i32 + 1, ((y + z.y) * k).ceil() as i32 + 1, (58.0 * s * k) as i32]
        }).collect();
        if v == self.region { return }
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for r in &v {
                let q = CreateRoundRectRgn(r[0], r[1], r[2], r[3], r[4], r[4]);
                CombineRgn(Some(all), Some(all), Some(q), RGN_OR);
                let _ = DeleteObject(q.into());
            }
            SetWindowRgn(HWND(self.hwnd as _), Some(all), true);
        }
        self.region = v;
        self.ctx.request_repaint_after(Duration::from_millis(16));
    }
}
