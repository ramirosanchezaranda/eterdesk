//! Ajustes: todo lo configurable de eterDesk y lo que Windows permite cambiar de su apariencia.
//! Estructura de Ajustes del Sistema de macOS: barra lateral, grupos de filas, efecto inmediato.
use crate::files::folder;
use crate::ui::{self, bold, pal, rgb, Pal};
use crate::ia::{self, IaCfg, Prov};
use crate::rag::Index;
use crate::{apps, glass, ops, win};
use eframe::egui::*;
use egui_phosphor::regular as ic;
use eterdesk::config::{self, DockCfg, InicioCfg};
use eterdesk::tema::{DockPatch, Rgb, Tema, GLOWS, TEMAS};
use eterdesk::{shell, startup, COPY_SET, MSG_RELOAD};
use std::sync::mpsc;
use std::time::Instant;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Copy, PartialEq)]
enum Sec { Temas, Colores, Inicio, Dock, Ia, Fondo, Windows, Teclado, Acerca }

const SECS: [(Sec, &str, &str); 9] = [
    (Sec::Temas, ic::SWATCHES, "Temas"), (Sec::Colores, ic::PALETTE, "Colores y letra"), (Sec::Inicio, ic::SQUARES_FOUR, "Inicio"), (Sec::Dock, ic::ROWS, "Dock"), (Sec::Ia, ic::SPARKLE, "IA y archivos"),
    (Sec::Fondo, ic::IMAGE, "Fondo de pantalla"), (Sec::Windows, ic::WINDOWS_LOGO, "Windows"), (Sec::Teclado, ic::KEYBOARD, "Teclado"), (Sec::Acerca, ic::INFO, "Acerca de"),
];

const SWATCH: [Rgb; 12] = [
    [217, 240, 92], [106, 166, 218], [130, 170, 255], [235, 90, 40], [169, 27, 24], [226, 110, 184], [150, 110, 230], [92, 186, 176], [240, 190, 70], [197, 201, 184], [219, 227, 233], [120, 124, 132],
];

pub struct Ajustes {
    sec: Sec,
    t: Tema,
    saved: Tema,
    dirty: Option<Instant>,
    dock: DockCfg,
    autostart: bool,
    hidden: Vec<(String, String)>,
    glows: Vec<TextureHandle>,
    logo: TextureHandle,
    brand: TextureHandle,
    wall: Option<TextureHandle>,
    wall_stamp: Option<(std::path::PathBuf, std::time::SystemTime)>,
    note: Option<(String, Instant)>,
    ask: Option<Ask>,
    ia: IaCfg,
    key: String,
    models: Vec<String>,
    prog: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    stats: Option<(usize, bool, bool, u64)>,
    permiso: std::sync::Arc<std::sync::Mutex<Option<Result<(), String>>>>,
    mtx: mpsc::Sender<Net>,
    mrx: mpsc::Receiver<Net>,
    tx: mpsc::Sender<Result<Option<String>, String>>,
    rx: mpsc::Receiver<Result<Option<String>, String>>,
}

enum Net {
    Models(Result<Vec<String>, String>),
    Test(Result<String, String>),
    Folder(std::path::PathBuf),
    Index(Result<(), String>),
}

#[derive(Clone, Copy, PartialEq)]
enum Ask { Explorer, Windows, Orden }

fn png(ctx: &Context, name: &str, b: &[u8]) -> TextureHandle {
    let i = image::load_from_memory(b).expect("imagen incluida").to_rgba8();
    ctx.load_texture(name, ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), TextureOptions::LINEAR)
}

impl Ajustes {
    pub fn new(ctx: &Context, ia: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let (mtx, mrx) = mpsc::channel();
        let glows = GLOWS.iter().map(|g| {
            let i = glass::own_wall(240, 150, g);
            ctx.load_texture(g.name, ColorImage::from_rgb([240, 150], i.as_raw()), TextureOptions::LINEAR)
        }).collect();
        let t = Tema::load();
        Ajustes {
            sec: if ia { Sec::Ia } else { Sec::Temas }, saved: t.clone(), t, dirty: None, dock: config::load("dock.json"), autostart: startup::autostart(), hidden: hidden(), glows,
            logo: png(ctx, "logo", include_bytes!("../../../res/logo.png")), brand: png(ctx, "marca", include_bytes!("../../../res/marca.png")),
            wall: None, wall_stamp: None, note: None, ask: None, tx, rx,
            ia: IaCfg::load(), key: String::new(), models: vec![], prog: Default::default(), cancel: Default::default(), stats: stats(), mtx, mrx, permiso: mirar_permiso(),
        }
    }

