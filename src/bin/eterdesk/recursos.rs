//! Panel de recursos: qué consume, qué arranca solo y qué se puede limpiar.
use crate::ui::{self, bold, elide, pal, Pal};
use eframe::egui::*;
use egui_phosphor::regular as ic;
use eterdesk::config::{self, EcoCfg};
use eterdesk::{shell, startup, MSG_RELOAD};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
struct Group {
    exe: String,
    pids: Vec<Pid>,
    cpu: f32,
    mem: u64,
}

struct Sample {
    cpu: f32,
    used: u64,
    total: u64,
    groups: Vec<Group>,
}

enum Msg {
    Sample(Sample),
    Temp(Vec<PathBuf>, u64),
    Cleaned(u64, usize),
}

#[derive(PartialEq, Clone, Copy)]
enum Tab { Procesos, Inicio, Limpieza }

enum Temp { No, Midiendo, Listo(Vec<PathBuf>, u64), Limpiando, Hecho(u64, usize) }

pub struct Recursos {
    tab: Tab,
    eco: EcoCfg,
    s: Option<Sample>,
    cpu: VecDeque<f32>,
    mem: VecDeque<f32>,
    by_mem: bool,
    confirm: Option<(Group, bool)>,
    start: Vec<startup::Item>,
    recheck: Option<Instant>,
    temp: Temp,
    note: Option<(String, Instant)>,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    ctx: Context,
}

