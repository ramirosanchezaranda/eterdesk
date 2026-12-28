//! Panel del dock: sonido, red, Bluetooth, batería y notificaciones, sin pasar por la barra de Windows.
use crate::icons::Icons;
use crate::ui::{self, bold, Pal};
use eframe::egui::*;
use egui_phosphor::regular as ic;
use eterdesk::avisos::{self, Aviso};
use eterdesk::estado::{self, Estado};
use eterdesk::icono::Estilo;
use eterdesk::red::{self, Placa, Wifi};
use eterdesk::shell;
use eterdesk::sonido::{self, Programa, Salida};
use std::sync::mpsc;
use std::time::{Duration, Instant};

type Red = (Vec<Placa>, Option<Vec<Wifi>>, Vec<(bool, bool)>);
enum Msg { Red(Red), Avisos(Result<Vec<Aviso>, String>), Nota(&'static str) }
enum Orden { Conectar(String), Desconectar, Radio(bool, bool), Quitar(Option<u32>), Releer }

pub struct Centro {
    avisos: bool,
    est: Estado,
    vol: Option<(f32, bool)>,
    salidas: Vec<Salida>,
    progs: Vec<Programa>,
    red: Option<Red>,
    lista: Option<Result<Vec<Aviso>, String>>,
    nota: Option<(String, Instant)>,
    leido: Option<Instant>,
    foco: bool,
    nace: Instant,
    icons: Icons,
    rx: mpsc::Receiver<Msg>,
    tx: mpsc::Sender<Orden>,
}

/// Arriba del dock y a la altura del botón que lo abrió. Las coordenadas llegan en píxeles.
pub fn options(args: &[String]) -> ViewportBuilder {
    use windows::Win32::UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*};
    let n = |i: usize| args.get(i).and_then(|v| v.parse::<f32>().ok());
    let (k, sw, sh) = unsafe { (GetDpiForSystem().max(96) as f32 / 96.0, GetSystemMetrics(SM_CXSCREEN) as f32, GetSystemMetrics(SM_CYSCREEN) as f32) };
    let (cx, bottom) = (n(2).unwrap_or(sw) / k, n(3).unwrap_or(sh - 90.0 * k) / k);
    let z = vec2(376.0, 580.0f32.min(bottom - 16.0).max(320.0));
    let at = pos2((cx - z.x / 2.0).clamp(10.0, (sw / k - z.x - 10.0).max(10.0)), (bottom - z.y).max(8.0));
    ViewportBuilder::default().with_title(eterdesk::CENTRO_TITLE).with_decorations(false).with_resizable(false).with_taskbar(false).with_always_on_top().with_inner_size(z).with_position(at)
}

fn proceso(pid: u32) -> Option<(String, String)> {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::*};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        let p = String::from_utf16_lossy(&b[..n as usize]);
        let s = std::path::Path::new(&p).file_stem()?.to_string_lossy().into_owned();
        Some((s[..1].to_uppercase() + &s[1..], p))
    }
}

impl Centro {
    pub fn new(ctx: &Context, avisos: bool) -> Self {
        let ((tx, orx), (otx, rx)) = (mpsc::channel::<Orden>(), mpsc::channel());
        let c = ctx.clone();
        // la red, el Bluetooth y las notificaciones pueden tardar: van en su propio hilo
        std::thread::spawn(move || {
            shell::com_init();
            red::buscar();
            let mut pedir = true;
            let mut n = 0u32;
            loop {
                let _ = otx.send(Msg::Avisos(datos_avisos(pedir)));
                pedir = false;
                c.request_repaint();
                if n % 2 == 0 { let _ = otx.send(Msg::Red(datos_red())); c.request_repaint() }
                n += 1;
                let mut o = orx.recv_timeout(Duration::from_secs(2));
                loop {
                    let fail = match o {
                        Ok(Orden::Conectar(p)) => (!red::conectar(&p)).then_some("No se pudo conectar a esa red."),
                        Ok(Orden::Desconectar) => { red::desconectar(); None }
                        Ok(Orden::Radio(b, on)) => (!red::prender(b, on)).then_some("Windows no dejó cambiarlo."),
                        Ok(Orden::Quitar(id)) => { avisos::quitar(id); None }
                        Ok(Orden::Releer) => None,
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(_) => return,
                    };
                    if let Some(t) = fail { let _ = otx.send(Msg::Nota(t)); }
                    n = 0;
                    match orx.try_recv() { Ok(x) => o = Ok(x), Err(_) => break }
                }
            }
        });
        Centro { avisos, est: Estado::default(), vol: None, salidas: vec![], progs: vec![], red: None, lista: None, nota: None, leido: None, foco: false, nace: Instant::now(), icons: Icons::new(ctx), rx, tx }
    }