    pub fn show(&mut self, ctx: &Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m { Ok(Some(s)) | Err(s) => self.note = Some((s, Instant::now())), Ok(None) => {} }
        }
        let p = pal(ctx);
        SidePanel::left("secciones").exact_width(212.0).resizable(false).show_separator_line(false).frame(Frame::new().fill(p.side).inner_margin(Margin::symmetric(10, 8))).show(ctx, |ui| {
            ui::drag_zone(ui, Rect::from_min_size(ui.max_rect().min - vec2(10.0, 8.0), vec2(212.0, 46.0)));
            ui.horizontal(|ui| { ui.set_height(28.0); ui.add_space(8.0); ui.label(RichText::new("Ajustes").font(FontId::new(19.0, FontFamily::Name("title".into())))) });
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (s, icon, name) in SECS {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                let on = self.sec == s;
                if on { ui.painter().rect_filled(r, 8, p.sel); } else if resp.hovered() { ui.painter().rect_filled(r, 8, p.hover); }
                if resp.has_focus() { ui.painter().rect_stroke(r, 8, Stroke::new(2.0_f32, p.accent), StrokeKind::Inside); }
                ui.painter().text(r.left_center() + vec2(20.0, 0.0), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), if on { p.text } else { p.accent });
                ui.painter().text(r.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(13.5), p.text);
                resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
                if resp.clicked() { self.sec = s; self.hidden = hidden() }
            }
        });
        CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 26, right: 10, top: 8, bottom: 10 })).show(ctx, |ui| {
            ui::drag_zone(ui, Rect::from_min_size(ui.max_rect().min - vec2(26.0, 8.0), vec2(ui.max_rect().width() + 36.0, 50.0)));
            ui::controls(ui, ctx.screen_rect());
            let name = SECS.iter().find(|x| x.0 == self.sec).unwrap().2;
            ui.label(RichText::new(name).font(FontId::new(26.0, FontFamily::Name("title".into()))));
            ui.add_space(10.0);
            let (x, o) = ui::entrada(ui, "seccion", self.sec as u64);
            ui.multiply_opacity(o);
            let r = ui.available_rect_before_wrap().translate(vec2(0.0, 22.0 * x));
            ScrollArea::vertical().id_salt(name).auto_shrink(false).show(&mut ui.new_child(UiBuilder::new().max_rect(r)), |ui| {
                ui.set_width((ui.available_width() - 16.0).min(640.0));
                match self.sec {
                    Sec::Temas => self.temas(ui, &p), Sec::Colores => self.colores(ui, &p), Sec::Inicio => self.inicio(ui, &p), Sec::Dock => self.dock(ui, &p), Sec::Ia => self.ia(ui, &p),
                    Sec::Fondo => self.fondo(ui, &p), Sec::Windows => self.windows(ui, &p), Sec::Teclado => teclado(ui, &p), Sec::Acerca => self.acerca(ui, &p),
                }
                ui.add_space(20.0);
            });
        });
        self.ask_window(ctx, &p);

        // efecto inmediato acá; a disco (y al dock) cuando el valor se queda quieto un instante
        if self.t != self.saved {
            self.saved = self.t.clone();
            ui::apply(ctx, self.t.clone());
            self.dirty = Some(Instant::now());
        }
        if self.dirty.is_some_and(|d| d.elapsed().as_millis() > 180) {
            self.dirty = None;
            self.t.save();
            if let Some(h) = shell::dock_window() { unsafe { let _ = PostMessageW(Some(h), MSG_RELOAD, WPARAM(0), LPARAM(0)); } }
        } else if self.dirty.is_some() { ctx.request_repaint() }

        if let Some((t, at)) = &self.note {
            if at.elapsed().as_secs() < 6 {
                Area::new(Id::new("aviso")).anchor(Align2::CENTER_BOTTOM, vec2(106.0, -22.0)).order(Order::Foreground).show(ctx, |ui| { Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| { ui.set_max_width(420.0); ui.label(t) }); });
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            } else { self.note = None }
        }
    }

    /// Lo pendiente de guardar no se pierde al cerrar la ventana.
    pub fn flush(&mut self) {
        if self.dirty.take().is_some() { self.t.save() }
    }

    fn done(&mut self, r: Result<(), String>) {
        if let Err(e) = r { self.note = Some((e, Instant::now())) }
    }

    // ───── secciones ─────

    fn temas(&mut self, ui: &mut Ui, p: &Pal) {
        help(ui, p, "Un clic cambia resplandor, colores y letra en el Inicio, el dock, el explorador y Recursos.");
        let w = (ui.available_width() - 24.0) / 3.0;
        for row in 0..2 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (name, glow, acc, sec, font) in &TEMAS[row * 3..row * 3 + 3] {
                    let on = self.t.glow == *glow && self.t.accent == *acc && self.t.second == *sec && self.t.title_font == *font;
                    let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.72 + 30.0), Sense::click());
                    resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, *name));
                    let c = Rect::from_min_size(r.min, vec2(w, w * 0.72));
                    let pt = ui.painter().clone();
                    Image::new(&self.glows[*glow]).corner_radius(14).paint_at(ui, c);
                    pt.text(c.left_bottom() + vec2(13.0, -8.0), Align2::LEFT_BOTTOM, "12:30", FontId::new(w * 0.17, FontFamily::Name(if *font == 1 { "formom" } else { "inter" }.into())), Color32::WHITE);
                    pt.circle_filled(c.right_top() + vec2(-18.0, 18.0), 7.0, rgb(*acc));
                    pt.circle_filled(c.right_top() + vec2(-36.0, 18.0), 7.0, rgb(*sec));
                    ring(ui, &resp, c, on, p);
                    pt.text(pos2(c.left() + 4.0, c.bottom() + 9.0), Align2::LEFT_TOP, name, FontId::proportional(13.5), p.text);
                    if resp.clicked() { (self.t.glow, self.t.accent, self.t.second, self.t.title_font) = (*glow, *acc, *sec, *font) }
                }
            });
            ui.add_space(8.0);
        }
        group(ui, p, "Llevarlo también a Windows", |ui| {
            row(ui, p, "Color de énfasis", "Usa el color secundario en botones y selección de Windows", |ui| if ui.button("Aplicar").clicked() {
                let r = win::set_accent(self.t.second);
                self.note = Some((r.err().unwrap_or("Aplicado. Las ventanas abiertas pueden tardar en tomarlo.".into()), Instant::now()));
            });
            row(ui, p, "Fondo de pantalla", "Crea el resplandor de este tema al tamaño de tu pantalla", |ui| if ui.button("Usar de fondo").clicked() { self.make_wall(ui.ctx()) });
        });
    }

    fn colores(&mut self, ui: &mut Ui, p: &Pal) {
        group(ui, p, "", |ui| {
            row(ui, p, "Apariencia", "", |ui| { pick(ui, p, &mut self.t.mode, &[(2, "Oscura"), (1, "Clara"), (0, "Como Windows")]) });
            row(ui, p, "Acento", "Foco del teclado, día de hoy, app activa", |_| {});
            swatches(ui, p, "acento", &mut self.t.accent);
            row(ui, p, "Secundario", "Carpetas, íconos y enlaces", |_| {});
            swatches(ui, p, "secundario", &mut self.t.second);
        });
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            for _ in 0..3 { let (r, _) = ui.allocate_exact_size(vec2(58.0, 54.0), Sense::hover()); folder(ui.painter(), r, 1.0); }
        });
        group(ui, p, "Letra de los títulos", |ui| {
            for (k, name, fam, d) in [(0u8, "Inter Tight", "inter", "Limpia y neutra"), (1, "ZT Formom", "formom", "La serif del logo de eterCore")] {
                let on = self.t.title_font == k;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, name));
                if resp.hovered() { ui.painter().rect_filled(r, 8, p.hover); }
                let g = ui::elide(ui, "Hola, 22:07", FontId::new(30.0, FontFamily::Name(fam.into())), p.text, 200.0, 1, false);
                ui.painter().galley(r.left_center() + vec2(12.0, -g.size().y / 2.0), g, p.text);
                ui.painter().text(r.center() + vec2(-20.0, -9.0), Align2::LEFT_CENTER, name, FontId::proportional(13.5), p.text);
                ui.painter().text(r.center() + vec2(-20.0, 10.0), Align2::LEFT_CENTER, d, FontId::proportional(12.0), p.dim);
                if on { ui.painter().text(r.right_center() - vec2(20.0, 0.0), Align2::CENTER_CENTER, ic::CHECK, FontId::proportional(18.0), p.accent); }
                if resp.has_focus() { ui.painter().rect_stroke(r, 8, Stroke::new(2.0_f32, p.accent), StrokeKind::Inside); }
                if resp.clicked() { self.t.title_font = k }
            }
        });
        group(ui, p, "Íconos de las apps", |ui| {
            row(ui, p, "Estilo", "Todos con la misma forma y el mismo tamaño", |ui| pick(ui, p, &mut self.t.icons, &[(2, "Monocromo"), (1, "Vidrio"), (0, "Placa")]));
            check(ui, p, "Íconos de eterDesk en las apps de Windows", "Bloc de notas, Calculadora, Terminal, Fotos, Correo y otras", &mut self.t.propios);
        });
        group(ui, p, "", |ui| { check(ui, p, "Rebote en las transiciones", "Las carpetas y los menús se pasan apenas y vuelven", &mut self.t.elastica); check(ui, p, "Animaciones de eterDesk", "Abrir y cerrar el Inicio, cambiar de página, mover el foco", &mut self.t.anim); });
    }

    fn inicio(&mut self, ui: &mut Ui, p: &Pal) {
        let t = &mut self.t;
        group(ui, p, "Fondo", |ui| {
            row(ui, p, "Detrás de las apps", "", |ui| { pick(ui, p, &mut t.start_bg, &[(2, "Negro"), (1, "Resplandor"), (0, "Fondo de pantalla")]) });
            if t.start_bg == 0 { slide(ui, p, "Oscurecer el fondo", &mut t.dim, 0.0..=2.0, |v| format!("{:.0} %", v * 50.0)) }
            row(ui, p, "Resplandor", "También se usa en la tarjeta de la hora", |_| {});
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                let w = (ui.available_width() - 12.0 - 40.0) / 6.0;
                for (k, g) in GLOWS.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.66), Sense::click());
                    resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, t.glow == k, g.name));
                    Image::new(&self.glows[k]).corner_radius(9).paint_at(ui, r);
                    ring(ui, &resp, r, t.glow == k, p);
                    if resp.on_hover_text(g.name).clicked() { t.glow = k }
                }
            });
            ui.add_space(10.0);
        });
        group(ui, p, "Grilla", |ui| {
            let (mut c, mut r) = (t.cols as f32, t.rows as f32);
            slide(ui, p, "Columnas", &mut c, 4.0..=9.0, |v| format!("{v:.0}"));
            slide(ui, p, "Filas", &mut r, 3.0..=6.0, |v| format!("{v:.0}"));
            (t.cols, t.rows) = (c.round() as usize, r.round() as usize);
            slide(ui, p, "Tamaño de los íconos", &mut t.icon, 0.6..=1.3, |v| format!("{:.0} %", v * 100.0));
        });
        group(ui, p, "Tarjetas", |ui| {
            check(ui, p, "Widgets a la izquierda", "Apagado: a la derecha", &mut t.w_left);
            check(ui, p, "Hora y saludo", "", &mut t.w_time);
            check(ui, p, "Procesador y memoria", "", &mut t.w_sys);
            check(ui, p, "Calendario con notas", "", &mut t.w_cal);
            row(ui, p, "Tu nombre", "Vacío: el de tu cuenta de Windows", |ui| { ui.add(TextEdit::singleline(&mut t.name).desired_width(170.0).char_limit(30)); });
            check(ui, p, "Reloj de 12 horas", "", &mut t.h12);
        });
        group(ui, p, "Apps", |ui| {
            let mut back = None;
            if self.hidden.is_empty() { row(ui, p, "Apps ocultas", "Ninguna. Se ocultan con clic derecho en el Inicio", |_| {}) }
            for (id, name) in &self.hidden { row(ui, p, name, "Oculta", |ui| if ui.button("Mostrar").clicked() { back = Some(id.clone()) }) }
            if let Some(id) = back {
                let mut c: InicioCfg = config::load("inicio.json");
                c.hidden.retain(|x| *x != id);
                config::save("inicio.json", &c);
                self.hidden = hidden();
            }
            row(ui, p, "Orden alfabético", "Desarma las carpetas y vuelve a ordenar", |ui| if ui.button("Reordenar…").clicked() { self.ask = Some(Ask::Orden) });
        });
    }

    fn dock(&mut self, ui: &mut Ui, p: &Pal) {
        let mut d = DockPatch::default();
        let c = &mut self.dock;
        let t = &mut self.t;
        group(ui, p, "Tamaño", |ui| {
            let mut z = c.icon_size as f32;
            slide(ui, p, "Tamaño", &mut z, 32.0..=76.0, |v| format!("{v:.0}"));
            if z.round() as i32 != c.icon_size { c.icon_size = z.round() as i32; d.icon_size = Some(c.icon_size) }
            if check(ui, p, "Aumentar al pasar el mouse", "", &mut c.magnify) { d.magnify = Some(c.magnify) }
            if c.magnify { slide(ui, p, "Aumento", &mut t.dock_mag, 1.1..=2.2, |v| format!("{:.0} %", v * 100.0)) }
            let mut a = t.dock_alpha as f32;
            slide(ui, p, "Opacidad", &mut a, 60.0..=255.0, |v| format!("{:.0} %", v / 2.55));
            t.dock_alpha = a as u8;
        });
        group(ui, p, "Forma", |ui| { check(ui, p, "Separado en islas", "Inicio, apps y sistema por separado. Apagado: una sola barra", &mut t.islas); });
        group(ui, p, "Comportamiento", |ui| {
            if check(ui, p, "Ocultar automáticamente", "Aparece al llevar el mouse al borde de abajo", &mut c.autohide) { d.autohide = Some(c.autohide) }
            if check(ui, p, "Ocultar la barra de Windows", "También se ocultan los íconos junto al reloj", &mut c.hide_taskbar) { d.hide_taskbar = Some(c.hide_taskbar) }
            if check(ui, p, "La tecla Windows abre este Inicio", "Los atajos como Win+E siguen igual", &mut c.win_key) { d.win_key = Some(c.win_key) }
            if check(ui, p, "Iniciar con Windows", "", &mut self.autostart) { set_autostart(self.autostart) }
            check(ui, p, "Rebotar al abrir una app", "", &mut t.dock_bounce);
            check(ui, p, "Marca en las apps abiertas", "", &mut t.dock_dots);
        });
        group(ui, p, "Notificaciones", |ui| {
            if check(ui, p, "Carteles de eterDesk", "Llamadas, alarmas y seguridad siguen con los de Windows", &mut c.carteles) { d.carteles = Some(c.carteles) }
            let permiso = self.permiso.lock().unwrap().clone();
            let sub = match &permiso { Some(Ok(())) => "Permitido", Some(Err(_)) => "Falta el permiso: sin eso siguen saliendo los de Windows", None => "Comprobando…" };
            row(ui, p, "Permiso de Windows", sub, |ui| {
                if ui.button("Ver un ejemplo").clicked() { win::aviso("Así se ven tus notificaciones", "Tocalas para abrir la app. Con el mouse encima, esperan."); }
                if matches!(permiso, Some(Err(_))) && ui.button("Dar permiso").clicked() {
                    let k = self.permiso.clone();
                    std::thread::spawn(move || {
                        shell::com_init();
                        let r = eterdesk::avisos::leer(true).map(|_| ());
                        // ya se había negado: Windows no vuelve a preguntar
                        if r.is_err() { let _ = shell::launch("ms-settings:privacy-notifications", "", "", None); }
                        *k.lock().unwrap() = Some(r);
                    });
                }
            });
        });
        group(ui, p, "Mostrar en el dock", |ui| {
            check(ui, p, "Recursos", "", &mut t.dock_monitor);
            check(ui, p, "Papelera", "", &mut t.dock_trash);
            check(ui, p, "Notificaciones y estado", "Campana, red, sonido, batería e íconos junto al reloj", &mut t.dock_status);
            check(ui, p, "Hora y fecha", "", &mut t.dock_clock);
        });
        if serde_json::to_string(&d).ok() != serde_json::to_string(&DockPatch::default()).ok() {
            // el dock es dueño de su archivo; si está cerrado, se escribe directo
            if !win::send_dock(COPY_SET, &serde_json::to_vec(&d).unwrap_or_default()) { config::save("dock.json", &self.dock) }
        }
    }

    fn fondo(&mut self, ui: &mut Ui, p: &Pal) {
        let s = glass::wall_stamp();
        if s != self.wall_stamp {
            self.wall = s.as_ref().and_then(|(f, _)| shell::image(&f.display().to_string(), 640, false).filter(|b| b.w > 64)).map(|b| {
                let px = b.px.chunks_exact(4).map(|c| Color32::from_rgb(c[2], c[1], c[0])).collect();
                ui.ctx().load_texture("fondo", ColorImage { size: [b.w as usize, b.h as usize], pixels: px }, TextureOptions::LINEAR)
            });
            self.wall_stamp = s;
        }
        if let Some(t) = &self.wall {
            let z = t.size_vec2();
            ui.add(Image::new(t).fit_to_exact_size(z * (380.0 / z.x).min(230.0 / z.y)).corner_radius(14));
            ui.add_space(8.0);
        }
        group(ui, p, "", |ui| row(ui, p, "Una imagen tuya", "JPG, PNG, BMP o WebP", |ui| if ui.button("Elegir…").clicked() {
            let (tx, c, own) = (self.tx.clone(), ui.ctx().clone(), ops::own_window());
            std::thread::spawn(move || {
                shell::com_init();
                if let Some(f) = win::pick_image(own) { let _ = tx.send(win::set_wallpaper(&f).map(|_| None)); c.request_repaint() }
            });
        }));
        ui.add_space(6.0);
        ui.label(bold("Crear uno con el resplandor", 13.0).color(p.dim));
        ui.add_space(4.0);
        let w = (ui.available_width() - 24.0) / 3.0;
        for row in 0..2 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for k in row * 3..row * 3 + 3 {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.6), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Usar {} de fondo", GLOWS[k].name)));
                    Image::new(&self.glows[k]).corner_radius(12).paint_at(ui, r);
                    ui.painter().text(r.left_bottom() + vec2(12.0, -9.0), Align2::LEFT_BOTTOM, GLOWS[k].name, FontId::proportional(13.0), Color32::WHITE);
                    ring(ui, &resp, r, false, p);
                    if resp.clicked() { self.wall_from(ui.ctx(), k) }
                }
            });
            ui.add_space(8.0);
        }
    }

    fn make_wall(&mut self, ctx: &Context) {
        self.wall_from(ctx, self.t.glow)
    }

    fn wall_from(&mut self, ctx: &Context, k: usize) {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN).max(800) as u32, GetSystemMetrics(SM_CYSCREEN).max(600) as u32) };
        let (tx, c) = (self.tx.clone(), ctx.clone());
        self.note = Some(("Creando el fondo…".into(), Instant::now()));
        std::thread::spawn(move || {
            let i = glass::own_wall(w, h, &GLOWS[k]);
            let f = config::dir().join(format!("fondo-{}.png", GLOWS[k].name.to_lowercase()));
            let r = i.save(&f).map_err(|e| e.to_string()).and_then(|_| win::set_wallpaper(&f));
            let _ = tx.send(r.map(|_| Some("Fondo cambiado.".into())));
            c.request_repaint();
        });
    }

    fn windows(&mut self, ui: &mut Ui, p: &Pal) {
        help(ui, p, "Cambios sobre el propio Windows, solo para tu usuario. eterDesk guarda cómo estaba cada cosa antes de tocarla.");
        let mut r = Ok(());
        group(ui, p, "Apariencia", |ui| {
            for t in &win::LOOK { let mut on = t.get(); if check(ui, p, t.label, t.help, &mut on) { r = t.set(on) } }
            let mut a = win::animations();
            if check(ui, p, "Animaciones de las ventanas", "Apagarlas se siente más rápido en PCs lentas", &mut a) { win::set_animations(a) }
        });
        group(ui, p, "Explorador y barra", |ui| {
            for t in &win::FILES { let mut on = t.get(); if check(ui, p, t.label, t.help, &mut on) { r = t.set(on) } }
            let mut c = win::classic_menu();
            if check(ui, p, "Menú contextual completo", "Windows 11. Se ve al reiniciar el escritorio", &mut c) { r = win::set_classic_menu(c) }
            row(ui, p, "Reiniciar el escritorio", "Para lo que no se aplicó solo. Cierra las carpetas abiertas", |ui| if ui.button("Reiniciar…").clicked() { self.ask = Some(Ask::Explorer) });
        });
        group(ui, p, "Más opciones, en Configuración de Windows", |ui| {
            for (n, u) in [("Pantalla y escala", "ms-settings:display"), ("Pantalla de bloqueo", "ms-settings:lockscreen"), ("Mouse y puntero", "ms-settings:easeofaccess-mousepointer"), ("Sonido", "ms-settings:sound"), ("Apps predeterminadas", "ms-settings:defaultapps"), ("Tipografías", "ms-settings:fonts")] {
                row(ui, p, n, "", |ui| if ui.button("Abrir").clicked() { if let Err(e) = shell::launch(u, "", "", None) { self.note = Some((e, Instant::now())) } });
            }
        });
        group(ui, p, "", |ui| row(ui, p, "Volver Windows a como estaba", "Deshace todo lo que cambiaste desde acá, incluido el fondo", |ui| if ui.add_enabled(win::has_backup(), Button::new("Deshacer…")).clicked() { self.ask = Some(Ask::Windows) }));
        self.done(r);
    }

    fn ia(&mut self, ui: &mut Ui, p: &Pal) {
        while let Ok(m) = self.mrx.try_recv() {
            match m {
                Net::Models(Ok(v)) => { if v.is_empty() { self.note = Some(("Ollama anda, pero no tiene modelos. Instalá uno, por ejemplo: ollama pull qwen3".into(), Instant::now())) } self.models = v }
                Net::Models(Err(e)) | Net::Test(Err(e)) | Net::Index(Err(e)) => self.note = Some((e, Instant::now())),
                Net::Test(Ok(t)) => self.note = Some((format!("Funciona. Respondió: {}", t.chars().take(80).collect::<String>()), Instant::now())),
                Net::Folder(f) => { if !self.ia.folders.contains(&f) { self.ia.folders.push(f); self.ia.save() } }
                Net::Index(Ok(())) => { self.stats = stats(); self.note = Some(("Archivos listos. Ya podés preguntar desde el Inicio.".into(), Instant::now())) }
            }
        }
        let before = self.ia.clone();
        let ctx = ui.ctx().clone();
        help(ui, p, "La IA hace dos cosas: arma widgets a pedido y responde preguntas sobre tus archivos. Es opcional.");
        group(ui, p, "Modelo", |ui| {
            row(ui, p, "Usar", "", |ui| pick(ui, p, &mut self.ia.prov, &[(Prov::Compatible, "Otra API"), (Prov::Claude, "Claude"), (Prov::Ollama, "Ollama"), (Prov::Apagada, "Ninguno")]));
            if self.ia.prov != before.prov { self.ia.model.clear(); self.ia.url.clear(); self.ia.key.clear(); self.models.clear() }
            let prov = self.ia.prov;
            let field = |ui: &mut Ui, v: &mut String, hint: &str, secret: bool| ui.add(TextEdit::singleline(v).desired_width(250.0).hint_text(RichText::new(hint).color(p.dim)).password(secret)).lost_focus();
            if prov == Prov::Apagada { return }
            if prov != Prov::Claude { row(ui, p, "Dirección", if prov == Prov::Ollama { "Vacío: Ollama en esta PC" } else { "La base que termina en /v1" }, |ui| { field(ui, &mut self.ia.url, if prov == Prov::Ollama { ia::OLLAMA } else { "https://…/v1" }, false); }); }
            row(ui, p, "Modelo", match prov { Prov::Ollama => "Vacío: el primero que tengas", Prov::Claude => "Vacío: claude-haiku-5-5", _ => "" }, |ui| {
                field(ui, &mut self.ia.model, "", false);
                if prov == Prov::Ollama && ui.button("Ver").on_hover_text("Buscar los modelos instalados").clicked() {
                    let (c, t, x) = (self.ia.clone(), self.mtx.clone(), ctx.clone());
                    std::thread::spawn(move || { let _ = t.send(Net::Models(ia::models(&c))); x.request_repaint() });
                }
            });
            if prov == Prov::Ollama && !self.models.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(12.0);
                    for m in self.models.iter().filter(|m| !ia::is_embed(m)) { if ui.selectable_label(self.ia.model == *m, m).clicked() { self.ia.model = m.clone() } }
                });
                ui.add_space(8.0);
            }
            if prov != Prov::Ollama {
                row(ui, p, "Clave", if self.ia.key.is_empty() { "Se guarda cifrada con tu usuario de Windows" } else { "Guardada y cifrada. Escribí otra para cambiarla" }, |ui| {
                    if ui.add_enabled(!self.key.is_empty(), Button::new("Guardar")).clicked() {
                        if let Err(e) = self.ia.set_key(&self.key) { self.note = Some((e, Instant::now())) }
                        self.key.clear();
                    }
                    ui.add(TextEdit::singleline(&mut self.key).desired_width(190.0).password(true).hint_text(RichText::new(if self.ia.key.is_empty() { "" } else { "••••••••" }).color(p.dim)));
                });
            }
            row(ui, p, "Probar", if prov == Prov::Ollama { "La primera vez tarda, porque carga el modelo" } else { "Hace un pedido mínimo, con costo mínimo" }, |ui| if ui.button("Probar conexión").clicked() {
                let (c, t, x) = (self.ia.clone(), self.mtx.clone(), ctx.clone());
                self.note = Some(("Probando…".into(), Instant::now()));
                std::thread::spawn(move || { let _ = t.send(Net::Test(ia::chat(&c, "Respondé en una sola frase corta.", "Decí hola.", None))); x.request_repaint() });
            });
        });
        group(ui, p, "Archivos que puede leer", |ui| {
            if self.ia.folders.is_empty() { row(ui, p, "Ninguna carpeta", "Solo se leen las que elijas acá", |_| {}) }
            let mut del = None;
            for (k, f) in self.ia.folders.iter().enumerate() { row(ui, p, &f.file_name().map_or(f.display().to_string(), |n| n.to_string_lossy().into_owned()), &f.display().to_string(), |ui| if ui.button("Quitar").clicked() { del = Some(k) }) }
            if let Some(k) = del { self.ia.folders.remove(k); self.note = Some(("Actualizá el índice para que olvide esos archivos.".into(), Instant::now())) }
            row(ui, p, "Agregar carpeta", "Texto, Markdown, código, Word y PDF con texto", |ui| if ui.button("Elegir…").clicked() {
                let (t, x, own) = (self.mtx.clone(), ctx.clone(), ops::own_window());
                std::thread::spawn(move || { shell::com_init(); if let Some(f) = win::pick_folder(own) { let _ = t.send(Net::Folder(f)); x.request_repaint() } });
            });
            let prog = self.prog.lock().unwrap().clone();
            let sub = match (&prog, &self.stats) { (Some(t), _) => t.clone(), (None, Some((d, l, v, w))) => format!("{d} archivos{}{}. Actualizado el {}", if *l { " (el máximo: elegí menos carpetas para que entren otros)" } else { "" }, if *v { ", por palabras y significado" } else { ", por palabras" }, ops::date((w + 11_644_473_600) * 10_000_000)), _ => "Todavía no se leyó nada".into() };
            row(ui, p, "Índice", &sub, |ui| {
                if prog.is_some() { if ui.button("Cancelar").clicked() { self.cancel.store(true, std::sync::atomic::Ordering::SeqCst) } ui.add(Spinner::new().size(16.0)); }
                else if ui.add_enabled(!self.ia.folders.is_empty() || self.stats.is_some(), Button::new("Actualizar")).clicked() { self.index(&ctx) }
            });
        });
        help(ui, p, if self.ia.on() && self.ia.local() { "El índice y las preguntas quedan en tu PC. Para que busque también por significado, instalá en Ollama un modelo de embeddings: ollama pull embeddinggemma" } else if self.ia.on() { "El índice queda en tu PC. Al preguntar por lo que dice un archivo, los fragmentos que coinciden se envían al servicio que elegiste. Contar, listar o medir carpetas se hace acá: al servicio solo puede ir la pregunta." } else { "Sin modelo igual podés buscar dentro de tus archivos: muestra los fragmentos que coinciden." });
        help(ui, p, "No lee archivos ocultos, los que están solo en la nube ni los que suelen guardar claves (.env, contraseñas).");
        if self.ia != before { self.ia.save() }
    }

    fn index(&mut self, ctx: &Context) {
        use std::sync::atomic::Ordering::SeqCst;
        self.cancel.store(false, SeqCst);
        *self.prog.lock().unwrap() = Some("Empezando…".into());
        let (c, p, k, t, x) = (self.ia.clone(), self.prog.clone(), self.cancel.clone(), self.mtx.clone(), ctx.clone());
        std::thread::spawn(move || {
            unsafe { let _ = windows::Win32::System::Threading::SetThreadPriority(windows::Win32::System::Threading::GetCurrentThread(), windows::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL); }
            let last = std::sync::Mutex::new(Instant::now());
            let r = Index::update(&c, |s| {
                *p.lock().unwrap() = Some(s);
                let mut l = last.lock().unwrap();
                if l.elapsed().as_millis() > 120 { *l = Instant::now(); x.request_repaint() }
                !k.load(SeqCst)
            });
            *p.lock().unwrap() = None;
            let _ = t.send(Net::Index(r.map(|_| ())));
            x.request_repaint();
        });
    }

    fn acerca(&mut self, ui: &mut Ui, p: &Pal) {
        ui.horizontal(|ui| {
            ui.add(Image::new(&self.logo).fit_to_exact_size(vec2(112.0, 112.0)));
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                let z = self.brand.size_vec2();
                ui.add(Image::new(&self.brand).fit_to_exact_size(z * (58.0 / z.y)).corner_radius(10));
                ui.add_space(4.0);
                ui.label(format!("Versión {}", env!("CARGO_PKG_VERSION")));
                ui.label(RichText::new("De eterCore. Hecho en Rust.").color(p.dim));
            });
        });
        ui.add_space(12.0);
        group(ui, p, "", |ui| {
            row(ui, p, "Restaurar eterDesk", "Colores, letra, Inicio y dock como vinieron. No toca Windows", |ui| if ui.button("Restaurar").clicked() { self.t = Tema::default() });
            row(ui, p, "Carpeta de configuración", "Copiala para llevar tu diseño a otra PC", |ui| if ui.button("Abrir").clicked() { let _ = shell::launch(&config::dir().display().to_string(), "", "", None); });
        });
        help(ui, p, "Letras: Inter Tight (licencia SIL OFL) y ZT Formom, de Zelow Type (uso libre).");
    }

    fn ask_window(&mut self, ctx: &Context, p: &Pal) {
        let Some(a) = self.ask else { return };
        let (t, d, b) = match a {
            Ask::Explorer => ("¿Reiniciar el escritorio de Windows?", "La barra y los íconos desaparecen unos segundos y se cierran las carpetas abiertas. Tus programas siguen.", "Reiniciar"),
            Ask::Windows => ("¿Volver Windows a como estaba?", "Se reponen el fondo, los colores y las opciones que cambiaste desde esta pantalla.", "Deshacer"),
            Ask::Orden => ("¿Reordenar todas las apps?", "Se pierden las carpetas y el orden que armaste. Las notas y las apps ocultas quedan.", "Reordenar"),
        };
        let r = Modal::new(Id::new("confirmar")).frame(Frame::popup(&ctx.style()).inner_margin(18).corner_radius(12)).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(bold(t, 15.0));
            ui.add_space(4.0);
            ui.label(RichText::new(d).color(p.dim));
            ui.add_space(12.0);
            ui.horizontal(|ui| (ui.button(b).clicked(), ui.button("Cancelar").clicked())).inner
        });
        if r.inner.0 {
            match a {
                Ask::Explorer => win::restart_explorer(),
                Ask::Windows => { let r = win::restore(); self.note = Some((r.err().unwrap_or("Windows quedó como antes.".into()), Instant::now())) }
                Ask::Orden => { let mut c: InicioCfg = config::load("inicio.json"); c.slots.clear(); config::save("inicio.json", &c) }
            }
        }
        if r.inner.0 || r.inner.1 || r.should_close() { self.ask = None }
    }
}