/// Sin estos Windows se cae o se cierra la sesión.
const VITAL: &[&str] = &["system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "svchost.exe", "dwm.exe", "memory compression", "secure system", "fontdrvhost.exe", "system idle process", "[system process]", "explorer.exe", "dock.exe", "eterdesk.exe", "audiodg.exe", "sihost.exe", "ctfmon.exe", "msmpeng.exe", "lsaiso.exe", "conhost.exe", "runtimebroker.exe"];

fn vital(e: &str) -> bool {
    e.is_empty() || VITAL.contains(&e)
}

impl Recursos {
    pub fn new(ctx: &Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (t, c) = (tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut s = System::new();
            s.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing()); // cantidad de núcleos, sin contadores PDH
            let mut last = cpu_times();
            loop {
                let now = cpu_times();
                let (idle, all) = (now.0 - last.0, now.1 - last.1);
                let cpu = if all > 0 { 100.0 * (1.0 - idle as f32 / all as f32) } else { 0.0 };
                last = now;
                s.refresh_memory();
                s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory());
                let n = s.cpus().len().max(1) as f32;
                let mut m: HashMap<String, Group> = HashMap::new();
                for (pid, p) in s.processes() {
                    if pid.as_u32() == 0 { continue }
                    let exe = p.name().to_string_lossy().to_lowercase();
                    let g = m.entry(exe.clone()).or_insert(Group { exe, pids: vec![], cpu: 0.0, mem: 0 });
                    g.pids.push(*pid);
                    g.cpu += p.cpu_usage() / n;
                    g.mem += p.memory();
                }
                let s = Sample { cpu, used: s.used_memory(), total: s.total_memory(), groups: m.into_values().collect() };
                if t.send(Msg::Sample(s)).is_err() { return }
                c.request_repaint();
                std::thread::sleep(Duration::from_millis(1500));
            }
        });
        Recursos {
            tab: Tab::Procesos, eco: config::load("eco.json"), s: None, cpu: VecDeque::new(), mem: VecDeque::new(), by_mem: true,
            confirm: None, start: startup::list(), recheck: None, temp: Temp::No, note: None, tx, rx, ctx: ctx.clone(),
        }
    }

    pub fn show(&mut self, ctx: &Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Sample(mut s) => {
                    for (q, v) in [(&mut self.cpu, s.cpu / 100.0), (&mut self.mem, s.used as f32 / s.total.max(1) as f32)] {
                        q.push_back(v);
                        if q.len() > 60 { q.pop_front(); }
                    }
                    let k = self.by_mem;
                    s.groups.sort_by(|a, b| if k { b.mem.cmp(&a.mem) } else { b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)) });
                    self.s = Some(s);
                }
                Msg::Temp(v, b) => self.temp = Temp::Listo(v, b),
                Msg::Cleaned(b, n) => self.temp = Temp::Hecho(b, n),
            }
        }
        if self.recheck.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) {
            self.start = startup::list();
            // el pedido de administrador puede tardar: seguir mirando un rato
            self.recheck = self.recheck.filter(|t| t.elapsed() < Duration::from_secs(40));
        }
        let p = pal(ctx);
        CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 16, top: 8, bottom: 12 })).show(ctx, |ui| {
            let top = Rect::from_min_size(ui.max_rect().min - vec2(16.0, 8.0), vec2(ui.max_rect().width() + 32.0, 44.0));
            ui::drag_zone(ui, top);
            ui.horizontal(|ui| {
                ui.set_height(28.0);
                ui.label(RichText::new("Recursos").font(FontId::new(21.0, FontFamily::Name("title".into()))));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(ui::CTRL_W - 10.0);
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (t, n) in [(Tab::Limpieza, "Limpieza"), (Tab::Inicio, "Inicio de Windows"), (Tab::Procesos, "Procesos")] {
                        let on = self.tab == t;
                        let txt = RichText::new(n).color(if on { p.accent } else { p.text });
                        if ui.add(Button::new(txt).fill(if on { p.hover } else { Color32::TRANSPARENT })).clicked() { self.tab = t }
                    }
                });
            });
            ui::controls(ui, ctx.screen_rect());
            ui.add_space(8.0);
            match self.tab {
                Tab::Procesos => self.procesos(ui, &p),
                Tab::Inicio => self.inicio(ui, &p),
                Tab::Limpieza => self.limpieza(ui, &p),
            }
        });
        self.confirm_window(ctx);
        if let Some((t, at)) = &self.note {
            if at.elapsed().as_secs() < 5 {
                Area::new(Id::new("note")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -20.0)).show(ctx, |ui| { Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| ui.label(t)); });
                ctx.request_repaint_after(Duration::from_millis(500));
            } else { self.note = None }
        }
    }

    fn procesos(&mut self, ui: &mut Ui, p: &Pal) {
        let Some(s) = &self.s else { ui.centered_and_justified(|ui| ui.add(Spinner::new())); return };
        let w = (ui.available_width() - 12.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            graph(ui, p, w, "Procesador", &format!("{:.0} %", s.cpu), "", &self.cpu, p.accent);
            graph(ui, p, w, "Memoria", &format!("{:.0} %", s.used as f32 * 100.0 / s.total.max(1) as f32), &format!("{} de {}", ui::size(s.used), ui::size(s.total)), &self.mem, Color32::from_rgb(48, 180, 110));
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Eco: mientras la app no está en primer plano, Windows la corre con prioridad baja y en modo de eficiencia.").size(12.0).color(p.dim));
        ui.add_space(4.0);
        let groups = s.groups.clone();
        let full = ui.available_width() - 8.0;
        let xs = [full - 330.0, full - 230.0, full - 120.0, full - 46.0];
        let (h, _) = ui.allocate_exact_size(vec2(full, 24.0), Sense::hover());
        let dim = |on: bool| if on { p.text } else { p.dim };
        ui.painter().text(h.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "Aplicación", FontId::proportional(12.0), p.dim);
        for (i, (t, m)) in [("CPU", false), ("Memoria", true)].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(h.left() + xs[i], h.top()), vec2(90.0, 24.0));
            let on = self.by_mem == m;
            ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, format!("{t}{}", if on { format!(" {}", ic::CARET_DOWN) } else { String::new() }), FontId::proportional(12.0), dim(on));
            if ui.interact(r, ui.id().with(("h", i)), Sense::click()).clicked() { self.by_mem = m }
        }
        ui.painter().text(pos2(h.left() + xs[2] + 20.0, h.center().y), Align2::CENTER_CENTER, "Eco", FontId::proportional(12.0), p.dim);
        ui.painter().hline(h.x_range(), h.bottom(), Stroke::new(1.0_f32, p.line));
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, 32.0, groups.len(), |ui, rows| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for g in &groups[rows] {
                let (r, resp) = ui.allocate_exact_size(vec2(full, 32.0), Sense::hover());
                if resp.contains_pointer() { ui.painter().rect_filled(r, 7, p.hover); }
                let name = g.exe.strip_suffix(".exe").unwrap_or(&g.exe);
                let t = if g.pids.len() > 1 { format!("{name}  ({})", g.pids.len()) } else { name.into() };
                let gl = elide(ui, &t, FontId::proportional(13.5), p.text, xs[0] - 10.0, 1, false);
                ui.painter().galley(r.left_center() + vec2(10.0, -gl.size().y / 2.0), gl, p.text);
                for (x, t) in [(xs[0], format!("{:.1} %", g.cpu).replace('.', ",")), (xs[1], ui::size(g.mem))] {
                    ui.painter().text(pos2(r.left() + x + 90.0, r.center().y), Align2::RIGHT_CENTER, t, FontId::proportional(13.0), p.text);
                }
                if vital(&g.exe) {
                    ui.painter().text(pos2(r.left() + xs[2] + 20.0, r.center().y), Align2::LEFT_CENTER, "Sistema", FontId::proportional(12.0), p.dim);
                    continue;
                }
                let mut on = self.eco.apps.contains(&g.exe);
                let tr = Rect::from_center_size(pos2(r.left() + xs[2] + 20.0, r.center().y), vec2(34.0, 20.0));
                if ui::toggle(ui, tr, &mut on, &format!("Eco para {name}")) {
                    if on { self.eco.apps.push(g.exe.clone()) } else { self.eco.apps.retain(|a| *a != g.exe) }
                    config::save("eco.json", &self.eco);
                    match shell::dock_window() {
                        Some(h) => unsafe { let _ = PostMessageW(Some(h), MSG_RELOAD, WPARAM(0), LPARAM(0)); },
                        None => self.note = Some(("El modo eco lo aplica el dock, y ahora no está abierto. Abrilo para que tenga efecto.".into(), Instant::now())),
                    }
                }
                let xr = Rect::from_center_size(pos2(r.left() + xs[3] + 20.0, r.center().y), vec2(28.0, 26.0));
                let x = ui.interact(xr, ui.id().with(("x", &g.exe)), Sense::click()).on_hover_text("Cerrar");
                x.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Cerrar {name}")));
                ui.painter().text(xr.center(), Align2::CENTER_CENTER, ic::X, FontId::proportional(14.0), if x.hovered() { Color32::from_rgb(232, 72, 66) } else { p.dim });
                if x.clicked() { self.confirm = Some((g.clone(), false)) }
            }
        });
    }

    fn confirm_window(&mut self, ctx: &Context) {
        let Some((g, asked)) = self.confirm.clone() else { return };
        let r = Modal::new(Id::new("cerrar")).frame(Frame::popup(&ctx.style()).inner_margin(18).corner_radius(12)).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(bold(format!("¿Cerrar {}?", g.exe), 16.0));
            ui.add_space(4.0);
            ui.label(if asked { "Le pedí que se cierre. Si sigue abierta, podés forzarla: se pierde lo que no esté guardado." } else { "Primero le pide que se cierre, así puede avisarte si tenés algo sin guardar." });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if !asked && ui.button("Cerrar").clicked() {
                    let had = close_windows(&g.pids);
                    self.confirm = Some((g.clone(), true));
                    if !had { self.note = Some(("No tiene ventanas abiertas: solo se puede forzar.".into(), Instant::now())) }
                }
                if ui.button(RichText::new("Forzar cierre").color(Color32::from_rgb(232, 72, 66))).clicked() {
                    let s = System::new_with_specifics(sysinfo::RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()));
                    // volver a comparar el nombre: un pid se puede haber reciclado
                    let bad = g.pids.iter().filter_map(|x| s.process(*x)).filter(|x| x.name().to_string_lossy().to_lowercase() == g.exe).filter(|x| !x.kill()).count();
                    if bad > 0 { self.note = Some(("Windows no permitió cerrar alguno de sus procesos (corre como administrador).".into(), Instant::now())) }
                    self.confirm = None;
                }
                if ui.button("Volver").clicked() { self.confirm = None }
            });
        });
        if r.should_close() { self.confirm = None }
    }

    fn inicio(&mut self, ui: &mut Ui, p: &Pal) {
        ui.label(RichText::new("Lo que se abre solo al prender la PC. Desactivar no desinstala nada y se puede volver atrás.").color(p.dim));
        ui.add_space(8.0);
        if self.start.is_empty() { ui.label("No hay programas que arranquen con Windows."); }
        let mut change = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (n, i) in self.start.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 46.0), Sense::hover());
                if resp.contains_pointer() { ui.painter().rect_filled(r, 7, p.hover); }
                let col = if i.enabled { p.text } else { p.dim };
                let name = i.name.strip_suffix(".lnk").unwrap_or(&i.name);
                let g = elide(ui, name, FontId::proportional(14.0), col, r.width() - 190.0, 1, false);
                ui.painter().galley(r.min + vec2(10.0, 5.0), g, col);
                let g = elide(ui, &i.command, FontId::proportional(11.5), p.dim, r.width() - 190.0, 1, false);
                ui.painter().galley(r.min + vec2(10.0, 25.0), g, p.dim);
                if i.machine { ui.painter().text(r.right_center() - vec2(60.0, 0.0), Align2::RIGHT_CENTER, "pide permiso", FontId::proportional(11.5), p.dim); }
                let mut on = i.enabled;
                if ui::toggle(ui, Rect::from_center_size(r.right_center() - vec2(28.0, 0.0), vec2(34.0, 20.0)), &mut on, &format!("{name}, arrancar con Windows ({n})")) { change = Some((n, on)) }
            }
        });
        if let Some((n, on)) = change {
            let i = self.start[n].clone();
            if i.machine {
                // cambio para todos los usuarios: Windows pide confirmación de administrador
                let me = std::env::current_exe().map(|e| e.display().to_string()).unwrap_or_default();
                if let Err(e) = shell::launch(&me, &format!("--inicio-maquina {} {} \"{}\"", i.kind, on as u8, i.name), "runas", None) { self.note = Some((e, Instant::now())) }
                self.recheck = Some(Instant::now());
            } else {
                if let Err(e) = startup::set_enabled(false, i.kind, &i.name, on) { self.note = Some((e.to_string(), Instant::now())) }
                self.start = startup::list();
            }
        }
    }

    fn limpieza(&mut self, ui: &mut Ui, p: &Pal) {
        ui.add_space(4.0);
        ui.label(bold("Archivos temporales", 16.0));
        ui.label(RichText::new("Busca en tu carpeta temporal archivos sin cambios hace más de 7 días. Lo que esté en uso no se toca.").color(p.dim));
        ui.add_space(10.0);
        let mut next = None;
        match &self.temp {
            Temp::No => if ui.button("Buscar").clicked() { next = Some(Temp::Midiendo); let (t, c) = (self.tx.clone(), self.ctx.clone()); std::thread::spawn(move || { let (v, b) = temp_scan(&std::env::temp_dir(), 7); let _ = t.send(Msg::Temp(v, b)); c.request_repaint() }); },
            Temp::Midiendo => { ui.horizontal(|ui| { ui.add(Spinner::new()); ui.label("Buscando…") }); }
            Temp::Limpiando => { ui.horizontal(|ui| { ui.add(Spinner::new()); ui.label("Borrando…") }); }
            Temp::Listo(v, b) if v.is_empty() => { let _ = b; ui.label("No hay nada viejo para borrar."); }
            Temp::Listo(v, b) => {
                ui.label(format!("{} archivos, {}. Se borran definitivamente, sin pasar por la papelera.", v.len(), ui::size(*b)));
                ui.add_space(6.0);
                if ui.button(format!("Borrar {}", ui::size(*b))).clicked() {
                    let (v, t, c) = (v.clone(), self.tx.clone(), self.ctx.clone());
                    std::thread::spawn(move || { let (b, n) = temp_clean(&v); let _ = t.send(Msg::Cleaned(b, n)); c.request_repaint() });
                    next = Some(Temp::Limpiando);
                }
            }
            Temp::Hecho(b, skipped) => {
                ui.label(format!("Listo: se liberaron {}.", ui::size(*b)));
                if *skipped > 0 { ui.label(RichText::new(format!("{skipped} archivos estaban en uso y quedaron.")).color(p.dim)); }
                if ui.button("Buscar de nuevo").clicked() { next = Some(Temp::No) }
            }
        }
        if let Some(n) = next { self.temp = n }
        ui.add_space(26.0);
        ui.label(bold("Herramientas de Windows", 16.0));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (t, u) in [("Almacenamiento", "ms-settings:storagesense"), ("Apps instaladas", "ms-settings:appsfeatures"), ("Energía", "ms-settings:powersleep")] {
                if ui.button(t).clicked() { if let Err(e) = shell::launch(u, "", "", None) { self.note = Some((e, Instant::now())) } }
            }
        });
        ui.add_space(26.0);
        ui.label(bold("¿Y “liberar RAM”?", 16.0));
        ui.label(RichText::new("No está a propósito. Vaciar la memoria a la fuerza baja el número pero obliga a releer todo del disco, así que la PC queda más lenta. Lo que sí sirve: cerrar lo que no usás, activar Eco y sacar programas del inicio.").color(p.dim));
    }
}