    pub fn show(&mut self, ctx: &Context) {
        let focused = ctx.input(|i| i.focused);
        self.foco |= focused;
        if (self.foco && !focused) || ctx.input(|i| i.key_pressed(Key::Escape)) { return ctx.send_viewport_cmd(ViewportCommand::Close) }
        self.icons.poll(ctx);
        while let Ok(m) = self.rx.try_recv() {
            match m { Msg::Red(r) => self.red = Some(r), Msg::Avisos(a) => self.lista = Some(a), Msg::Nota(t) => self.nota = Some((t.into(), Instant::now())) }
        }
        if self.leido.is_none_or(|t| t.elapsed().as_millis() > 1000) && !ctx.input(|i| i.pointer.primary_down()) {
            self.leido = Some(Instant::now());
            self.est = estado::leer();
            self.vol = sonido::volumen();
            self.salidas = sonido::salidas();
            self.progs = sonido::programas(proceso);
            #[cfg(feature = "demo")] self.demo();
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        let p = ui::pal(ctx);
        CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin::same(14))).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 9.0);
            // sube desde el dock
            let v = ui::curva(self.nace, 0.0, 0.42);
            ui.ctx().set_transform_layer(ui.layer_id(), emath::TSTransform::from_translation(vec2(0.0, 46.0 * (1.0 - v))));
            if v != 1.0 { ui.ctx().request_repaint() }
            let n = match &self.lista { Some(Ok(v)) => v.len(), _ => 0 };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let w = ui.available_width() / 2.0;
                for (k, t) in [(false, "Controles".to_string()), (true, if n > 0 { format!("Notificaciones · {n}") } else { "Notificaciones".into() })] {
                    let (r, q) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                    q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &t));
                    let on = self.avisos == k;
                    if on { ui.painter().rect_filled(r, 17, p.accent) } else { ui.painter().rect_filled(r, 17, if q.hovered() { p.hover } else { Color32::TRANSPARENT }) };
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, &t, FontId::new(13.5, FontFamily::Name("medium".into())), if on { ui::on(p.accent) } else { p.text });
                    if q.clicked() { self.avisos = k }
                }
            });
            if let Some((t, _)) = self.nota.as_ref().filter(|n| n.1.elapsed().as_secs() < 5) { ui.label(RichText::new(t).color(p.dim)); }
            let (x, o) = ui::entrada(ui, "centro", self.avisos as u64);
            ui.multiply_opacity(o);
            let dir = if self.avisos { 34.0 } else { -34.0 };
            let r = ui.available_rect_before_wrap().translate(vec2(dir * x, 0.0));
            ScrollArea::vertical().auto_shrink(false).show(&mut ui.new_child(UiBuilder::new().max_rect(r)), |ui| if self.avisos { self.ver_avisos(ui, &p) } else { self.controles(ui, &p) });
        });
    }

    fn controles(&mut self, ui: &mut Ui, p: &Pal) {
        // interruptores
        if let Some((_, _, radios)) = self.red.as_mut().filter(|r| !r.2.is_empty()) {
            card(ui, p, |ui| ui.horizontal(|ui| {
                let w = ui.available_width() / radios.len() as f32 - 4.0;
                for (b, on) in radios.iter_mut() {
                    let name = if *b { "Bluetooth" } else { "Wi-Fi" };
                    let (r, q) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
                    q.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, name));
                    let c = r.left_center() + vec2(20.0, 0.0);
                    ui.painter().circle_filled(c, 18.0, if *on { p.accent } else { p.hover });
                    ui.painter().text(c, Align2::CENTER_CENTER, match (*b, *on) { (true, true) => ic::BLUETOOTH, (true, false) => ic::BLUETOOTH_SLASH, (false, true) => ic::WIFI_HIGH, _ => ic::WIFI_SLASH }, FontId::proportional(18.0), if *on { ui::on(p.accent) } else { p.text });
                    ui.painter().text(c + vec2(27.0, -8.0), Align2::LEFT_CENTER, name, FontId::new(13.5, FontFamily::Name("medium".into())), p.text);
                    ui.painter().text(c + vec2(27.0, 9.0), Align2::LEFT_CENTER, if *on { "Activado" } else { "Desactivado" }, FontId::proportional(12.0), p.dim);
                    if q.clicked() { *on ^= true; let _ = self.tx.send(Orden::Radio(*b, *on)); }
                }
            }));
        }
        // sonido
        card(ui, p, |ui| {
            ui.horizontal(|ui| { ui.label(bold("Sonido", 14.0)); right(ui, |ui| if ui::icon_btn(ui, ic::GEAR_SIX, "Configuración de sonido", false, true).clicked() { abrir("ms-settings:sound") }) });
            let Some((v, m)) = &mut self.vol else { ui.label(RichText::new("No hay una salida de audio activa.").color(p.dim)); return };
            ui.horizontal(|ui| {
                if ui::icon_btn(ui, if *m || *v == 0.0 { ic::SPEAKER_X } else if *v < 0.45 { ic::SPEAKER_LOW } else { ic::SPEAKER_HIGH }, if *m { "Activar el sonido" } else { "Silenciar" }, false, true).clicked() { *m ^= true; sonido::fijar(*v, *m) }
                if barra(ui, p, v, 24.0, "Volumen") { *m = false; sonido::fijar(*v, false) }
                ui.label(RichText::new(format!("{:.0}", *v * 100.0)).size(13.0));
            });
            if self.salidas.len() > 1 {
                ui.add_space(2.0);
                let mut go = None;
                for s in &self.salidas {
                    if fila(ui, p, if s.actual { ic::CHECK_CIRCLE } else { ic::SPEAKER_HIFI }, &s.nombre, "", s.actual).clicked() && !s.actual { go = Some(s.id.clone()) }
                }
                if let Some(id) = go { if sonido::elegir(&id) { self.leido = None } else { self.nota = Some(("Windows no dejó cambiar la salida.".into(), Instant::now())) } }
            } else if let Some(s) = self.salidas.first() { ui.label(RichText::new(&s.nombre).size(12.0).color(p.dim)); }
            if !self.progs.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new("Por programa").size(12.0).color(p.dim));
                for a in &mut self.progs {
                    ui.horizontal(|ui| {
                        let (r, q) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        if let Some(t) = self.icons.app(&a.exe, &a.exe, Estilo::Placa) { ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if a.mudo { Color32::from_white_alpha(90) } else { Color32::WHITE }); }
                        if q.on_hover_text(format!("{}: {}", a.nombre, if a.mudo { "activar" } else { "silenciar" })).clicked() { let m = !a.mudo; a.mudo(m) }
                        let mut v = a.volumen;
                        if barra(ui, p, &mut v, 14.0, &a.nombre) { a.volumen(v); if a.mudo { a.mudo(false) } }
                        ui.label(RichText::new(format!("{:.0}", v * 100.0)).size(12.0).color(p.dim));
                    });
                }
            }
        });
        // red
        card(ui, p, |ui| {
            ui.horizontal(|ui| { ui.label(bold("Red", 14.0)); right(ui, |ui| if ui::icon_btn(ui, ic::GEAR_SIX, "Configuración de red", false, true).clicked() { abrir("ms-settings:network") }) });
            let Some((placas, wifi, _)) = &self.red else { ui.add(Spinner::new().size(16.0)); return };
            if placas.is_empty() { ui.label(RichText::new("Sin conexión a internet.").color(p.dim)); }
            for a in placas {
                let mut t = format!("Conectada · {}", a.ip);
                if a.mbps > 0 { t += &if a.mbps >= 1000 { format!(" · {} Gbps", (a.mbps as f32 / 1000.0).to_string().replace('.', ",")) } else { format!(" · {} Mbps", a.mbps) } }
                if fila(ui, p, if a.wifi { ic::WIFI_HIGH } else { ic::NETWORK }, &a.nombre, &t, true).on_hover_text(&a.detalle).clicked() { abrir(if a.wifi { "ms-settings:network-wifi" } else { "ms-settings:network-ethernet" }) }
            }
            if let Some(v) = wifi {
                for w in v.iter().take(7) {
                    let sub = if w.conectada { "Conectada. Clic para desconectar" } else if !w.perfil.is_empty() { "Guardada" } else if w.segura { "Con contraseña" } else { "Abierta" };
                    if fila(ui, p, if w.senal > 66 { ic::WIFI_HIGH } else if w.senal > 33 { ic::WIFI_MEDIUM } else { ic::WIFI_LOW }, &w.nombre, sub, w.conectada).clicked() {
                        if w.conectada { let _ = self.tx.send(Orden::Desconectar); } else if !w.perfil.is_empty() { let _ = self.tx.send(Orden::Conectar(w.perfil.clone())); self.nota = Some((format!("Conectando a {}…", w.nombre), Instant::now())) } else { abrir("ms-settings:network-wifi") }
                    }
                }
            }
        });
        if let Some((b, c)) = self.est.bateria {
            card(ui, p, |ui| { if fila(ui, p, if c { ic::BATTERY_CHARGING } else if b < 25 { ic::BATTERY_LOW } else { ic::BATTERY_HIGH }, &format!("Batería: {b} %"), if c { "Cargando" } else { "Usando la batería" }, false).clicked() { abrir("ms-settings:batterysaver") } });
        }
    }

    fn ver_avisos(&mut self, ui: &mut Ui, p: &Pal) {
        match &mut self.lista {
            None => { ui.add_space(20.0); ui.vertical_centered(|ui| ui.add(Spinner::new().size(18.0))); }
            Some(Err(e)) => card(ui, p, |ui| {
                ui.label(bold("Windows no deja leer las notificaciones", 14.0));
                ui.label(RichText::new(if e == "permiso" { "En la página que se abre, permití el acceso a las notificaciones para las apps de escritorio. No salen de tu PC.".to_string() } else { if e.is_empty() { "Es posible que esta versión de Windows no lo permita.".into() } else { format!("Respondió: {e}") } }).color(p.dim));
                ui.horizontal(|ui| {
                    if ui.button("Dar permiso").clicked() { abrir("ms-settings:privacy-notifications") }
                    if ui.button("Probar de nuevo").clicked() { let _ = self.tx.send(Orden::Releer); }
                });
            }),
            Some(Ok(v)) if v.is_empty() => { ui.add_space(60.0); ui.vertical_centered(|ui| { ui.label(RichText::new(ic::BELL).size(30.0).color(p.dim)); ui.label(RichText::new("No hay notificaciones nuevas").color(p.dim)) }); }
            Some(Ok(v)) => {
                let mut del = None;
                for (i, a) in v.iter().enumerate() {
                    let q = Frame::new().fill(p.card).corner_radius(16).inner_margin(Margin::symmetric(13, 11)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal(|ui| {
                            let id = format!("shell:AppsFolder\\{}", a.aumid);
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                            match self.icons.app(&id, &id, Estilo::Placa).filter(|_| !a.aumid.is_empty()) { Some(t) => { ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); } None => { ui.painter().text(r.center(), Align2::CENTER_CENTER, ic::BELL, FontId::proportional(15.0), p.dim); } }
                            ui.label(RichText::new(&a.app).size(12.0).color(p.dim));
                            right(ui, |ui| {
                                if ui::icon_btn(ui, ic::X, "Borrar", false, true).clicked() { del = Some(i) }
                                let d = crate::ops::date(a.cuando as u64);
                                let hoy = d.starts_with(&crate::ops::date(ahora()).chars().take(10).collect::<String>());
                                ui.label(RichText::new(if hoy { d.chars().skip(11).collect::<String>() } else { d.chars().take(5).collect() }).size(12.0).color(p.dim));
                            });
                        });
                        if !a.titulo.is_empty() { ui.add(Label::new(RichText::new(&a.titulo).font(FontId::new(13.5, FontFamily::Name("medium".into())))).wrap()); }
                        if !a.texto.is_empty() { let g = ui::elide(ui, &a.texto, FontId::proportional(13.0), p.text, ui.available_width(), 4, false); ui.label(g); }
                    }).response;
                    let head = Rect::from_min_max(q.rect.min + vec2(0.0, 34.0), q.rect.max);
                    let b = ui.interact(head, Id::new(("aviso", a.id)), Sense::click());
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &a.titulo));
                    if b.hovered() { ui.painter().rect_stroke(q.rect, 16, Stroke::new(1.5_f32, p.accent), StrokeKind::Inside); }
                    if b.clicked() && !a.aumid.is_empty() { abrir(&format!("shell:AppsFolder\\{}", a.aumid)); del = Some(i) }
                }
                ui.vertical_centered(|ui| if ui.button("Borrar todas").clicked() { del = Some(usize::MAX) });
                match del { Some(usize::MAX) => { v.clear(); let _ = self.tx.send(Orden::Quitar(None)); } Some(i) => { let a = v.remove(i); let _ = self.tx.send(Orden::Quitar(Some(a.id))); } None => {} }
            }
        }
    }

    #[cfg(feature = "demo")]
    fn demo(&mut self) {
        self.vol = Some((0.62, false));
        self.salidas = ["Parlantes (Realtek Audio)", "Auriculares (USB)"].iter().enumerate().map(|(i, n)| Salida { id: i.to_string(), nombre: n.to_string(), actual: i == 0 }).collect();
        self.red = Some((vec![Placa { nombre: "Ethernet".into(), detalle: "Realtek".into(), ip: "192.168.0.14".into(), wifi: false, mbps: 1000 }], None, vec![(true, true)]));
        let a = |id, app: &str, t: &str, x: &str| Aviso { id, app: app.into(), aumid: String::new(), titulo: t.into(), texto: x.into(), cuando: ahora() as i64 };
        if self.lista.as_ref().is_none_or(|l| l.is_err()) { self.lista = Some(Ok(vec![a(1, "Correo", "Reunión del lunes", "Te confirmo que pasamos la reunión a las 11. Avisame si te queda bien."), a(2, "Calendario", "Parcial de Matemática", "Mañana, 18:00")])) }
    }
}