fn mirar_permiso() -> std::sync::Arc<std::sync::Mutex<Option<Result<(), String>>>> {
    let k = std::sync::Arc::new(std::sync::Mutex::new(None));
    let q = k.clone();
    std::thread::spawn(move || { shell::com_init(); let r = eterdesk::avisos::leer(false).map(|_| ()); *q.lock().unwrap() = Some(r) });
    k
}

fn stats() -> Option<(usize, bool, bool, u64)> {
    Index::stamp()?;
    let i = Index::load();
    let (d, _, v) = i.count();
    Some((d, i.lleno, v, i.when))
}

fn hidden() -> Vec<(String, String)> {
    let c: InicioCfg = config::load("inicio.json");
    if c.hidden.is_empty() { return vec![] }
    let all = apps::list();
    c.hidden.iter().map(|id| (id.clone(), all.iter().find(|a| a.id == *id).map_or("App desinstalada".into(), |a| a.name.clone()))).collect()
}

/// El valor de inicio apunta al dock, no a esta app.
fn set_autostart(on: bool) {
    if let Ok(e) = std::env::current_exe() { startup::set_autostart_for(&e.with_file_name("dock.exe"), on) }
}

// ───── piezas ─────

fn help(ui: &mut Ui, p: &Pal, s: &str) {
    ui.label(RichText::new(s).size(13.0).color(p.dim));
    ui.add_space(8.0);
}