/// (ocioso, total) acumulados desde que arrancó la PC.
pub fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    let f = |t: &FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    unsafe { let _ = windows::Win32::System::Threading::GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)); }
    (f(&i), f(&k) + f(&u)) // el tiempo de kernel ya incluye el ocioso
}

/// Archivos viejos bajo `root`, sin seguir enlaces (una junction podría apuntar a tus documentos).
fn temp_scan(root: &Path, days: u64) -> (Vec<PathBuf>, u64) {
    use std::os::windows::fs::MetadataExt;
    let limit = SystemTime::now() - Duration::from_secs(days * 86400);
    let (mut v, mut b, mut st) = (vec![], 0, vec![root.to_path_buf()]);
    while let Some(d) = st.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.file_attributes() & 0x400 != 0 { continue }
            if m.is_dir() { st.push(e.path()) }
            else if m.modified().is_ok_and(|t| t < limit) && m.created().map_or(true, |t| t < limit) { b += m.len(); v.push(e.path()) }
        }
    }
    (v, b)
}

fn temp_clean(v: &[PathBuf]) -> (u64, usize) {
    let (mut b, mut skip) = (0, 0);
    for f in v {
        let n = std::fs::metadata(f).map_or(0, |m| m.len());
        if std::fs::remove_file(f).is_ok() { b += n } else { skip += 1 }
    }
    (b, skip)
}