#[cfg(not(feature = "demo"))]
fn datos_red() -> Red { (red::placas(), red::redes(), red::radios()) }
#[cfg(feature = "demo")]
fn datos_red() -> Red { let _ = (red::placas(), red::redes(), red::radios()); std::thread::sleep(Duration::from_secs(9999)); (vec![], None, vec![]) }
fn datos_avisos(pedir: bool) -> Result<Vec<Aviso>, String> { avisos::leer(pedir) }

fn ahora() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| (d.as_secs() + 11_644_473_600) * 10_000_000).unwrap_or(0) }
fn abrir(t: &str) { let t = t.to_string(); std::thread::spawn(move || { shell::com_init(); let _ = shell::launch(&t, "", "", None); }); }
fn right(ui: &mut Ui, f: impl FnOnce(&mut Ui)) { ui.with_layout(Layout::right_to_left(Align::Center), f); }

fn card<R>(ui: &mut Ui, p: &Pal, f: impl FnOnce(&mut Ui) -> R) {
    Frame::new().fill(p.card).corner_radius(18).inner_margin(Margin::same(13)).show(ui, |ui| { ui.set_width(ui.available_width()); ui.spacing_mut().item_spacing.y = 6.0; f(ui); });
}

fn fila(ui: &mut Ui, p: &Pal, icon: &str, t: &str, sub: &str, on: bool) -> Response {
    let (r, q) = ui.allocate_exact_size(vec2(ui.available_width(), if sub.is_empty() { 32.0 } else { 42.0 }), Sense::click());
    q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t));
    if q.hovered() { ui.painter().rect_filled(r.expand2(vec2(6.0, 0.0)), 10, p.hover); }
    ui.painter().text(r.left_center() + vec2(12.0, 0.0), Align2::CENTER_CENTER, icon, FontId::proportional(19.0), if on { p.accent } else { p.dim });
    let w = r.width() - 34.0;
    let g = ui::elide(ui, t, FontId::new(13.5, FontFamily::Name("medium".into())), p.text, w, 1, false);
    let y = if sub.is_empty() { r.center().y - g.size().y / 2.0 } else { r.top() + 4.0 };
    ui.painter().galley(pos2(r.left() + 32.0, y), g, p.text);
    if !sub.is_empty() { let g = ui::elide(ui, sub, FontId::proportional(12.0), p.dim, w, 1, false); ui.painter().galley(pos2(r.left() + 32.0, r.top() + 22.0), g, p.dim); }
    q
}