fn group(ui: &mut Ui, p: &Pal, title: &str, f: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    if !title.is_empty() { ui.label(bold(title, 13.0).color(p.dim)); ui.add_space(2.0); }
    Frame::new().fill(p.card).corner_radius(12).inner_margin(Margin::symmetric(4, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        f(ui)
    });
    ui.add_space(6.0);
}

fn row(ui: &mut Ui, p: &Pal, label: &str, sub: &str, f: impl FnOnce(&mut Ui)) {
    let h = if sub.is_empty() { 38.0 } else { 50.0 };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let half = r.width() * 0.60;
    let g = ui::elide(ui, label, FontId::proportional(13.5), p.text, half, 1, false);
    ui.painter().galley(pos2(r.left() + 12.0, if sub.is_empty() { r.center().y - g.size().y / 2.0 } else { r.top() + 8.0 }), g, p.text);
    if !sub.is_empty() {
        let g = ui::elide(ui, sub, FontId::proportional(12.0), p.dim, r.width() * 0.72, 1, false);
        ui.painter().galley(pos2(r.left() + 12.0, r.top() + 27.0), g, p.dim);
    }
    let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 0.0))).layout(Layout::right_to_left(Align::Center)));
    f(&mut c);
}

fn check(ui: &mut Ui, p: &Pal, label: &str, sub: &str, v: &mut bool) -> bool {
    let mut c = false;
    row(ui, p, label, sub, |ui| { let r = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::hover()).0; c = ui::toggle(ui, r, v, label) });
    c
}