fn close_windows(pids: &[Pid]) -> bool {
    struct D<'a>(&'a [Pid], bool);
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> windows::core::BOOL {
        let d = &mut *(l.0 as *mut D);
        let mut p = 0;
        GetWindowThreadProcessId(h, Some(&mut p));
        if d.0.iter().any(|x| x.as_u32() == p) && IsWindowVisible(h).as_bool() {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            d.1 = true;
        }
        true.into()
    }
    let mut d = D(pids, false);
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(&mut d as *mut _ as isize)); }
    d.1
}

fn graph(ui: &mut Ui, p: &Pal, w: f32, name: &str, big: &str, sub: &str, q: &VecDeque<f32>, col: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 112.0), Sense::hover());
    let pt = ui.painter();
    pt.rect_filled(r, 10, p.card);
    pt.text(r.min + vec2(14.0, 10.0), Align2::LEFT_TOP, name, FontId::proportional(12.5), p.dim);
    pt.text(r.min + vec2(14.0, 27.0), Align2::LEFT_TOP, big, FontId::new(24.0, FontFamily::Name("bold".into())), p.text);
    pt.text(r.right_top() + vec2(-14.0, 12.0), Align2::RIGHT_TOP, sub, FontId::proportional(12.5), p.dim);
    let a = Rect::from_min_max(pos2(r.left() + 14.0, r.top() + 64.0), r.max - vec2(14.0, 12.0));
    let pts: Vec<Pos2> = q.iter().enumerate().map(|(i, v)| pos2(a.right() - (q.len() - 1 - i) as f32 * a.width() / 59.0, a.bottom() - v.clamp(0.0, 1.0) * a.height())).collect();
    pt.hline(a.x_range(), a.bottom(), Stroke::new(1.0_f32, p.line));
    pt.add(Shape::line(pts, Stroke::new(1.8_f32, col)));
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn temp_solo_borra_lo_viejo() {
        let d = std::env::temp_dir().join("eterdesk-test-temp");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/nuevo.txt"), "x").unwrap();
        assert!(temp_scan(&d, 7).0.is_empty());
        std::thread::sleep(Duration::from_millis(50));
        let (v, b) = temp_scan(&d, 0);
        assert_eq!((v.len(), b), (1, 1));
        assert_eq!(temp_clean(&v), (1, 0));
        let _ = std::fs::remove_dir_all(&d);
    }
}