/// Barra ancha que se llena, para arrastrar o usar con la rueda.
fn barra(ui: &mut Ui, p: &Pal, v: &mut f32, h: f32, name: &str) -> bool {
    let (r, q) = ui.allocate_exact_size(vec2(ui.available_width() - 34.0, h.max(22.0)), Sense::click_and_drag());
    q.widget_info(|| WidgetInfo::slider(true, *v as f64 * 100.0, name));
    let b = Rect::from_center_size(r.center(), vec2(r.width(), h));
    let old = *v;
    if let Some(m) = q.interact_pointer_pos() { *v = ((m.x - b.left() - h / 2.0) / (b.width() - h)).clamp(0.0, 1.0) }
    if q.hovered() { let d = ui.input(|i| i.raw_scroll_delta.y); if d != 0.0 { *v = (*v + d.signum() * 0.04).clamp(0.0, 1.0); ui.input_mut(|i| { i.raw_scroll_delta = Vec2::ZERO; i.smooth_scroll_delta = Vec2::ZERO }) } }
    ui.painter().rect_filled(b, (h / 2.0) as u8, p.hover);
    let x = b.left() + h + (b.width() - h) * *v;
    ui.painter().rect_filled(Rect::from_min_max(b.min, pos2(x, b.bottom())), (h / 2.0) as u8, p.accent);
    ui.painter().circle_filled(pos2(x - h / 2.0, b.center().y), h / 2.0 - 2.0, Color32::WHITE);
    if q.dragged() || q.clicked() { ui.ctx().request_repaint() }
    (*v - old).abs() > 0.0005
}