fn slide(ui: &mut Ui, p: &Pal, label: &str, v: &mut f32, r: std::ops::RangeInclusive<f32>, show: impl Fn(f32) -> String) {
    row(ui, p, label, "", |ui| {
        let (t, _) = ui.allocate_exact_size(vec2(46.0, 20.0), Sense::hover());
        ui.painter().text(t.right_center(), Align2::RIGHT_CENTER, show(*v), FontId::proportional(13.0), p.dim);
        ui.spacing_mut().slider_width = 190.0;
        ui.add(Slider::new(v, r).show_value(false).trailing_fill(true)).widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, label));
    });
}

/// Opciones excluyentes en una píldora. Van de derecha a izquierda.
fn pick<T: PartialEq + Copy>(ui: &mut Ui, p: &Pal, v: &mut T, o: &[(T, &str)]) {
    ui.spacing_mut().item_spacing.x = 2.0;
    for (k, t) in o {
        let on = v == k;
        let b = Button::new(RichText::new(*t).color(if on { ui::on(p.accent) } else { p.text })).fill(if on { p.accent } else { p.hover }).corner_radius(14);
        if ui.add(b).clicked() { *v = *k }
    }
}

fn swatches(ui: &mut Ui, p: &Pal, id: &str, v: &mut Rgb) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.x = 7.0;
        for (k, c) in SWATCH.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, v == c, format!("Color {} de {id}", k + 1)));
            ui.painter().circle(r.center(), 11.5, rgb(*c), Stroke::new(1.0_f32, p.line));
            if v == c { ui.painter().circle_stroke(r.center(), 14.0, Stroke::new(2.0_f32, p.text)); } else if resp.hovered() || resp.has_focus() { ui.painter().circle_stroke(r.center(), 14.0, Stroke::new(1.5_f32, p.dim)); }
            if resp.clicked() { *v = *c }
        }
        ui.add_space(4.0);
        ui.color_edit_button_srgb(v).on_hover_text("Otro color");
    });
    ui.add_space(10.0);
}

fn ring(ui: &Ui, resp: &Response, r: Rect, on: bool, p: &Pal) {
    if on || resp.has_focus() { ui.painter().rect_stroke(r.expand(2.5), 15, Stroke::new(2.5_f32, p.accent), StrokeKind::Middle); }
    else if resp.hovered() { ui.painter().rect_stroke(r.expand(2.0), 15, Stroke::new(1.5_f32, p.dim), StrokeKind::Middle); }
}

fn teclado(ui: &mut Ui, p: &Pal) {
    let t: [(&str, &[(&str, &str)]); 3] = [
        ("Inicio", &[("Windows", "Abrir o cerrar"), ("Escribir", "Buscar. Enter abre el primero"), ("Izquierda / Derecha", "Pasar de página, si no hay una app elegida"), ("Arriba / Abajo", "Entrar a la grilla y moverse"), ("Ctrl + Izq. / Der.", "Pasar de página siempre. También Av Pág y Re Pág"), ("Enter", "Abrir la app o la carpeta"), ("Tab", "Saltar entre apps, botones y tarjetas"), ("Ctrl + Enter", "Preguntar a tus archivos lo que escribiste"), ("Ctrl + Mayús + flechas", "Mover la app elegida de lugar"), ("Inicio / Fin", "Primera y última app"), ("Esc", "Volver un paso o cerrar")]),
        ("Calendario del Inicio", &[("Enter", "Entrar a los días. De nuevo: escribir una nota"), ("Flechas", "Moverse por los días"), ("Av Pág / Re Pág", "Cambiar de mes")]),
        ("Archivos", &[("Espacio", "Vista rápida"), ("F2", "Renombrar"), ("Supr", "A la papelera"), ("Ctrl + Mayús + N", "Nueva carpeta"), ("Alt + flechas", "Atrás, adelante, subir"), ("Ctrl + L", "Escribir la ruta"), ("Ctrl + F", "Buscar"), ("Ctrl + H", "Ver ocultos")]),
    ];
    for (title, rows) in t {
        group(ui, p, title, |ui| for (k, d) in rows {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            ui.painter().text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, *k, FontId::new(13.0, FontFamily::Name("bold".into())), p.text);
            ui.painter().text(r.left_center() + vec2(200.0, 0.0), Align2::LEFT_CENTER, *d, FontId::proportional(13.0), p.text);
        });
    }
}
