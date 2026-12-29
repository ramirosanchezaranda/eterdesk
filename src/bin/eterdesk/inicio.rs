//! Inicio a pantalla completa. El proceso queda escondido después del primer uso: abrirlo es
//! mostrar una ventana que ya existe, y oculto no dibuja nada.
use crate::apps::{self, App};
use crate::glass::{self, card, glass, Fill, Wall};
use crate::host::{self, Host, Puesto};
use crate::icons::Icons;
use crate::recursos::cpu_times;
use crate::ia::IaCfg;
use crate::rag::{self, Index};
use crate::ui;
use crate::widgets::{self, Act, Spec, Widget};
use eframe::egui::*;
use egui_phosphor::regular as ic;
use eterdesk::config::{self, InicioCfg, Slot};
use eterdesk::icono::Estilo;
use eterdesk::tema::Tema;
use eterdesk::{shell, wide, EV_INICIO, INICIO_TITLE};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const INK: Color32 = Color32::from_rgb(24, 23, 23);
pub const LINEN: Color32 = Color32::from_rgb(248, 250, 237);
const SAGE: Color32 = Color32::from_rgb(197, 201, 184);

/// Color de foco y de lo activo; lo elige el usuario.
fn hot() -> Color32 {
    ui::rgb(ui::tema().accent)
}

static HWND_: AtomicIsize = AtomicIsize::new(0);
static OPENED: AtomicBool = AtomicBool::new(true);

fn hwnd() -> HWND {
    HWND(HWND_.load(SeqCst) as _)
}

fn show_window() {
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        OPENED.store(true, SeqCst);
        let _ = SetWindowPos(hwnd(), Some(HWND_TOP), 0, 0, w, h, SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(hwnd());
    }
}

fn hide_window() {
    unsafe { let _ = ShowWindow(hwnd(), SW_HIDE); }
}

pub fn quit_event() -> Vec<u16> {
    wide(format!("{EV_INICIO}.salir"))
}

/// Escucha al dock: mostrar/ocultar o terminar.
fn listen(ctx: Context) {
    use windows::Win32::System::Threading::*;
    let c = ctx.clone();
    // reloj y gráfico: un cuadro por segundo, solo si está a la vista
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(1));
        if unsafe { IsWindowVisible(hwnd()) }.as_bool() { c.request_repaint() }
        let due: Vec<String> = { let mut t = TIMERS.lock().unwrap(); let n = widgets::now(); let d = t.iter().filter(|x| x.0 <= n).map(|x| x.1.clone()).collect(); t.retain(|x| x.0 > n); d };
        for t in due {
            std::thread::spawn(move || {
                unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK); }
                if !crate::win::aviso(&t, "Terminó el tiempo.") { shell::message("eterDesk", &format!("{t}: terminó el tiempo."), MB_ICONINFORMATION); }
            });
        }
    });
    std::thread::spawn(move || unsafe {
        let (a, b) = (wide(EV_INICIO), quit_event());
        let ev = [CreateEventW(None, false, false, PCWSTR(a.as_ptr())), CreateEventW(None, false, false, PCWSTR(b.as_ptr()))];
        let [Ok(show), Ok(quit)] = ev else { return };
        loop {
            match WaitForMultipleObjects(&[show, quit], false, INFINITE) {
                WAIT_OBJECT_0 => {
                    if IsWindowVisible(hwnd()).as_bool() && GetForegroundWindow() == hwnd() { hide_window() } else { show_window() }
                    ctx.request_repaint();
                }
                _ => std::process::exit(0), // la configuración se guarda en cada cambio
            }
        }
    });
}

enum Msg {
    Apps(Vec<App>),
    Wall(Wall),
    Draft(u64, Result<Spec, String>),
    Answer(u64, String, Result<rag::Answer, String>),
}

/// Panel del asistente
enum Panel {
    Nuevo { text: String, busy: bool, draft: Option<Widget>, mio: bool, edit: Option<u64>, err: Option<String> },
    Preguntar { text: String, busy: bool, done: Option<(String, rag::Answer)>, err: Option<String> },
}

/// Temporizadores en marcha: los vigila un hilo, así avisan aunque el Inicio esté cerrado.
static TIMERS: std::sync::Mutex<Vec<(u64, String)>> = std::sync::Mutex::new(Vec::new());

#[derive(Clone, Copy, PartialEq)]
enum Src {
    Slot(usize),
    InFolder(usize, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Drop {
    Merge(usize),
    Insert(usize),
}

/// Un widget que se está llevando con el mouse.
struct Arrastre { w: Widget, desde: Option<usize>, agarre: Vec2, medida: Vec2 }

struct Cards {
    key: (i32, i32, i32, i32, i32, usize),
    time: TextureHandle,
    sys: TextureHandle,
}

/// Controles fuera de la grilla, en orden de Tab. Las flechas se mueven dentro del grupo.
const CTLS: [(&str, u8); 9] = [("Archivos", 0), ("Ajustes", 0), ("Recursos", 0), ("Apagar", 1), ("Reloj", 1), ("Procesador", 1), ("Calendario", 1), ("Preguntar", 0), ("Widget nuevo", 0)];

#[derive(Default)]
struct Cal {
    /// meses de diferencia con hoy
    off: i32,
    day: Option<i32>,
    note: Option<String>,
}

pub struct Inicio {
    ctx: Context,
    cfg: InicioCfg,
    apps: HashMap<String, App>,
    loaded: bool,
    wall: Option<Wall>,
    wall_key: Option<(std::path::PathBuf, std::time::SystemTime)>,
    wall_size: (u32, u32, u8, usize),
    tema: Tema,
    /// grupo y control con foco de teclado; None = la grilla
    ctl: Option<usize>,
    typing: bool,
    tabs: (bool, bool),
    pending: VecDeque<Event>,
    fsel: usize,
    psel: usize,
    cal: Cal,
    launched: Option<(String, Instant)>,
    board: Vec<Widget>,
    h: Host,
    arrastre: Option<Arrastre>,
    fuera_at: f32,
    /// de dónde sale la carpeta abierta, desde cuándo, y desde cuándo se está cerrando
    carpeta: (Rect, Instant, Option<Instant>),
    menu_at: Option<Instant>,
    panel_at: Option<Instant>,
    panel: Option<Panel>,
    job: u64,
    power_at: Pos2,
    cards: Option<Cards>,
    icons: Icons,
    name: Option<String>,
    page: usize,
    page_at: f32,
    wheel: f32,
    flipped: Instant,
    q: String,
    sel: Option<usize>,
    folder: Option<(usize, String)>,
    drag: Option<Src>,
    power: Option<Option<usize>>, // abierto, con la opción a confirmar
    born: Instant,
    had_focus: bool,
    closing: Option<Instant>,
    cpu: VecDeque<f32>,
    cpu_last: (u64, u64),
    sampled: Instant,
    mem: (u64, u64),
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
}

fn fam(w: &str) -> FontFamily {
    if w.is_empty() { FontFamily::Proportional } else { FontFamily::Name(w.into()) }
}

fn txt(p: &Painter, at: Pos2, al: Align2, s: impl ToString, size: f32, w: &str, c: Color32) -> Rect {
    p.text(at, al, s, FontId::new(size, fam(w)), c)
}

fn local() -> SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

/// (columna del día 1 con lunes = 0, cantidad de días)
pub fn month(y: i32, m: i32) -> (i32, i32) {
    let days = match m { 2 => if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 };
    // Sakamoto, 0 = domingo
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let dow = (yy + yy / 4 - yy / 100 + yy / 400 + t[(m - 1) as usize] + 1) % 7;
    ((dow + 6) % 7, days)
}

impl Inicio {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
            HWND_.store(h.hwnd.get(), SeqCst);
        }
        let ctx = cc.egui_ctx.clone();
        listen(ctx.clone());
        let (tx, rx) = mpsc::channel();
        Inicio {
            icons: Icons::new(&ctx), cfg: config::load("inicio.json"), apps: HashMap::new(), loaded: false, wall: None, wall_key: None, wall_size: Default::default(), tema: Tema::load(), ctl: None, typing: false, tabs: (false, false), pending: VecDeque::new(), fsel: 0, psel: 0, cal: Cal::default(), launched: None,
            board: vec![], h: Host::new(&ctx), arrastre: None, fuera_at: 0.0, carpeta: (Rect::ZERO, Instant::now(), None), menu_at: None, panel_at: None, panel: None, job: 0, power_at: Pos2::ZERO,
            cards: None, name: apps::first_name(), page: 0, page_at: 0.0, wheel: 0.0, flipped: Instant::now(), q: String::new(), sel: None, folder: None,
            drag: None, power: None, born: Instant::now(), had_focus: false, closing: None, cpu: VecDeque::new(), cpu_last: cpu_times(), sampled: Instant::now(),
            mem: (0, 1), tx, rx, ctx,
        }
    }

    fn on_open(&mut self) {
        self.born = Instant::now();
        self.had_focus = false;
        self.closing = None;
        self.q.clear();
        self.sel = None;
        self.folder = None;
        self.drag = None;
        self.power = None;
        self.page = 0;
        self.page_at = 0.0;
        self.ctl = None;
        self.typing = false;
        self.cal = Cal::default();
        self.launched = None;
        // Ajustes puede haber cambiado algo mientras estaba oculto
        self.cfg = config::load("inicio.json");
        self.board = config::load("widgets.json");
        let vuelven: Vec<Widget> = host::recibir("inicio");
        if !vuelven.is_empty() {
            for mut w in vuelven { w.id = self.board.iter().map(|x| x.id).max().unwrap_or(0) + 1; self.board.push(w) }
            self.save_board();
        }
        self.arrastre = None;
        self.fuera_at = 0.0;
        self.timers();
        // un pedido a la IA en curso, o un widget sin agregar, no se pierde por cambiar de ventana
        if !matches!(&self.panel, Some(Panel::Nuevo { busy: true, .. } | Panel::Nuevo { draft: Some(_), .. } | Panel::Preguntar { busy: true, .. } | Panel::Preguntar { done: Some(_), .. })) { self.panel = None }
        let t = Tema::load();
        if t != self.tema { ui::apply(&self.ctx, t.clone()); self.cards = None; self.tema = t }
        self.ctx.set_theme(Theme::Dark);
        self.cpu_last = cpu_times();
        self.sampled = Instant::now();
        let (t, c) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            shell::com_init();
            let _ = t.send(Msg::Apps(apps::list()));
            c.request_repaint();
        });
    }

    fn check_wall(&mut self) {
        let s = self.ctx.screen_rect().size() * self.ctx.pixels_per_point();
        let size = (s.x.round() as u32, s.y.round() as u32, self.tema.start_bg, self.tema.glow);
        let key = glass::wall_stamp();
        if size.0 < 600 || (size == self.wall_size && key == self.wall_key) {
            return;
        }
        self.wall_size = size;
        self.wall_key = key;
        let (t, c) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let w = glass::load_wall(&c, size.0, size.1, size.2, size.3);
            let _ = t.send(Msg::Wall(w));
            c.request_repaint();
        });
    }

    /// Junta lo guardado con lo instalado, sin perder el orden que armó el usuario.
    fn reconcile(&mut self, list: Vec<App>) {
        if list.is_empty() {
            return;
        }
        let first = self.cfg.slots.is_empty();
        self.apps = list.iter().map(|a| (a.id.clone(), a.clone())).collect();
        let has = |id: &String| self.apps.contains_key(id) && !self.cfg.hidden.contains(id);
        let before = self.cfg.slots.clone();
        let mut slots = before.clone();
        for s in &mut slots {
            if let Slot::Folder { apps, .. } = s { apps.retain(has) }
        }
        slots.retain(|s| match s { Slot::App(a) => has(a), Slot::Folder { apps, .. } => !apps.is_empty() });
        self.cfg.slots = slots;
        let known: std::collections::HashSet<String> = self.cfg.slots.iter().flat_map(|s| match s { Slot::App(a) => vec![a.clone()], Slot::Folder { apps, .. } => apps.clone() }).collect();
        let new: Vec<&App> = list.iter().filter(|a| !known.contains(&a.id) && !self.cfg.hidden.contains(&a.id)).collect();
        if first {
            let (sys, own): (Vec<&App>, Vec<&App>) = new.into_iter().partition(|a| a.system);
            self.cfg.slots.extend(own.iter().map(|a| Slot::App(a.id.clone())));
            if !sys.is_empty() { self.cfg.slots.push(Slot::Folder { name: "Windows".into(), apps: sys.iter().map(|a| a.id.clone()).collect() }) }
        } else {
            self.cfg.slots.extend(new.iter().map(|a| Slot::App(a.id.clone())));
        }
        if before != self.cfg.slots { self.save() }
        self.loaded = true;
    }

    fn save(&self) {
        config::save("inicio.json", &self.cfg);
    }

    fn close(&mut self) {
        self.closing.get_or_insert(Instant::now());
    }

    fn launch(&mut self, id: &str) {
        *self.cfg.uses.entry(id.into()).or_default() += 1;
        self.save();
        self.launched = Some((id.into(), Instant::now()));
        self.run(id.into(), "".into(), "");
    }

    fn run(&mut self, target: String, args: String, verb: &'static str) {
        if self.closing.is_some() { return }
        self.close();
        std::thread::spawn(move || {
            shell::com_init();
            let r = shell::launch(&target, &args, verb, None);
            if let Err(e) = r { shell::message("eterDesk", &e, MB_ICONWARNING); }
        });
    }

    fn me(&mut self, arg: &str) {
        if let Ok(e) = std::env::current_exe() { self.run(e.display().to_string(), arg.into(), "") }
    }

    fn results(&self) -> Vec<String> {
        let q = apps::fold(self.q.trim());
        let mut v: Vec<(u8, u32, &App)> = self.apps.values().filter_map(|a| {
            let rank = if a.key.starts_with(&q) { 0 } else if a.key.split([' ', '-', '.']).any(|w| w.starts_with(&q)) { 1 } else if a.key.contains(&q) { 2 } else { return None };
            Some((rank, self.cfg.uses.get(&a.id).copied().unwrap_or(0), a))
        }).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.key.cmp(&b.2.key)));
        v.into_iter().map(|x| x.2.id.clone()).collect()
    }

    pub fn show(&mut self, ctx: &Context) {
        if OPENED.swap(false, SeqCst) { self.on_open() }
        self.check_wall();
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Apps(a) => self.reconcile(a),
                Msg::Wall(w) => { self.wall = Some(w); self.cards = None }
                Msg::Draft(j, r) if j == self.job => if let Some(Panel::Nuevo { text, busy, draft, mio, err, .. }) = &mut self.panel {
                    *busy = false;
                    match r { Ok(spec) => { let old = draft.take().unwrap_or_default(); *draft = Some(Widget { spec, ..old }); *mio = true; text.clear(); *err = None } Err(e) => *err = Some(e) }
                },
                Msg::Answer(j, q, r) if j == self.job => if let Some(Panel::Preguntar { busy, done, err, .. }) = &mut self.panel {
                    *busy = false;
                    match r { Ok(a) => { *done = Some((q, a)); *err = None } Err(e) => { *done = None; *err = Some(e) } }
                },
                _ => {}
            }
        }
        self.icons.poll(ctx);
        self.h.poll();

        // se cierra solo al pasar a otra ventana, como cualquier menú
        let focused = ctx.input(|i| i.focused);
        self.had_focus |= focused;
        if self.had_focus && !focused && self.closing.is_none() { self.close() }
        if let Some(t) = self.closing {
            if t.elapsed().as_millis() > 130 { return hide_window() }
        }

        if self.sampled.elapsed().as_millis() >= 950 {
            let n = cpu_times();
            let (i, a) = (n.0 - self.cpu_last.0, n.1 - self.cpu_last.1);
            self.cpu_last = n;
            self.sampled = Instant::now();
            if a > 0 { self.cpu.push_back((1.0 - i as f32 / a as f32).clamp(0.0, 1.0)) }
            while self.cpu.len() > 46 { self.cpu.pop_front(); }
            let mut m = windows::Win32::System::SystemInformation::MEMORYSTATUSEX { dwLength: 64, ..Default::default() };
            unsafe { let _ = windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut m); }
            self.mem = (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys.max(1));
            self.h.sys_vars(self.cpu.back().copied().unwrap_or(0.0), self.mem);
        }

        CentralPanel::default().frame(Frame::new().fill(Color32::from_rgb(16, 17, 20))).show(ctx, |ui| self.draw(ui));
    }

    fn draw(&mut self, ui: &mut Ui) {
        let scr = ui.max_rect();
        let s = (scr.height() / 900.0).min(scr.width() / 1440.0).clamp(0.6, 1.8);
        let a = if self.tema.anim { (self.born.elapsed().as_secs_f32() / 0.24).min(1.0) } else { 1.0 };
        let mut e = 1.0 - (1.0 - a).powi(3);
        if let Some(t) = self.closing { e *= 1.0 - (t.elapsed().as_secs_f32() / 0.13).min(1.0) }
        if e < 1.0 { ui.ctx().request_repaint() }

        let Some(wall) = self.wall.take() else { return };
        let dim = if self.tema.start_bg == 0 { ((55.0 + 95.0 * ((wall.luma - 0.35) / 0.5).clamp(0.0, 1.0)) * self.tema.dim).min(230.0) } else { 30.0 };
        ui.painter().image(wall.base.id(), scr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.painter().rect_filled(scr, 0, Color32::from_black_alpha((dim * (0.4 + 0.6 * e)) as u8));

        let bg = ui.interact(scr, ui.id().with("fondo"), Sense::click_and_drag());
        self.keys(ui);
        ui.multiply_opacity(e);
        // al abrir, todo se asienta desde un poco más cerca; al cerrar, se aleja hacia el usuario
        let z = 1.0 + 0.07 * (1.0 - ui::curva(self.born, 0.0, 0.5)) + if self.closing.is_some() { 0.05 * (1.0 - e) } else { 0.0 };
        ui::escalar(ui.ctx(), ui.layer_id(), scr.center(), z.max(1.0));
        if self.born.elapsed().as_secs_f32() < 0.9 { ui.ctx().request_repaint() }
        let up = Vec2::ZERO;

        let m = 60.0 * s;
        let body = Rect::from_min_max(scr.min + vec2(m, 54.0 * s), scr.max - vec2(m, 112.0 * s)).translate(up);
        let side = scr.width() > 980.0 && (self.tema.w_time || self.tema.w_sys || self.tema.w_cal || !self.board.is_empty());
        let lw = 418.0 * s;
        let left = side && self.tema.w_left;
        let col = Rect::from_min_size(pos2(if left { body.left() } else { body.right() - lw }, body.top()), vec2(lw, body.height()));
        let right = Rect::from_min_max(pos2(if left { col.right() + 48.0 * s } else { body.left() }, body.top()), pos2(if side && !left { col.left() - 48.0 * s } else { body.right() }, body.bottom()));
        self.top(ui, right, s);
        let grid = Rect::from_min_max(right.min + vec2(0.0, 84.0 * s), right.max - vec2(0.0, 70.0 * s));
        self.grid(ui, &wall, scr, grid, s, &bg);
        self.bottom(ui, &wall, scr, right, s);
        if side {
            let k = 1.0 - ui::curva(self.born, 0.03, 0.5);
            self.tablero(ui, &wall, scr, col.translate(vec2(if left { -46.0 } else { 46.0 } * s * k, 0.0)), s)
        }
        if self.folder.is_some() { self.folder_view(ui, &wall, scr, s) }
        if self.cal.note.is_some() { self.note_view(ui, &wall, scr, s) }
        if self.panel.is_some() { self.panel_view(ui, &wall, scr, s) } else { self.panel_at = None }
        if self.power.is_none() { self.menu_at = None }
        if self.power.is_some() { self.power_menu(ui, &wall, scr, s) }
        else if bg.clicked() && self.folder.is_none() && self.arrastre.is_none() { if self.typing && self.q.is_empty() { self.typing = false } else if self.q.is_empty() { self.close() } else { self.q.clear(); self.sel = None } }
        self.arrastrar(ui, &wall, scr, col, s);
        self.wall = Some(wall);
    }

    // ───── columna de widgets ─────

    fn tablero(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, view: Rect, s: f32) {
        let gap = 16.0 * s;
        let su = (view.width() - gap) / 2.0;
        let uh = 225.0 * s;
        let t = &self.tema;
        let low = if t.w_sys || t.w_cal { uh } else { 0.0 };
        let solo = self.board.is_empty();
        let top = if !t.w_time { 0.0 } else if solo { if low > 0.0 { view.height() - low - gap } else { view.height() } } else { (view.height() - low - gap * 2.0).clamp(su * 0.98, su * 1.25) };
        let own = top + low + if top > 0.0 && low > 0.0 { gap } else { 0.0 };
        // lugar de cada widget: dos columnas, cada uno en el primer hueco donde entra
        let mut y = [if own > 0.0 { own + gap } else { 0.0 }; 2];
        let spots: Vec<Rect> = self.board.iter().map(|w| {
            let (cols, h) = widgets::units(&w.spec);
            let h = h * uh;
            let (x, at, ww) = if cols == 2 { (0.0, y[0].max(y[1]), view.width()) } else if y[0] <= y[1] { (0.0, y[0], su) } else { (su + gap, y[1], su) };
            if cols == 2 { y = [at + h + gap; 2] } else { y[(x > 0.0) as usize] = at + h + gap }
            Rect::from_min_size(pos2(x, at), vec2(ww, h))
        }).collect();
        let total = if solo { own } else { y[0].max(y[1]) - gap };
        let mut c = ui.new_child(UiBuilder::new().max_rect(view).id_salt("tablero"));
        ScrollArea::vertical().auto_shrink(false).drag_to_scroll(false).scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut c, |ui| {
            let (all, _) = ui.allocate_exact_size(vec2(view.width(), total.max(view.height() - 1.0)), Sense::hover());
            if own > 0.0 { self.widgets(ui, wall, scr, Rect::from_min_size(all.min, vec2(view.width(), own)), top, low, s) }
            // las tarjetas propias también se pueden llevar: queda una copia en el escritorio
            let mut own_cards = vec![];
            let half = if self.tema.w_sys && self.tema.w_cal { su } else { view.width() };
            if self.tema.w_time { own_cards.push((widgets::reloj(), Rect::from_min_size(all.min, vec2(view.width(), top)))) }
            let y1 = if top > 0.0 { top + gap } else { 0.0 };
            if self.tema.w_sys { own_cards.push((widgets::equipo(), Rect::from_min_size(all.min + vec2(0.0, y1), vec2(half, low)))) }
            if self.tema.w_cal { own_cards.push((widgets::calendario(), Rect::from_min_size(all.min + vec2(if self.tema.w_sys { su + gap } else { 0.0 }, y1), vec2(half, low)))) }
            let (from, far) = ui.input(|i| (i.pointer.press_origin(), i.pointer.is_decidedly_dragging()));
            if let (Some(o), true, true) = (from, far && self.drag.is_none() && self.arrastre.is_none(), self.panel.is_none() && self.power.is_none() && self.folder.is_none()) {
                if let Some((sp, r)) = own_cards.into_iter().find(|(_, r)| view.contains(o) && r.contains(o)) {
                    let z = host::medida(&sp, s);
                    let g = o - r.min;
                    self.arrastre = Some(Arrastre { w: Widget { spec: sp, ..Default::default() }, desde: None, agarre: vec2(g.x.min(z.x - 20.0), g.y.min(z.y - 20.0)), medida: z });
                }
            }
            let mut acts = vec![];
            for (i, r) in spots.iter().enumerate() {
                let r = r.translate(all.min.to_vec2());
                if !ui.is_rect_visible(r) { continue }
                let mut w = self.board[i].clone();
                self.h.fetch(&w.spec);
                let q = ui.interact(r, Id::new(("widget", w.id)), Sense::click_and_drag());
                if q.drag_started_by(PointerButton::Primary) {
                    if let Some(m) = ui.input(|i| i.pointer.press_origin()) { self.arrastre = Some(Arrastre { w: w.clone(), desde: Some(i), agarre: m - r.min, medida: r.size() }) }
                }
                if self.arrastre.as_ref().is_some_and(|a| a.desde == Some(i)) {
                    ui.painter().rect_filled(r, (30.0 * s) as u8, white(0.08));
                    ui.painter().rect_stroke(r, (30.0 * s) as u8, Stroke::new(1.0_f32, white(0.3)), StrokeKind::Inside);
                    continue;
                }
                // soltar arriba de otro cambia el orden
                if let Some(a) = &self.arrastre { if a.desde.is_some() && ui.rect_contains_pointer(r) && !ui.input(|i| i.pointer.primary_down()) { acts.push((i, 9)) } }
                q.context_menu(|ui| {
                    ui.set_min_width(170.0);
                    let mut b = |icon: &str, t: &str| { let r = ui.button(format!("{icon}  {t}")).clicked(); if r { ui.close_menu() } r };
                    if b(ic::SPARKLE, "Cambiar con IA…") { acts.push((i, 0)) }
                    if i > 0 && b(ic::ARROW_UP, "Subir") { acts.push((i, 1)) }
                    if i + 1 < spots.len() && b(ic::ARROW_DOWN, "Bajar") { acts.push((i, 2)) }
                    if b(ic::ARROWS_CLOCKWISE, "Actualizar") { acts.push((i, 3)) }
                    if b(ic::MONITOR, "Llevar al escritorio") { acts.push((i, 5)) }
                    if b(ic::TRASH, "Quitar") { acts.push((i, 4)) }
                });
                self.h.plate(ui, wall, scr, r, &w.spec.color, s);
                let out = self.h.paint(ui, r, &mut w, s, true);
                let mut save = false;
                for a in out { match a {
                    Act::Save => save = true,
                    Act::Open(v) => match widgets::target(&v, &self.apps) {
                        Some(t) => self.run(t, String::new(), ""),
                        None => { std::thread::spawn(move || shell::message("eterDesk", &format!("No encontré «{v}» entre tus apps."), MB_ICONINFORMATION)); }
                    },
                } }
                self.board[i] = w;
                if save { self.save_board() }
            }
            for (i, k) in acts {
                match k {
                    0 => { let w = self.board[i].clone(); self.panel = Some(Panel::Nuevo { text: String::new(), busy: false, edit: Some(w.id), draft: Some(w), mio: true, err: None }) }
                    1 => self.board.swap(i, i - 1),
                    2 => self.board.swap(i, i + 1),
                    3 => { self.h.data.remove(&self.board[i].spec.fuente); }
                    5 => { let z = host::medida(&self.board[i].spec, s); if self.al_escritorio(&self.board[i].clone(), scr.right_top() + vec2(-z.x - 40.0 * s, 40.0 * s)) { self.board.remove(i); } }
                    9 => if let Some(d) = self.arrastre.take().and_then(|a| a.desde) { let w = self.board.remove(d); self.board.insert(i.min(self.board.len()), w) },
                    _ => { self.board.remove(i); }
                }
                self.save_board();
            }
        });
    }

    /// Lo deja en el buzón y se asegura de que el proceso del escritorio esté andando.
    fn al_escritorio(&mut self, w: &Widget, at: Pos2) -> bool {
        if !host::pasar("escritorio", &Puesto { x: at.x, y: at.y, w: w.clone() }) { return false }
        unsafe {
            use windows::Win32::System::Threading::*;
            let n = wide(eterdesk::EV_ESCRITORIO);
            match OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(n.as_ptr())) {
                Ok(e) => { let _ = SetEvent(e); let _ = CloseHandle(e); }
                Err(_) => if let Ok(e) = std::env::current_exe() { let _ = shell::launch(&e.display().to_string(), "--escritorio", "", None); }
            }
        }
        true
    }

    /// Mientras se lleva un widget fuera de su columna, el Inicio se corre y deja ver el escritorio.
    fn arrastrar(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, col: Rect, s: f32) {
        let Some(mut a) = self.arrastre.take() else { return };
        let (m, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let Some(m) = m else { return };
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { self.fuera_at = 0.0; return }
        let out = !col.expand(26.0 * s).contains(m);
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        self.fuera_at = if !self.tema.anim { out as u8 as f32 } else { (self.fuera_at + if out { dt } else { -dt } / 0.14).clamp(0.0, 1.0) };
        let r = Rect::from_min_size((m - a.agarre).clamp(scr.min, scr.max - a.medida), a.medida);
        let t = self.fuera_at;
        Area::new(Id::new("arrastre")).order(Order::Tooltip).interactable(false).fixed_pos(scr.min).show(ui.ctx(), |ui| {
            ui.set_clip_rect(scr);
            let p = ui.painter().clone();
            p.image(wall.base.id(), scr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(t));
            if t > 0.0 {
                let g = ui::elide(ui, "Soltá para dejarlo en el escritorio", FontId::new(15.0 * s, fam("medium")), Color32::WHITE, 500.0 * s, 1, false);
                let c = Rect::from_center_size(pos2(scr.center().x, scr.top() + 44.0 * s), g.size() + vec2(40.0, 22.0) * s);
                p.rect_filled(c, (c.height() / 2.0) as u8, Color32::from_black_alpha((170.0 * t) as u8));
                p.galley(c.center() - g.size() / 2.0, g, Color32::WHITE);
            }
            self.h.plate(ui, wall, scr, r, &a.w.spec.color, s);
            self.h.paint(ui, r, &mut a.w, s, false);
        });
        ui.ctx().request_repaint();
        if down { self.arrastre = Some(a); return }
        self.fuera_at = 0.0;
        if out && self.al_escritorio(&a.w, r.min) {
            if let Some(i) = a.desde { self.board.remove(i); self.save_board() }
            self.close();
        }
    }

    fn save_board(&self) {
        config::save("widgets.json", &self.board);
        self.timers();
    }

    fn timers(&self) {
        let n = widgets::now();
        *TIMERS.lock().unwrap() = self.board.iter().filter(|w| w.fin > n).map(|w| (w.fin, w.spec.titulo.clone())).collect();
    }

    fn widgets(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, r: Rect, ah: f32, bh: f32, s: f32) {
        let gap = 16.0 * s;
        let t = &self.tema;
        let small = if t.w_sys && t.w_cal { (r.width() - gap) / 2.0 } else { r.width() };
        let (glow, w_time, w_sys, w_cal, h12) = (t.glow, t.w_time, t.w_sys, t.w_cal, t.h12);
        let ra = 34.0 * s;
        let (nw, nh, d) = (66.0 * s, 66.0 * s, 44.0 * s);
        let key = (r.width() as i32, ah as i32, small as i32, bh as i32, (ui.ctx().pixels_per_point() * 100.0) as i32, glow);
        if self.cards.as_ref().is_none_or(|c| c.key != key) {
            let c = ui.ctx();
            let (w, f) = (r.width(), 24.0 * s);
            let time = card(c, "hora", w, ah.max(1.0), &[(0.0, 0.0, ra), (w - nw - d, 0.0, f), (w - nw, nh, f), (w, nh, ra), (w, ah, ra), (0.0, ah, ra)], Fill::Glow(glow));
            let (w, nw, nh, d) = (small, 50.0 * s, 50.0 * s, 34.0 * s);
            let sys = card(c, "sistema", w, bh.max(1.0), &[(0.0, 0.0, ra), (w, 0.0, ra), (w, bh - nh, ra * 0.8), (w - nw, bh - nh, f * 0.8), (w - nw - d, bh, f * 0.8), (0.0, bh, ra)], Fill::Flat(SAGE));
            self.cards = Some(Cards { key, time, sys });
        }
        let (time, sys) = self.cards.as_ref().map(|c| (c.time.id(), c.sys.id())).unwrap();
        let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

        // hora
        let a = Rect::from_min_size(r.min, vec2(r.width(), ah));
        let p = ui.painter().clone();
        let t = local();
        if w_time { p.image(time, a, full, Color32::WHITE); }
        const D: [&str; 7] = ["Domingo", "Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado"];
        const M: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
        let (dow, mon) = (t.wDayOfWeek as usize % 7, (t.wMonth as usize + 11) % 12);
        let i = 28.0 * s;
        if w_time {
            let name = if self.tema.name.trim().is_empty() { self.name.clone() } else { Some(self.tema.name.trim().to_string()) };
            let hi = match name { Some(n) => format!("Hola, {n}"), None => "Hola".into() };
            let resp = ui.interact(a, ui.id().with("reloj"), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Reloj y alarmas"));
            let g = ui::elide(ui, &hi, FontId::new(27.0 * s, fam("title")), LINEN, a.width() - nw - i * 2.0, 1, false);
            p.galley(a.min + vec2(i, i - 4.0 * s), g, LINEN);
            txt(&p, a.min + vec2(i, i + 32.0 * s), Align2::LEFT_TOP, format!("{} {} de {}", D[dow], t.wDay, M[mon]), 15.0 * s, "", LINEN.gamma_multiply(0.78));
            if let Some(n) = self.cfg.notes.get(&day_key(t.wYear as i32, t.wMonth as i32, t.wDay as i32)) {
                let g = ui::elide(ui, &format!("{}  {}", ic::NOTE, n.replace('\n', " ")), FontId::new(14.0 * s, fam("medium")), LINEN, a.width() * 0.6, 2, false);
                p.galley(a.min + vec2(i, i + 62.0 * s), g, LINEN);
            }
            let h = if h12 { (t.wHour + 11) % 12 + 1 } else { t.wHour };
            let big = if ah > 300.0 * s { 124.0 } else { 84.0 } * s;
            let c = txt(&p, a.left_bottom() + vec2(i - 6.0 * s, -12.0 * s), Align2::LEFT_BOTTOM, if h12 { format!("{h}:{:02}", t.wMinute) } else { format!("{h:02}:{:02}", t.wMinute) }, big, "clock", LINEN);
            if h12 { txt(&p, c.right_bottom() + vec2(6.0, -22.0) * s, Align2::LEFT_BOTTOM, if t.wHour < 12 { "a. m." } else { "p. m." }, 20.0 * s, "", LINEN); }
            if self.ctl == Some(4) { self.halo(ui, c.expand2(vec2(10.0, -4.0) * s), 26.0 * s) }
            // apagar, en la muesca
            let c = Rect::from_center_size(pos2(a.right() - 27.0 * s, a.top() + 27.0 * s), Vec2::splat(54.0 * s));
            self.power_at = c.center();
            if round(ui, c, ic::POWER, "Apagar y sesión", LINEN, INK) { self.power = if self.power.is_some() { None } else { Some(None) } }
            if self.ctl == Some(3) { self.halo(ui, c.expand(4.0 * s), 40.0 * s) }
            if resp.clicked() && self.arrastre.is_none() { self.act(4) }
        }

        // sistema
        let b = Rect::from_min_size(pos2(r.left(), if w_time { a.bottom() + gap } else { r.top() }), vec2(small, bh));
        if w_sys {
        let resp = ui.interact(b, ui.id().with("proc"), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Procesador y memoria"));
        p.image(sys, b, full, Color32::WHITE);
        let i = 20.0 * s;
        let now = self.cpu.back().copied().unwrap_or(0.0);
        txt(&p, b.min + vec2(i, i - 2.0 * s), Align2::LEFT_TOP, "Procesador", 13.0 * s, "", INK.gamma_multiply(0.75));
        let n = txt(&p, b.min + vec2(i - 2.0 * s, i + 10.0 * s), Align2::LEFT_TOP, format!("{:.0}", now * 100.0), 50.0 * s, "", INK);
        txt(&p, pos2(n.right() + 3.0 * s, n.top() + 12.0 * s), Align2::LEFT_TOP, "%", 19.0 * s, "", INK.gamma_multiply(0.65));
        let bars = Rect::from_min_max(pos2(b.left() + i, n.bottom() + 6.0 * s), pos2(b.right() - i, b.bottom() - 62.0 * s));
        let k = 24;
        for j in 0..k {
            let v = self.cpu.len().checked_sub(k - j).map(|x| self.cpu[x]);
            let x = bars.left() + bars.width() * (j as f32 + 0.5) / k as f32;
            let h = bars.height() * (0.22 + 0.78 * v.unwrap_or(0.0));
            p.line_segment([pos2(x, bars.center().y - h / 2.0), pos2(x, bars.center().y + h / 2.0)], Stroke::new(2.6 * s, INK.gamma_multiply(if v.is_some() { 1.0 } else { 0.16 })));
        }
        txt(&p, b.left_bottom() + vec2(i, -36.0 * s), Align2::LEFT_BOTTOM, ui::size(self.mem.0), 17.0 * s, "medium", INK);
        txt(&p, b.left_bottom() + vec2(i, -18.0 * s), Align2::LEFT_BOTTOM, "memoria en uso", 12.0 * s, "", INK.gamma_multiply(0.75));
        let c = Rect::from_center_size(b.max - Vec2::splat(20.5 * s), Vec2::splat(41.0 * s));
        if round(ui, c, ic::ARROW_UP_RIGHT, "Abrir Recursos", LINEN, INK) || resp.clicked() { self.me("--recursos") }
        if self.ctl == Some(5) { self.halo(ui, b.shrink(5.0 * s), 30.0 * s) }
        }

        // calendario
        if !w_cal { return }
        let c = Rect::from_min_size(pos2(if w_sys { b.right() + gap } else { r.left() }, b.top()), vec2(small, bh));
        glass(&p, wall, scr, c, ra, 150, 1.0);
        let i = 18.0 * s;
        let (y, m0) = self.cal_month(&t);
        let title = { let m = M[m0 as usize - 1]; let m = m[..1].to_uppercase() + &m[1..]; if y == t.wYear as i32 { m } else { format!("{m} {y}") } };
        let tr = txt(&p, c.min + vec2(i + 2.0 * s, i), Align2::LEFT_TOP, title, 15.0 * s, "bold", Color32::WHITE);
        if self.cal.off != 0 && ui.interact(tr.expand(5.0), ui.id().with("hoy"), Sense::click()).on_hover_text("Volver a hoy").clicked() { self.cal.off = 0; self.cal.day = None }
        for (k, (icon, d, tip)) in [(ic::CARET_LEFT, -1, "Mes anterior"), (ic::CARET_RIGHT, 1, "Mes siguiente")].into_iter().enumerate() {
            let q = pos2(c.right() - i - (1 - k as i32) as f32 * 25.0 * s - 6.0 * s, tr.center().y);
            let resp = ui.interact(Rect::from_center_size(q, Vec2::splat(25.0 * s)), ui.id().with(tip), Sense::click()).on_hover_text(tip);
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
            if resp.hovered() { p.circle_filled(q, 12.0 * s, white(0.2)); }
            txt(&p, q, Align2::CENTER_CENTER, icon, 14.0 * s, "", Color32::WHITE);
            if resp.clicked() { self.cal.off += d; self.cal.day = None }
        }
        let (first, days) = month(y, m0);
        let g = Rect::from_min_max(c.min + vec2(i - 4.0 * s, i + 28.0 * s), c.max - vec2(i - 4.0 * s, i - 6.0 * s));
        let (cw, ch) = (g.width() / 7.0, g.height() / 7.0);
        let at = |col: i32, row: i32| g.min + vec2((col as f32 + 0.5) * cw, (row as f32 + 0.5) * ch);
        let fs = (ch * 0.62).min(12.5 * s);
        for (k, l) in ["L", "M", "M", "J", "V", "S", "D"].iter().enumerate() {
            txt(&p, at(k as i32, 0), Align2::CENTER_CENTER, l, fs * 0.94, "", white(0.7));
        }
        for d in 1..=days {
            let k = first + d - 1;
            let q = at(k % 7, 1 + k / 7);
            let today = d == t.wDay as i32 && self.cal.off == 0;
            let resp = ui.interact(Rect::from_center_size(q, vec2(cw, ch)), ui.id().with(("dia", d)), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{d} de {}", M[m0 as usize - 1])));
            let rad = (ch * 0.56).min(cw * 0.5);
            if today { p.circle_filled(q, rad, hot()); } else if resp.hovered() { p.circle_filled(q, rad, white(0.18)); }
            if self.cal.day == Some(d) { p.circle_stroke(q, rad + 1.0, Stroke::new(2.0 * s, if today { Color32::WHITE } else { hot() })); }
            txt(&p, q, Align2::CENTER_CENTER, d, fs, if today { "bold" } else { "medium" }, if today { ui::on(hot()) } else { white(if k % 7 > 4 { 0.68 } else { 1.0 }) });
            if self.cfg.notes.contains_key(&day_key(y, m0, d)) { p.circle_filled(q + vec2(0.0, rad * 0.82), 1.8 * s, if today { ui::on(hot()) } else { hot() }); }
            if resp.clicked() { self.cal.day = Some(d); self.open_note() }
        }
        if self.ctl == Some(6) && self.cal.day.is_none() { self.halo(ui, c.shrink(5.0 * s), 30.0 * s) }
    }

    /// (año, mes) que muestra el calendario
    fn cal_month(&self, t: &SYSTEMTIME) -> (i32, i32) {
        let n = t.wYear as i32 * 12 + t.wMonth as i32 - 1 + self.cal.off;
        (n.div_euclid(12), n.rem_euclid(12) + 1)
    }

    fn open_note(&mut self) {
        let (y, m) = self.cal_month(&local());
        if let Some(d) = self.cal.day { self.cal.note = Some(self.cfg.notes.get(&day_key(y, m, d)).cloned().unwrap_or_default()) }
    }

    fn note_view(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, s: f32) {
        let (Some(mut text), Some(d)) = (self.cal.note.clone(), self.cal.day) else { self.cal.note = None; return };
        let (y, m) = self.cal_month(&local());
        let r = Rect::from_center_size(scr.center() - vec2(0.0, 30.0 * s), vec2(440.0, 270.0) * s);
        Area::new(Id::new("nota")).order(Order::Foreground).fixed_pos(scr.min).show(ui.ctx(), |ui| {
            let back = ui.allocate_rect(scr, Sense::click());
            ui.painter().rect_filled(scr, 0, Color32::from_black_alpha(110));
            let p = ui.painter().clone();
            glass(&p, wall, scr, r, 30.0 * s, 105, 1.0);
            const M: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
            txt(&p, r.min + vec2(26.0, 20.0) * s, Align2::LEFT_TOP, format!("{d} de {} de {y}", M[m as usize - 1]), 24.0 * s, "title", Color32::WHITE);
            let e = ui.put(Rect::from_min_max(r.min + vec2(20.0, 62.0) * s, r.max - vec2(20.0, 50.0) * s),
                TextEdit::multiline(&mut text).id(Id::new("nota-texto")).font(FontId::new(16.0 * s, fam(""))).text_color(Color32::WHITE).background_color(white(0.08)).hint_text(RichText::new("Escribí una nota para este día").color(white(0.6))).margin(Margin::same(10)).char_limit(500));
            if !e.has_focus() { e.request_focus() }
            txt(&p, r.left_bottom() + vec2(26.0, -20.0) * s, Align2::LEFT_BOTTOM, "Se guarda sola. Esc cierra.", 12.5 * s, "", white(0.7));
            if e.changed() {
                let k = day_key(y, m, d);
                if text.trim().is_empty() { self.cfg.notes.remove(&k); } else { self.cfg.notes.insert(k, text.clone()); }
                self.cal.note = Some(text);
                self.save();
            }
            if back.clicked() || ui.input(|i| i.key_pressed(Key::Escape)) { self.cal.note = None }
        });
    }

    /// Halo de foco del teclado.
    fn halo(&self, ui: &Ui, r: Rect, rad: f32) {
        ui.painter().rect_stroke(r, rad.min(r.height() / 2.0) as u8, Stroke::new(3.0_f32, hot()), StrokeKind::Middle);
    }

    fn act(&mut self, k: usize) {
        match k {
            0 => self.me(""),
            1 => self.me("--ajustes"),
            2 | 5 => self.me("--recursos"),
            3 => { self.power = Some(None); self.psel = 0 }
            4 => self.run("ms-clock:".into(), String::new(), ""),
            7 => self.panel = Some(Panel::Preguntar { text: String::new(), busy: false, done: None, err: None }),
            8 => self.panel = Some(Panel::Nuevo { text: String::new(), busy: false, draft: None, mio: false, edit: None, err: None }),
            _ => { self.cal.day = Some(if self.cal.off == 0 { local().wDay as i32 } else { 1 }) }
        }
    }

    // ───── cabecera y pie ─────

    fn top(&mut self, ui: &mut Ui, r: Rect, s: f32) {
        let p = ui.painter().clone();
        // lo que se escribe pasa a ser el título
        let ask = self.typing && self.q.is_empty();
        let t = if ask { "Buscar apps".to_string() } else if self.q.is_empty() { "Apps".to_string() } else { self.q.clone() };
        let room = r.width() - 330.0 * s;
        let g = ui::elide(ui, &t, FontId::new(54.0 * s, fam("title")), if ask { white(0.55) } else { Color32::WHITE }, room, 1, false);
        let at = r.min + vec2(0.0, -4.0 * s);
        if ask { p.galley(at, g.clone(), white(0.55)) } else { shadow_galley(&p, at, &g, s) }
        if (ask || !self.q.is_empty()) && self.born.elapsed().as_millis() / 530 % 2 == 0 {
            let x = if ask { at.x - 7.0 * s } else { at.x + g.size().x + 5.0 * s };
            p.line_segment([pos2(x, at.y + 12.0 * s), pos2(x, at.y + g.size().y - 8.0 * s)], Stroke::new(2.5 * s, hot()));
        }
        if ask || !self.q.is_empty() { ui.ctx().request_repaint_after(Duration::from_millis(270)) }

        // píldora encadenada
        let h = 52.0 * s;
        let (w1, w2, cr) = (124.0 * s, 132.0 * s, 28.0 * s);
        let y = r.top() + 28.0 * s;
        let right = Rect::from_min_max(pos2(r.right() - w2, y - h / 2.0), pos2(r.right(), y + h / 2.0));
        let cx = right.left() - cr + 3.0 * s;
        let left = Rect::from_min_max(pos2(cx - cr + 3.0 * s - w1, y - h / 2.0), pos2(cx - cr + 3.0 * s, y + h / 2.0));
        p.rect_filled(left, (h / 2.0) as u8, INK);
        p.rect_filled(right, (h / 2.0) as u8, INK);
        p.rect_filled(Rect::from_center_size(pos2(cx, y), vec2(cr * 2.6, 15.0 * s)), 0, INK);
        p.circle_filled(pos2(cx, y), cr, INK);
        let mut go = 0;
        for (k, (rc, icon, t)) in [(left, ic::FOLDER, "Archivos"), (right, ic::CHART_BAR, "Recursos")].into_iter().enumerate() {
            let resp = ui.interact(rc, ui.id().with(("nav", k)), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t));
            let c = pos2(rc.left() + h / 2.0, y);
            p.circle_filled(c, h * 0.38, white(if resp.hovered() { 0.26 } else { 0.11 }));
            txt(&p, c, Align2::CENTER_CENTER, icon, 17.0 * s, "", Color32::WHITE);
            txt(&p, pos2(c.x + h * 0.5, y), Align2::LEFT_CENTER, t, 14.5 * s, "", Color32::WHITE);
            if resp.clicked() { go = k + 1 }
        }
        if round(ui, Rect::from_center_size(pos2(cx, y), Vec2::splat(cr * 1.62)), ic::SLIDERS_HORIZONTAL, "Ajustes de eterDesk", hot(), ui::on(hot())) { go = 3 }
        match self.ctl {
            Some(0) => self.halo(ui, left.expand(4.0 * s), h),
            Some(1) => self.halo(ui, Rect::from_center_size(pos2(cx, y), Vec2::splat(cr * 2.3)), h),
            Some(2) => self.halo(ui, right.expand(4.0 * s), h),
            _ => {}
        }
        match go { 1 => self.act(0), 2 => self.act(2), 3 => self.act(1), _ => {} }
    }

    fn bottom(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, r: Rect, s: f32) {
        let p = ui.painter().clone();
        let c = Rect::from_center_size(pos2(r.center().x - 48.0 * s, r.bottom() - 21.0 * s), vec2(if self.q.is_empty() { 138.0 } else { 232.0 } * s, 40.0 * s));
        // preguntar a los archivos, al lado del buscador
        let a = Rect::from_center_size(pos2(c.right() + 28.0 * s, c.center().y), Vec2::splat(40.0 * s));
        glass(&p, wall, scr, a, 20.0 * s, 165, 1.0);
        if round(ui, a.shrink(4.0 * s), ic::SPARKLE, "Preguntar a mis archivos (Ctrl + Enter)", Color32::TRANSPARENT, Color32::WHITE) { if self.q.trim().is_empty() { self.act(7) } else { self.preguntar(self.q.clone()) } }
        if self.ctl == Some(7) { self.halo(ui, a.expand(3.0 * s), 24.0 * s) }
        let a = a.translate(vec2(48.0 * s, 0.0));
        glass(&p, wall, scr, a, 20.0 * s, 165, 1.0);
        if round(ui, a.shrink(4.0 * s), ic::PLUS, "Agregar un widget", Color32::TRANSPARENT, Color32::WHITE) { self.act(8) }
        if self.ctl == Some(8) { self.halo(ui, a.expand(3.0 * s), 24.0 * s) }
        glass(&p, wall, scr, c, 20.0 * s, 165, 1.0);
        let t = if self.q.is_empty() { "Buscar" } else if self.q.trim().contains(' ') { "Enter abre o pregunta" } else { "Enter abre · Esc borra" };
        let g = ui::elide(ui, &format!("{}  {t}", ic::MAGNIFYING_GLASS), FontId::new(14.5 * s, fam("medium")), Color32::WHITE, 300.0 * s, 1, false);
        p.galley(c.center() - g.size() / 2.0, g, Color32::WHITE);
        let b = ui.interact(c, ui.id().with("buscar"), Sense::click()).on_hover_text("También podés escribir directamente");
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Buscar"));
        if b.clicked() { self.typing = true; self.sel = None; self.ctl = None }
        let n = self.pages(self.per());
        if self.q.is_empty() && n > 1 && n < 20 {
            for k in 0..n {
                let q = pos2(r.center().x + (k as f32 - (n - 1) as f32 / 2.0) * 17.0 * s, r.bottom() - 57.0 * s);
                let rc = Rect::from_center_size(q, vec2(17.0, 20.0) * s);
                if k == self.page { p.circle_filled(q, 3.8 * s, Color32::WHITE); } else { p.circle_stroke(q, 3.3 * s, Stroke::new(1.3_f32, Color32::WHITE.gamma_multiply(0.75))); }
                if ui.interact(rc, ui.id().with(("pag", k)), Sense::click()).clicked() { self.page = k }
            }
        }
    }

    // ───── asistente ─────

    fn preguntar(&mut self, q: String) {
        let q = q.trim().to_string();
        if q.is_empty() { return }
        self.job += 1;
        self.panel = Some(Panel::Preguntar { text: q.clone(), busy: true, done: None, err: None });
        self.q.clear();
        self.typing = false;
        let (j, t, c) = (self.job, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = rag::ask(&IaCfg::load(), &Index::load(), &q);
            let _ = t.send(Msg::Answer(j, q, r));
            c.request_repaint();
        });
    }

    fn crear(&mut self, ask: String, from: Option<Spec>) {
        self.job += 1;
        let (j, t, c, d) = (self.job, self.tx.clone(), self.ctx.clone(), { let t = local(); day_key(t.wYear as i32, t.wMonth as i32, t.wDay as i32) });
        std::thread::spawn(move || {
            let r = widgets::create(&IaCfg::load(), &ask, from.as_ref(), &d);
            let _ = t.send(Msg::Draft(j, r));
            c.request_repaint();
        });
    }

    fn panel_view(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, s: f32) {
        let Some(mut pn) = self.panel.take() else { return };
        let ia = IaCfg::load();
        let nuevo = matches!(pn, Panel::Nuevo { .. });
        let r = Rect::from_center_size(scr.center() - vec2(0.0, 24.0 * s), vec2(860.0, 560.0) * s);
        let (mut keep, mut next) = (true, None);
        let v = ui::curva(*self.panel_at.get_or_insert(Instant::now()), 0.0, 0.36);
        ui::escalar(ui.ctx(), LayerId::new(Order::Foreground, Id::new("asistente")), r.center(), 0.9 + 0.1 * v);
        if v != 1.0 { ui.ctx().request_repaint() }
        Area::new(Id::new("asistente")).order(Order::Foreground).fixed_pos(scr.min).show(ui.ctx(), |ui| {
            let back = ui.allocate_rect(scr, Sense::click());
            ui.multiply_opacity((v * 1.5).clamp(0.0, 1.0));
            ui.painter().with_clip_rect(scr.expand(400.0)).rect_filled(scr.expand(300.0), 0, Color32::from_black_alpha(130));
            let p = ui.painter().clone();
            p.rect_filled(r, (34.0 * s) as u8, Color32::from_rgb(24, 23, 23));
            p.rect_stroke(r, (34.0 * s) as u8, Stroke::new(1.0_f32, white(0.16)), StrokeKind::Inside);
            ui.interact(r, Id::new("asistente-fondo"), Sense::click());
            let i = 30.0 * s;
            txt(&p, r.min + vec2(i, i - 6.0 * s), Align2::LEFT_TOP, if nuevo { if matches!(&pn, Panel::Nuevo { edit: Some(_), .. }) { "Cambiar widget" } else { "Widget nuevo" } } else { "Preguntar a mis archivos" }, 30.0 * s, "title", Color32::WHITE);
            if round(ui, Rect::from_center_size(pos2(r.right() - i - 10.0 * s, r.top() + i + 12.0 * s), Vec2::splat(40.0 * s)), ic::X, "Cerrar", white(0.14), Color32::WHITE) { keep = false }
            // línea para escribir
            let line = Rect::from_min_size(r.min + vec2(i, i + 48.0 * s), vec2(r.width() - i * 2.0, 50.0 * s));
            p.rect_filled(line, (25.0 * s) as u8, white(0.09));
            let pn2 = match &pn { Panel::Nuevo { mio, draft, busy, .. } => (*mio && draft.is_some() && ia.on() && !busy, draft.is_some()), _ => (false, false) };
            let (text, busy) = match &mut pn { Panel::Nuevo { text, busy, .. } | Panel::Preguntar { text, busy, .. } => (text, *busy) };
            let otra = matches!(&pn2, (true, _));
            let lista = matches!(&pn2, (_, true));
            let hint = if otra { "Pedí un cambio, o Enter para guardarlo" } else if !nuevo { "¿Cuándo vence el contrato? ¿Qué anoté sobre…?" } else if !ia.on() { "Para crear los tuyos, elegí un modelo en Ajustes" } else { "El clima de Rosario con mínima y máxima, cuenta regresiva a…" };
            let bw = 122.0 * s;
            let e = ui.put(Rect::from_min_max(line.min + vec2(20.0 * s, 8.0 * s), line.max - vec2(bw + 10.0 * s, 8.0 * s)), TextEdit::singleline(text).id(Id::new("asistente-texto")).font(FontId::new(17.0 * s, fam(""))).text_color(Color32::WHITE).hint_text(RichText::new(hint).color(white(0.55))).frame(false).vertical_align(Align::Center).char_limit(400));
            // primero leer Enter: volver a pedir el foco borra la marca de que se perdió
            let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.memory(|m| m.focused().is_none()) { e.request_focus() }
            let b = Rect::from_min_max(pos2(line.right() - bw - 4.0 * s, line.top() + 4.0 * s), line.max - Vec2::splat(4.0 * s));
            let off = nuevo && !ia.on();
            let label = if off { "Ajustes" } else if otra { "Cambiar" } else if nuevo { "Crear" } else { "Preguntar" };
            let q = ui.interact(b, Id::new("asistente-ir"), Sense::click());
            q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !busy, label));
            p.rect_filled(b, (21.0 * s) as u8, if busy { white(0.12) } else { hot() });
            if busy { ui.put(Rect::from_center_size(b.center(), Vec2::splat(20.0 * s)), Spinner::new().color(Color32::WHITE)); } else { txt(&p, b.center(), Align2::CENTER_CENTER, label, 15.0 * s, "medium", ui::on(hot())); }
            if (enter || q.clicked()) && !busy { if enter && lista && text.trim().is_empty() { next = Some(1) } else if off { next = Some(2) } else if !text.trim().is_empty() { next = Some(0) } }
            let area = Rect::from_min_max(pos2(r.left() + i, line.bottom() + 22.0 * s), r.max - vec2(i, i - 4.0 * s));
            match &mut pn {
                Panel::Nuevo { draft, err, busy, edit, mio, .. } => {
                    let lw = 300.0 * s;
                    let right = Rect::from_min_max(pos2(area.left() + lw + 26.0 * s, area.top()), area.max);
                    if edit.is_none() {
                        txt(&p, area.min, Align2::LEFT_TOP, "Listos para usar", 13.5 * s, "", white(0.65));
                        for (k, g) in widgets::gallery().into_iter().enumerate() {
                            let c = Rect::from_min_size(area.min + vec2(0.0, 26.0 * s + k as f32 * 49.0 * s), vec2(lw, 43.0 * s));
                            let q = ui.interact(c, Id::new(("galeria", k)), Sense::click());
                            q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &g.titulo));
                            let on = draft.as_ref().is_some_and(|d| d.spec == g);
                            p.rect_filled(c, (15.0 * s) as u8, white(if on { 0.20 } else if q.hovered() { 0.14 } else { 0.07 }));
                            txt(&p, c.left_center() + vec2(16.0 * s, 0.0), Align2::LEFT_CENTER, &g.titulo, 15.0 * s, "", Color32::WHITE);
                            txt(&p, c.right_center() - vec2(16.0 * s, 0.0), Align2::RIGHT_CENTER, if g.fuente.is_empty() { "" } else { ic::GLOBE }, 15.0 * s, "", white(0.6));
                            if q.clicked() && !*busy { *draft = Some(Widget { spec: g, ..Default::default() }); *mio = false; *err = None }
                        }
                    } else {
                        let g = ui::elide(ui, "Escribí qué querés cambiar. Por ejemplo: «hacelo ancho y agregá la humedad».", FontId::new(14.5 * s, fam("")), white(0.72), lw, 5, false);
                        p.galley(area.min, g, Color32::WHITE);
                    }
                    if *busy {
                        txt(&p, right.center(), Align2::CENTER_CENTER, if ia.local() { "Armando el widget. La primera vez tarda más, porque carga el modelo." } else { "Armando el widget…" }, 14.0 * s, "", white(0.75));
                    } else if let Some(w) = draft {
                        let (cols, h) = widgets::units(&w.spec);
                        let su = 200.0 * s;
                        let z = vec2(if cols == 2 { su * 2.0 + 16.0 * s } else { su }, su * 1.12 * h);
                        let z = z * (right.width() / z.x).min((right.height() - 66.0 * s) / z.y).min(1.0);
                        let c = Rect::from_center_size(pos2(right.center().x, right.top() + (right.height() - 66.0 * s) / 2.0), z);
                        self.h.fetch(&w.spec);
                        self.h.plate(ui, wall, scr, c, &w.spec.color, s);
                        if w.spec.color == "negro" { p.rect_stroke(c, (30.0 * s) as u8, Stroke::new(1.0_f32, white(0.16)), StrokeKind::Inside); }
                        self.h.paint(ui, c, w, s, false);
                        let note = if w.spec.fuente.is_empty() { "No usa internet".to_string() } else { format!("Lee datos de {}", widgets::host(&w.spec.fuente)) };
                        txt(&p, pos2(right.left(), right.bottom() - 21.0 * s), Align2::LEFT_CENTER, note, 13.0 * s, "", white(0.65));
                        let b = Rect::from_min_size(pos2(right.right() - 140.0 * s, right.bottom() - 42.0 * s), vec2(140.0, 42.0) * s);
                        let q = ui.interact(b, Id::new("agregar-widget"), Sense::click());
                        let t = if edit.is_some() { "Guardar" } else { "Agregar" };
                        q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t));
                        p.rect_filled(b, (21.0 * s) as u8, if q.hovered() { Color32::WHITE } else { LINEN });
                        txt(&p, b.center(), Align2::CENTER_CENTER, t, 15.0 * s, "medium", INK);
                        if q.clicked() { next = Some(1) }
                    } else if err.is_none() { txt(&p, right.center(), Align2::CENTER_CENTER, "Acá ves cómo queda antes de agregarlo", 14.0 * s, "", white(0.5)); }
                    if let Some(e) = err.as_ref().filter(|_| !*busy) {
                        let g = ui::elide(ui, e, FontId::new(14.0 * s, fam("")), Color32::from_rgb(255, 150, 130), right.width() - 156.0 * s, 3, false);
                        p.galley(if draft.is_some() { right.left_bottom() - vec2(0.0, 34.0 * s + g.size().y) } else { right.min }, g, Color32::WHITE);
                    }
                }
                Panel::Preguntar { done, err, busy, .. } => {
                    if *busy { txt(&p, area.min, Align2::LEFT_TOP, if ia.on() { "Buscando en tus archivos y pensando la respuesta…" } else { "Buscando…" }, 15.0 * s, "", white(0.75)); }
                    else if let Some(e) = err {
                        let g = ui::elide(ui, e, FontId::new(15.0 * s, fam("")), Color32::from_rgb(255, 150, 130), area.width(), 4, false);
                        p.galley(area.min, g, Color32::WHITE);
                    } else if let Some((_, a)) = done {
                        let mut c = ui.new_child(UiBuilder::new().max_rect(area));
                        ScrollArea::vertical().auto_shrink(false).show(&mut c, |ui| {
                            ui.set_width(area.width() - 10.0);
                            if let Some(t) = &a.text { ui.add(Label::new(RichText::new(t).size(16.5 * s).color(Color32::WHITE).line_height(Some(25.0 * s))).selectable(true).wrap()); ui.add_space(16.0 * s); }
                            if a.hits.is_empty() && a.text.is_none() { ui.label(RichText::new("No encontré nada parecido en las carpetas elegidas.").size(15.0 * s).color(Color32::WHITE)); }
                            for (k, h) in a.hits.iter().enumerate() {
                                let (c, q) = ui.allocate_exact_size(vec2(area.width() - 12.0, 58.0 * s), Sense::click());
                                let name = h.path.file_name().unwrap_or_default().to_string_lossy();
                                q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
                                let p = ui.painter();
                                p.rect_filled(c, (15.0 * s) as u8, white(if q.hovered() { 0.15 } else { 0.07 }));
                                let g = ui::elide(ui, &format!("{}   {name}", k + 1), FontId::new(14.5 * s, fam("medium")), Color32::WHITE, c.width() - 32.0 * s, 1, false);
                                p.galley(c.min + vec2(16.0, 9.0) * s, g, Color32::WHITE);
                                let g = ui::elide(ui, &h.text.replace('\n', " "), FontId::new(12.5 * s, fam("")), white(0.62), c.width() - 32.0 * s, 1, false);
                                p.galley(c.min + vec2(16.0, 32.0) * s, g, Color32::WHITE);
                                if q.on_hover_text(h.path.display().to_string()).clicked() { self.run(h.path.display().to_string(), String::new(), "") }
                                ui.add_space(6.0 * s);
                            }
                        });
                    } else {
                        let t = if Index::stamp().is_none() || ia.folders.is_empty() { "Todavía no elegiste carpetas. En Ajustes > IA decidís cuáles se pueden leer." } else if !ia.on() { "Sin un modelo elegido, muestra los fragmentos que coinciden. Con uno, te responde." } else if ia.local() { "Usa un modelo en tu PC: nada sale de acá." } else { "Los fragmentos que encuentre se envían al modelo que elegiste." };
                        let g = ui::elide(ui, t, FontId::new(15.0 * s, fam("")), white(0.7), area.width(), 3, false);
                        p.galley(area.min, g, Color32::WHITE);
                        if ia.folders.is_empty() {
                            let b = Rect::from_min_size(area.min + vec2(0.0, 40.0 * s), vec2(170.0, 42.0) * s);
                            let q = ui.interact(b, Id::new("elegir-carpetas"), Sense::click());
                            q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Elegir carpetas"));
                            p.rect_filled(b, (21.0 * s) as u8, if q.hovered() { Color32::WHITE } else { LINEN });
                            txt(&p, b.center(), Align2::CENTER_CENTER, "Elegir carpetas", 15.0 * s, "medium", INK);
                            if q.clicked() { next = Some(2) }
                        }
                    }
                }
            }
            if back.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { keep = false }
        });
        match (next, &mut pn) {
            (Some(2), _) => return self.me("--ajustes ia"),
            (Some(0), Panel::Preguntar { text, .. }) => return self.preguntar(text.clone()),
            (Some(0), Panel::Nuevo { text, busy, draft, mio, err, .. }) => {
                *busy = true;
                *err = None;
                // uno propio se sigue cambiando; elegir uno de la lista y escribir crea otro
                let from = if *mio { draft.as_ref().map(|d| d.spec.clone()) } else { None };
                let t = text.clone();
                self.crear(t, from);
            }
            (Some(1), Panel::Nuevo { draft: Some(w), edit, .. }) => {
                let mut w = w.clone();
                match edit.and_then(|id| self.board.iter().position(|x| x.id == id)) {
                    Some(k) => { w.hechas.clear(); self.board[k] = w }
                    None => { w.id = self.board.iter().map(|x| x.id).max().unwrap_or(0) + 1; self.board.push(w) }
                }
                self.save_board();
                keep = false;
            }
            _ => {}
        }
        if keep { self.panel = Some(pn) } else { self.job += 1 }
    }

    fn pages(&self, per: usize) -> usize {
        self.cfg.slots.len().div_ceil(per).max(1)
    }

    // ───── grilla ─────

    fn grid(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, r: Rect, s: f32, bg: &Response) {
        #[allow(non_snake_case)]
        let (C, R) = (self.tema.cols, self.tema.rows);
        let per = C * R;
        let cell = vec2(r.width() / C as f32, r.height() / R as f32);
        let pl = (cell.y - 34.0 * s).min(cell.x * 0.66).min(92.0 * s) * self.tema.icon.min(1.0 + (self.tema.icon - 1.0) * 0.6);
        let pl = pl.min(cell.y - 30.0 * s).min(cell.x * 0.8);

        if !self.q.is_empty() {
            let v = self.results();
            if v.is_empty() {
                txt(ui.painter(), r.min + vec2(0.0, 20.0 * s), Align2::LEFT_TOP, if self.loaded { "No hay apps con ese nombre." } else { "Cargando apps…" }, 17.0 * s, "", Color32::WHITE);
                let web = format!("{}  Buscar en la web", ic::GLOBE);
                let g = ui::elide(ui, &web, FontId::new(15.0 * s, fam("medium")), INK, 400.0, 1, false);
                let b = Rect::from_min_size(r.min + vec2(0.0, 62.0 * s), g.size() + vec2(36.0, 22.0) * s);
                let resp = ui.interact(b, ui.id().with("web"), Sense::click());
                ui.painter().rect_filled(b, (b.height() / 2.0) as u8, if resp.hovered() { Color32::WHITE } else { LINEN });
                ui.painter().galley(b.min + vec2(18.0, 11.0) * s, g, INK);
                if resp.clicked() && self.loaded { let u = web_url(&self.q); self.run(u, String::new(), "") }
                let g = ui::elide(ui, &format!("{}  Preguntar a mis archivos", ic::SPARKLE), FontId::new(15.0 * s, fam("medium")), ui::on(hot()), 400.0, 1, false);
                let b = Rect::from_min_size(pos2(b.right() + 12.0 * s, b.top()), g.size() + vec2(36.0, 22.0) * s);
                let q = ui.interact(b, ui.id().with("preguntar"), Sense::click());
                ui.painter().rect_filled(b, (b.height() / 2.0) as u8, hot());
                ui.painter().galley(b.min + vec2(18.0, 11.0) * s, g, INK);
                if q.clicked() { self.preguntar(self.q.clone()) }
                return;
            }
            for (k, id) in v.iter().take(per).enumerate() {
                let c = Rect::from_min_size(r.min + vec2((k % C) as f32 * cell.x, (k / C) as f32 * cell.y), cell);
                self.tile(ui, wall, scr, c, pl, s, &Slot::App(id.clone()), None, self.sel.unwrap_or(0) == k, false);
            }
            return;
        }

        // pasar de página: rueda, arrastrar el fondo o llevar un ícono al borde
        let n = self.pages(per);
        if self.folder.is_none() && self.power.is_none() && self.panel.is_none() && ui.rect_contains_pointer(r.expand(40.0 * s)) {
            let d = ui.input(|i| { let d = i.raw_scroll_delta; if d.x.abs() > d.y.abs() { d.x } else { d.y } });
            self.wheel = if d == 0.0 { self.wheel * 0.8 } else { self.wheel + d };
            if self.wheel.abs() > 30.0 && self.flipped.elapsed().as_millis() > 240 {
                self.page = if self.wheel < 0.0 { (self.page + 1).min(n - 1) } else { self.page.saturating_sub(1) };
                self.wheel = 0.0;
                self.flipped = Instant::now();
            }
            if bg.drag_stopped() {
                let d = ui.input(|i| i.pointer.press_origin().zip(i.pointer.latest_pos()).map_or(0.0, |(a, b)| b.x - a.x));
                if d < -60.0 { self.page = (self.page + 1).min(n - 1) } else if d > 60.0 { self.page = self.page.saturating_sub(1) }
            }
        }
        self.page = self.page.min(n - 1);
        let to = self.page as f32;
        if (self.page_at - to).abs() > 0.002 {
            let dt = ui.input(|i| i.stable_dt).min(0.05);
            self.page_at += (to - self.page_at) * (1.0 - (-dt * 14.0).exp());
            if !self.tema.anim { self.page_at = to }
            ui.ctx().request_repaint();
        } else { self.page_at = to }

        let mouse = ui.input(|i| i.pointer.latest_pos());
        let drop = self.drag.zip(mouse).and_then(|(src, m)| {
            if self.folder.is_some() || !r.expand(24.0 * s).contains(m) { return None }
            let (c, q) = (((m.x - r.left()) / cell.x).clamp(0.0, C as f32 - 0.01), ((m.y - r.top()) / cell.y).clamp(0.0, R as f32 - 0.01));
            let k = self.page * per + q as usize * C + c as usize;
            let mid = c.fract();
            let is_app = match src { Src::Slot(i) => matches!(self.cfg.slots.get(i), Some(Slot::App(_))), _ => true };
            if k < self.cfg.slots.len() && is_app && src != Src::Slot(k) && (0.27..0.73).contains(&mid) { Some(Drop::Merge(k)) }
            else { Some(Drop::Insert((k + (mid > 0.5) as usize).min(self.cfg.slots.len()))) }
        });
        if let (Some(_), Some(m)) = (self.drag, mouse) {
            if self.flipped.elapsed().as_millis() > 650 {
                if m.x > r.right() + 8.0 * s && self.page + 1 < n { self.page += 1; self.flipped = Instant::now() }
                else if m.x < r.left() - 8.0 * s && self.page > 0 { self.page -= 1; self.flipped = Instant::now() }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }

        let slots = self.cfg.slots.clone();
        for (k, slot) in slots.iter().enumerate() {
            let off = (k / per) as f32 - self.page_at;
            if off.abs() >= 0.98 { continue }
            let j = k % per;
            let c = Rect::from_min_size(r.min + vec2((j % C) as f32 * cell.x + off * r.width(), (j / C) as f32 * cell.y), cell);
            ui.scope(|ui| {
                ui.multiply_opacity(((1.0 - off.abs() * 1.35).clamp(0.0, 1.0)) * if self.drag == Some(Src::Slot(k)) { 0.25 } else { 1.0 });
                self.tile(ui, wall, scr, c, pl, s, slot, Some(k), false, drop == Some(Drop::Merge(k)));
            });
        }
        // el halo viaja de una app a otra en vez de saltar
        if let Some(k) = self.sel.filter(|k| k / per == self.page && self.ctl.is_none()) {
            let j = k % per;
            let to = pos2(r.left() + ((j % C) as f32 + 0.5) * cell.x, r.top() + (j / C) as f32 * cell.y + 4.0 * s + pl / 2.0);
            let t = if self.tema.anim { 0.11 } else { 0.0 };
            let q = pos2(ui.ctx().animate_value_with_time(Id::new("hx"), to.x, t), ui.ctx().animate_value_with_time(Id::new("hy"), to.y, t));
            self.halo(ui, Rect::from_center_size(q, Vec2::splat(pl + 11.0 * s)), pl * 0.33);
        }
        if let Some(Drop::Insert(k)) = drop {
            let j = k.saturating_sub(self.page * per).min(per);
            let (cx, cy) = if j == per { (C, R - 1) } else { (j % C, j / C) };
            let (x, y) = (r.left() + cx as f32 * cell.x, r.top() + cy as f32 * cell.y);
            ui.painter().line_segment([pos2(x, y + 6.0 * s), pos2(x, y + pl)], Stroke::new(3.0 * s, hot()));
        }
        if !self.loaded { ui.put(Rect::from_center_size(r.center(), Vec2::splat(30.0)), Spinner::new()); }

        if let (Some(src), Some(m)) = (self.drag, mouse) {
            let id = match src { Src::Slot(i) => match self.cfg.slots.get(i) { Some(Slot::App(a)) => Some(a.clone()), _ => None }, Src::InFolder(i, j) => match self.cfg.slots.get(i) { Some(Slot::Folder { apps, .. }) => apps.get(j).cloned(), _ => None } };
            let g = Rect::from_center_size(m, Vec2::splat(pl * 1.08));
            let p = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::new("fantasma")));
            glass(&p, wall, scr, g, pl * 0.27, 205, 0.95);
            match &id { Some(id) => self.app_icon(&p, id, g), None => { txt(&p, m, Align2::CENTER_CENTER, ic::FOLDER, pl * 0.4, "", Color32::WHITE); } }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.drag = None;
                if let Some(d) = drop { self.apply(src, d) }
            }
        }
    }

    fn apply(&mut self, src: Src, d: Drop) {
        let s = &mut self.cfg.slots;
        let (item, mut gone) = match src {
            Src::Slot(i) if i < s.len() => (s[i].clone(), Some(i)),
            Src::InFolder(i, j) => match s.get_mut(i) {
                Some(Slot::Folder { apps, .. }) if j < apps.len() => (Slot::App(apps.remove(j)), None),
                _ => return,
            },
            _ => return,
        };
        match d {
            Drop::Merge(k) => {
                let Slot::App(a) = item else { return };
                match &mut s[k] {
                    Slot::Folder { apps, .. } => apps.push(a),
                    Slot::App(b) => { let b = b.clone(); s[k] = Slot::Folder { name: "Carpeta".into(), apps: vec![b, a] } }
                }
            }
            Drop::Insert(k) => {
                s.insert(k, item);
                if let Some(i) = &mut gone { if *i >= k { *i += 1 } }
            }
        }
        if let Some(i) = gone { s.remove(i); }
        self.tidy();
    }

    /// Una carpeta con una sola app deja de ser carpeta.
    fn tidy(&mut self) {
        self.cfg.slots.retain(|s| !matches!(s, Slot::Folder { apps, .. } if apps.is_empty()));
        for s in &mut self.cfg.slots {
            if let Slot::Folder { apps, .. } = s { if apps.len() == 1 { *s = Slot::App(apps[0].clone()) } }
        }
        self.save();
    }

    fn app_icon(&mut self, p: &Painter, id: &str, r: Rect) {
        // el del acceso directo, no el del programa: Gmail o YouTube instalados desde el navegador tienen el suyo
        match self.icons.app(&format!("{id}|{}{:?}", self.tema.propios, self.tema.accent), &self.apps.get(id).and_then(|a| a.exe.clone()).filter(|e| self.tema.propios && eterdesk::dibujo::para(e).is_some()).unwrap_or(id.into()), Estilo::from(self.tema.icons)) {
            Some(t) => { p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
            None => {
                let l = self.apps.get(id).and_then(|a| a.name.chars().next()).unwrap_or(' ');
                txt(p, r.center(), Align2::CENTER_CENTER, l.to_uppercase(), r.height() * 0.42, "medium", white(0.8));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tile(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, c: Rect, pl: f32, s: f32, slot: &Slot, idx: Option<usize>, sel: bool, target: bool) {
        let b = Rect::from_center_size(pos2(c.center().x, c.top() + 4.0 * s + pl / 2.0), Vec2::splat(pl));
        let hit = Rect::from_min_max(b.min - Vec2::splat(4.0), b.max + vec2(4.0, 26.0 * s));
        let (id, label) = match slot {
            Slot::App(a) => (a.clone(), self.apps.get(a).map(|a| a.name.clone()).unwrap_or_default()),
            Slot::Folder { name, .. } => (format!("carpeta{}", idx.unwrap_or(0)), name.clone()),
        };
        let resp = ui.interact(hit, Id::new(("tile", &id, idx.is_some())), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
        let t = ui.ctx().animate_bool_with_time(resp.id.with("h"), (resp.hovered() || target) && self.drag.is_none() || target, 0.12);
        // al abrir, el ícono crece y se desvanece junto con el resto
        let go = self.launched.as_ref().filter(|(l, _)| *l == id).map_or(0.0, |(_, t)| (t.elapsed().as_secs_f32() / 0.13).min(1.0));
        // entrada en cascada, desde el centro de la pantalla hacia afuera
        let lejos = (c.center() - scr.center()).length() / scr.width();
        let entra = ui::curva(self.born, 0.02 + lejos * 0.22, 0.42);
        let b2 = b.expand(pl * (0.045 * t + 0.35 * go - 0.22 * (1.0 - entra)));
        let p = ui.painter().clone();
        // la placa ya trae su fondo: el vidrio queda para las carpetas y los otros estilos
        let solid = self.tema.icons == 0 && matches!(slot, Slot::App(_));
        if solid { for k in 1..4 { p.rect_filled(b2.translate(vec2(0.0, 1.5 * k as f32 * s)).expand(k as f32 * 0.8), (pl * 0.27) as u8, Color32::from_black_alpha(22)); } }
        else { glass(&p, wall, scr, b2, pl * 0.27, 200, 1.0); p.rect_filled(b2, (pl * 0.27) as u8, white(0.11 + 0.10 * t)); }
        if sel || target { p.rect_stroke(b2.expand(4.0), (pl * 0.31) as u8, Stroke::new(2.0 * s, hot()), StrokeKind::Middle); }
        match slot {
            Slot::App(a) => self.app_icon(&p, a, b2),
            Slot::Folder { apps, .. } => {
                let q = b2.shrink(pl * 0.13);
                let z = q.width() / 3.0;
                for (k, a) in apps.iter().take(9).enumerate() {
                    self.app_icon(&p, a, Rect::from_min_size(q.min + vec2((k % 3) as f32 * z, (k / 3) as f32 * z), Vec2::splat(z)).shrink(z * 0.08));
                }
            }
        }
        let g = ui::elide(ui, &label, FontId::new(13.0 * s, fam("medium")), Color32::WHITE, (c.width() - 8.0 * s).min(pl * 1.75), 1, true);
        shadow_galley(&p, pos2(c.center().x, b.bottom() + 7.0 * s), &g, s);

        if resp.drag_started_by(PointerButton::Primary) { if let Some(i) = idx { self.drag = Some(Src::Slot(i)); self.flipped = Instant::now() } }
        if resp.clicked() {
            match slot { Slot::App(a) => self.launch(a), Slot::Folder { name, .. } => { self.folder = idx.map(|i| (i, name.clone())); self.carpeta = (b2, Instant::now(), None); self.fsel = usize::MAX } }
        }
        if let Slot::App(a) = slot { self.app_menu(&resp, a, None) }
    }

    fn app_menu(&mut self, resp: &Response, id: &str, folder: Option<(usize, usize)>) {
        resp.context_menu(|ui| {
            ui.set_min_width(190.0);
            let Some(a) = self.apps.get(id).cloned() else { return };
            let mut b = |icon: &str, t: &str| { let r = ui.button(format!("{icon}  {t}")).clicked(); if r { ui.close_menu() } r };
            if b(ic::ARROW_SQUARE_OUT, "Abrir") { self.launch(id) }
            if let Some(e) = &a.exe { if b(ic::SHIELD_CHECK, "Abrir como administrador") { self.run(e.clone(), String::new(), "runas") } }
            if b(ic::PUSH_PIN, "Agregar al dock") && !apps::pin(&a) { shell::message("eterDesk", "El dock no está abierto, o la app ya estaba fijada.", MB_ICONINFORMATION); }
            if b(ic::EYE_SLASH, "Ocultar del Inicio") {
                self.cfg.hidden.push(a.id.clone());
                self.cfg.slots.retain(|s| *s != Slot::App(a.id.clone()));
                for s in &mut self.cfg.slots { if let Slot::Folder { apps, .. } = s { apps.retain(|x| *x != a.id) } }
                self.folder = None;
                self.sel = None;
                self.tidy();
                return;
            }
            if let Some((i, j)) = folder { if b(ic::ARROW_ELBOW_UP_LEFT, "Sacar de la carpeta") { self.apply(Src::InFolder(i, j), Drop::Insert(i + 1)); self.folder = None } }
        });
    }

    // ───── carpeta abierta ─────

    fn folder_view(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, s: f32) {
        let Some((i, mut name)) = self.folder.clone() else { return };
        let Some(Slot::Folder { apps, .. }) = self.cfg.slots.get(i).cloned() else { self.folder = None; return };
        let cols = 5usize.min(apps.len().max(3));
        let rows = apps.len().div_ceil(cols).min(4);
        let cell = vec2(126.0, 128.0) * s;
        let size = vec2(cols as f32 * cell.x + 56.0 * s, rows as f32 * cell.y + 52.0 * s);
        let r = Rect::from_center_size(scr.center() - vec2(0.0, 10.0 * s), size);
        // crece desde su ícono y vuelve a él
        let dura = 0.40;
        let mut v = ui::curva(self.carpeta.1, 0.0, dura);
        if let Some(t) = self.carpeta.2 {
            v = if self.tema.anim { (1.0 - t.elapsed().as_secs_f32() / 0.17).max(0.0).powi(2) } else { 0.0 };
            if v <= 0.0 { self.folder = None; self.carpeta.2 = None; return }
        }
        if v != 1.0 || self.carpeta.1.elapsed().as_secs_f32() < dura { ui.ctx().request_repaint() }
        let de = self.carpeta.0;
        let k = lerp(de.width().max(20.0) / r.width()..=1.0, v);
        let mid = de.center() + (r.center() - de.center()) * v;
        ui.ctx().set_transform_layer(LayerId::new(Order::Foreground, Id::new("carpeta")), emath::TSTransform::new(mid.to_vec2() - r.center().to_vec2() * k, k));
        Area::new(Id::new("carpeta-fondo")).order(Order::Foreground).interactable(false).fixed_pos(scr.min).show(ui.ctx(), |ui| {
            ui.painter().image(wall.blur.id(), scr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_gray(120).gamma_multiply(v.clamp(0.0, 1.0)));
        });
        Area::new(Id::new("carpeta")).order(Order::Foreground).fixed_pos(scr.min).show(ui.ctx(), |ui| {
            let back = ui.allocate_rect(scr, Sense::click());
            let p = ui.painter().clone();
            ui.multiply_opacity((v * 1.6).clamp(0.0, 1.0));
            glass(&p, wall, scr, r, 42.0 * s, 185, 1.0);
            let e = ui.put(Rect::from_center_size(pos2(r.center().x, r.top() - 44.0 * s), vec2(420.0, 50.0) * s),
                TextEdit::singleline(&mut name).font(FontId::new(34.0 * s, fam("title"))).horizontal_align(Align::Center).frame(false).char_limit(40).text_color(Color32::WHITE));
            if e.changed() {
                self.folder = Some((i, name.clone()));
                if let Some(Slot::Folder { name: n, .. }) = self.cfg.slots.get_mut(i) { *n = name.clone() }
                self.save();
            }
            let inner = r.shrink2(vec2(28.0, 26.0) * s);
            let mut c = ui.new_child(UiBuilder::new().max_rect(inner));
            ScrollArea::vertical().show(&mut c, |ui| {
                let (all, _) = ui.allocate_exact_size(vec2(inner.width(), apps.len().div_ceil(cols) as f32 * cell.y), Sense::hover());
                for (j, id) in apps.iter().enumerate() {
                    let c = Rect::from_min_size(all.min + vec2((j % cols) as f32 * cell.x, (j / cols) as f32 * cell.y), cell);
                    let ico = Rect::from_center_size(pos2(c.center().x, c.top() + 46.0 * s), Vec2::splat(76.0 * s));
                    let resp = ui.interact(c.shrink(6.0 * s), Id::new(("en carpeta", id)), Sense::click_and_drag());
                    let label = self.apps.get(id).map(|a| a.name.clone()).unwrap_or_default();
                    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
                    let p = ui.painter().clone();
                    if self.fsel == j { self.halo(ui, c.shrink(5.0 * s), 20.0 * s); ui.scroll_to_rect(c, None) }
                    if resp.hovered() { p.rect_filled(c.shrink(6.0 * s), (20.0 * s) as u8, white(0.14)); }
                    self.app_icon(&p, id, ico.shrink(5.0 * s));
                    let g = ui::elide(ui, &label, FontId::new(12.5 * s, fam("medium")), Color32::WHITE, c.width() - 14.0 * s, 1, true);
                    p.galley(pos2(c.center().x, ico.bottom() + 6.0 * s), g, Color32::WHITE);
                    if resp.clicked() { self.launch(id) }
                    self.app_menu(&resp, id, Some((i, j)));
                    // arrastrar afuera del panel la devuelve a la grilla
                    if resp.dragged_by(PointerButton::Primary) && resp.interact_pointer_pos().is_some_and(|m| !r.contains(m)) {
                        self.drag = Some(Src::InFolder(i, j));
                        self.folder = None;
                    }
                }
            });
            // teclado dentro de la carpeta
            if ui.memory(|m| m.focused().is_none()) {
                for (k, d) in [(Key::ArrowRight, 1isize), (Key::ArrowLeft, -1), (Key::ArrowDown, cols as isize), (Key::ArrowUp, -(cols as isize))] {
                    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, k)) {
                        let n = if self.fsel >= apps.len() { 0 } else { self.fsel as isize + d };
                        if (0..apps.len() as isize).contains(&n) { self.fsel = n as usize }
                    }
                }
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) { if let Some(a) = apps.get(self.fsel) { self.launch(a) } }
            }
            if back.clicked() { self.carpeta.2 = Some(Instant::now()) }
        });
    }

    // ───── apagar ─────

    /// La carpeta vuelve a su ícono. true = había una abierta.
    fn cerrar_carpeta(&mut self) -> bool {
        if self.folder.is_none() { return false }
        self.carpeta.2.get_or_insert(Instant::now());
        true
    }

    fn power_menu(&mut self, ui: &mut Ui, wall: &Wall, scr: Rect, s: f32) {
        let ask = self.power.flatten();
        let items = [(ic::LOCK_SIMPLE, "Bloquear"), (ic::MOON, "Suspender"), (ic::SIGN_OUT, "Cerrar sesión"), (ic::ARROW_CLOCKWISE, "Reiniciar"), (ic::POWER, "Apagar")];
        let row = 46.0 * s;
        let h = row * 5.0 + 16.0 * s;
        let r = Rect::from_min_size(pos2(self.power_at.x + 40.0 * s, self.power_at.y - 27.0 * s), vec2(262.0 * s, h));
        let v = ui::curva(*self.menu_at.get_or_insert(Instant::now()), 0.0, 0.32);
        ui::escalar(ui.ctx(), LayerId::new(Order::Foreground, Id::new("apagar")), r.left_top(), 0.8 + 0.2 * v);
        if v != 1.0 { ui.ctx().request_repaint() }
        Area::new(Id::new("apagar")).order(Order::Foreground).fixed_pos(scr.min).show(ui.ctx(), |ui| {
            let back = ui.allocate_rect(scr, Sense::click());
            let p = ui.painter().clone();
            glass(&p, wall, scr, r, 26.0 * s, 95, 1.0);
            for (k, (icon, t)) in items.into_iter().enumerate() {
                let c = Rect::from_min_size(r.min + vec2(8.0 * s, 8.0 * s + row * k as f32), vec2(r.width() - 16.0 * s, row));
                let resp = ui.interact(c, Id::new(("energia", k)), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t));
                let conf = ask == Some(k);
                if conf { p.rect_filled(c, (18.0 * s) as u8, hot()); } else if resp.hovered() { p.rect_filled(c, (18.0 * s) as u8, white(0.16)); }
                let col = if conf { INK } else { Color32::WHITE };
                txt(&p, pos2(c.left() + 24.0 * s, c.center().y), Align2::CENTER_CENTER, icon, 19.0 * s, "", col);
                txt(&p, pos2(c.left() + 46.0 * s, c.center().y), Align2::LEFT_CENTER, if conf { format!("{t}: confirmar") } else { t.into() }, 15.0 * s, "medium", col);
                if resp.clicked() {
                    if k >= 2 && !conf { self.power = Some(Some(k)) } else { self.do_power(k) }
                }
            }
            if self.ctl.is_some() { self.halo(ui, Rect::from_min_size(r.min + vec2(8.0 * s, 8.0 * s + row * self.psel as f32), vec2(r.width() - 16.0 * s, row)), 18.0 * s) }
            for (k, d) in [(Key::ArrowDown, 1), (Key::ArrowUp, 4)] { if ui.input_mut(|i| i.consume_key(Modifiers::NONE, k)) { self.ctl = Some(3); self.psel = (self.psel + d) % 5 } }
            if self.ctl.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                let k = self.psel;
                if k >= 2 && ask != Some(k) { self.power = Some(Some(k)) } else { self.do_power(k) }
            }
            if back.clicked() { self.power = None }
        });
    }

    fn do_power(&mut self, k: usize) {
        self.power = None;
        match k {
            0 => { self.close(); unsafe { let _ = windows::Win32::System::Shutdown::LockWorkStation(); } }
            1 => { self.close(); std::thread::spawn(|| unsafe { std::thread::sleep(Duration::from_millis(400)); windows::Win32::System::Power::SetSuspendState(false, false, false); }); }
            // shutdown.exe sin /f: Windows avisa si hay algo sin guardar
            _ => self.run("shutdown.exe".into(), ["/l", "/r /t 0", "/s /t 0"][k - 2].into(), ""),
        }
    }

    // ───── teclado ─────

    /// Una tecla de movimiento por cuadro y en orden: tipeando rápido no se pierde ninguna.
    pub fn queue(&mut self, raw: &mut RawInput) {
        let nav = |e: &Event| matches!(e, Event::Key { pressed: true, key: Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Enter | Key::Tab | Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Escape, .. });
        let (keys, rest): (Vec<_>, Vec<_>) = raw.events.drain(..).partition(nav);
        self.pending.extend(keys);
        raw.events = rest;
        if let Some(e) = self.pending.pop_front() {
            // los modificadores de esa tecla, no los de ahora
            if let Event::Key { modifiers, .. } = &e { raw.modifiers = *modifiers }
            raw.events.push(e);
        }
        if !self.pending.is_empty() { self.ctx.request_repaint() }
    }

    /// Tab llega por acá, antes de que egui lo use para su propio foco.
    pub fn tab(&mut self, shift: bool) {
        if shift { self.tabs.1 = true } else { self.tabs.0 = true }
    }

    fn per(&self) -> usize {
        self.tema.cols * self.tema.rows
    }

    fn flip(&mut self, d: isize) {
        let n = self.pages(self.per()) as isize;
        let to = (self.page as isize + d).clamp(0, n - 1);
        if to == self.page as isize { return }
        // la selección acompaña, en el mismo lugar de la página nueva
        if let Some(k) = self.sel { self.sel = Some((k as isize + (to - self.page as isize) * self.per() as isize).clamp(0, self.cfg.slots.len() as isize - 1) as usize) }
        self.page = to as usize;
    }

    /// El modelo de macOS: flechas entre apps, Ctrl+flechas entre páginas, Tab entre grupos, Enter abre.
    fn keys(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        const NO: Modifiers = Modifiers::NONE;
        const CT: Modifiers = Modifiers::COMMAND;
        let hit = |m: Modifiers, k: Key| ctx.input(|i| i.modifiers.shift == m.shift && i.modifiers.command == m.command) && ctx.input_mut(|i| i.consume_key(m, k));
        if self.cal.note.is_some() || self.panel.is_some() { self.tabs = (false, false); return }
        // con un menú abierto, Escape es del menú
        if ctx.is_context_menu_open() { return }
        if !self.q.trim().is_empty() && hit(CT, Key::Enter) { return self.preguntar(self.q.clone()) }
        if hit(NO, Key::Escape) {
            if self.drag.take().is_some() || self.power.take().is_some() || self.cerrar_carpeta() || self.cal.day.take().is_some() || self.ctl.take().is_some() { }
            else if !self.q.is_empty() { self.q.clear(); self.sel = None }
            else if self.typing { self.typing = false }
            else { self.close() }
            return;
        }
        if self.folder.is_some() || self.power.is_some() || ctx.memory(|m| m.focused().is_some()) { return }

        // Tab salta de grupo; lo consumo antes de que lo use egui
        let (tab, back) = std::mem::take(&mut self.tabs);
        if tab || back {
            let seen = |k: usize| match k { 3 | 4 => self.tema.w_time, 5 => self.tema.w_sys, 6 => self.tema.w_cal, _ => true };
            let first = |g: u8| (0..CTLS.len()).find(|k| CTLS[*k].1 == g && seen(*k));
            let now = self.ctl.map(|k| CTLS[k].1 as i32 + 1).unwrap_or(0);
            self.cal.day = None;
            self.ctl = match (now + if tab { 1 } else { 2 }) % 3 { 0 => None, 1 => first(0), _ => first(1) };
            if self.ctl.is_none() && self.sel.is_none() { self.sel = Some(self.page * self.per()) }
        }

        // buscar: escribir alcanza
        let was = self.q.clone();
        ctx.input(|i| for e in &i.events {
            match e {
                Event::Text(t) | Event::Paste(t) if self.q.chars().count() < 60 && !(self.q.is_empty() && t.trim().is_empty()) => self.q += &t.replace(['\r', '\n'], " "),
                Event::Key { key: Key::Backspace, pressed: true, modifiers, .. } => if modifiers.command { self.q.clear() } else { self.q.pop(); },
                _ => {}
            }
        });
        if was != self.q { self.sel = None; self.ctl = None; self.cal.day = None }

        // calendario con el teclado
        if let (Some(6), Some(d)) = (self.ctl, self.cal.day) {
            let (y, m) = self.cal_month(&local());
            let days = month(y, m).1;
            let mut to = d;
            for (k, n) in [(Key::ArrowRight, 1), (Key::ArrowLeft, -1), (Key::ArrowDown, 7), (Key::ArrowUp, -7)] { if hit(NO, k) { to = d + n } }
            if hit(NO, Key::PageDown) { self.cal.off += 1; self.cal.day = Some(1); return }
            if hit(NO, Key::PageUp) { self.cal.off -= 1; self.cal.day = Some(1); return }
            if to < 1 { self.cal.off -= 1; let (y, m) = self.cal_month(&local()); to += month(y, m).1 } else if to > days { self.cal.off += 1; to -= days }
            self.cal.day = Some(to);
            if hit(NO, Key::Enter) { self.open_note() }
            return;
        }
        if let Some(k) = self.ctl {
            let g = CTLS[k].1;
            let seen = |k: usize| match k { 3 | 4 => self.tema.w_time, 5 => self.tema.w_sys, 6 => self.tema.w_cal, _ => true };
            let v: Vec<usize> = (0..CTLS.len()).filter(|k| CTLS[*k].1 == g && seen(*k)).collect();
            let at = v.iter().position(|x| *x == k).unwrap_or(0);
            if hit(NO, Key::ArrowRight) || hit(NO, Key::ArrowDown) { self.ctl = Some(v[(at + 1) % v.len()]) }
            if hit(NO, Key::ArrowLeft) || hit(NO, Key::ArrowUp) { self.ctl = Some(v[(at + v.len() - 1) % v.len()]) }
            if hit(NO, Key::Enter) || hit(NO, Key::Space) { self.act(k) }
            return;
        }

        let (cols, per) = (self.tema.cols as isize, self.per() as isize);
        if self.q.is_empty() {
            // cambiar de página
            for (k, d) in [(Key::ArrowRight, 1), (Key::ArrowLeft, -1)] { if hit(CT, k) { self.flip(d) } }
            for (k, d) in [(Key::PageDown, 1), (Key::PageUp, -1)] { if hit(NO, k) { self.flip(d) } }
            // Ctrl+Mayús+flechas: mover la app de lugar
            if let Some(k) = self.sel {
                for (key, d) in [(Key::ArrowRight, 1), (Key::ArrowLeft, -1), (Key::ArrowDown, cols), (Key::ArrowUp, -cols)] {
                    if hit(CT | Modifiers::SHIFT, key) {
                        let to = k as isize + d;
                        if (0..self.cfg.slots.len() as isize).contains(&to) {
                            let s = self.cfg.slots.remove(k);
                            self.cfg.slots.insert(to as usize, s);
                            self.sel = Some(to as usize);
                            self.page = (to / per) as usize;
                            self.save();
                        }
                    }
                }
            }
        }
        let list: Vec<Slot> = if self.q.is_empty() { self.cfg.slots.clone() } else { self.results().into_iter().take(per as usize).map(Slot::App).collect() };
        let n = list.len() as isize;
        let multi = self.q.is_empty() && self.pages(per as usize) > 1;
        for (k, dx, dy) in [(Key::ArrowRight, 1isize, 0isize), (Key::ArrowLeft, -1, 0), (Key::ArrowDown, 0, 1), (Key::ArrowUp, 0, -1)] {
            if !hit(NO, k) || n == 0 { continue }
            let Some(c) = self.sel.map(|x| x as isize).or((!self.q.is_empty()).then_some(0)) else {
                // sin nada elegido, izquierda y derecha pasan de página; arriba y abajo entran a la grilla
                if dx != 0 && multi { self.flip(dx) } else { self.sel = Some((self.page as isize * per).min(n - 1) as usize) }
                continue;
            };
            let col = c % cols;
            let to = if dx != 0 && multi && (col + dx < 0 || col + dx >= cols) {
                // en el borde sigue en la página de al lado, misma fila
                let pg = c / per + dx;
                if pg < 0 || pg * per >= n { c } else { (pg * per + (c % per) - col + if dx > 0 { 0 } else { cols - 1 }).min(n - 1) }
            } else if dy != 0 && self.q.is_empty() && !(0..per).contains(&(c % per + dy * cols)) { c } else { c + dx + dy * cols };
            if (0..n).contains(&to) { self.sel = Some(to as usize); if self.q.is_empty() { self.page = (to / per) as usize } }
        }
        if hit(NO, Key::Home) && n > 0 { self.sel = Some(0); self.page = 0 }
        if hit(NO, Key::End) && n > 0 { self.sel = Some(n as usize - 1); if self.q.is_empty() { self.page = ((n - 1) / per) as usize } }
        if hit(NO, Key::Enter) {
            let k = self.sel.or((!self.q.is_empty()).then_some(0));
            match k.and_then(|k| list.get(k).map(|s| (k, s.clone()))) {
                Some((_, Slot::App(a))) => self.launch(&a),
                Some((k, Slot::Folder { name, .. })) => { self.folder = Some((k, name)); self.fsel = 0 }
                // varias palabras y ninguna app: es una pregunta
                None if self.loaded && list.is_empty() && self.q.trim().contains(' ') => self.preguntar(self.q.clone()),
                None => {}
            }
        }
    }
}

fn white(a: f32) -> Color32 {
    Color32::WHITE.gamma_multiply(a)
}

fn day_key(y: i32, m: i32, d: i32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

fn round(ui: &mut Ui, r: Rect, icon: &str, tip: &str, bg: Color32, fg: Color32) -> bool {
    let resp = ui.interact(r, ui.id().with(tip), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    ui.painter().circle_filled(r.center(), r.width() / 2.0 * (1.0 + 0.05 * t), bg);
    txt(ui.painter(), r.center(), Align2::CENTER_CENTER, icon, r.width() * 0.42, "", fg);
    resp.on_hover_text(tip).clicked()
}

fn shadow_galley(p: &Painter, at: Pos2, g: &std::sync::Arc<Galley>, s: f32) {
    for (d, a) in [(vec2(0.0, 1.2 * s), 0.38), (vec2(0.0, 2.4 * s), 0.16)] {
        p.galley_with_override_text_color(at + d, g.clone(), Color32::BLACK.gamma_multiply(a));
    }
    p.galley(at, g.clone(), Color32::WHITE);
}

fn web_url(q: &str) -> String {
    let mut u = "https://www.google.com/search?q=".to_string();
    for b in q.trim().bytes() {
        if b.is_ascii_alphanumeric() { u.push(b as char) } else { u += &format!("%{b:02X}") }
    }
    u
}

pub fn options() -> ViewportBuilder {
    let (w, h, k) = unsafe {
        (GetSystemMetrics(SM_CXSCREEN) as f32, GetSystemMetrics(SM_CYSCREEN) as f32, windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0)
    };
    ViewportBuilder::default().with_title(INICIO_TITLE).with_decorations(false).with_taskbar(false).with_resizable(false).with_position([0.0, 0.0]).with_inner_size([w / k, h / k])
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn calendario() {
        assert_eq!(month(2026, 12), (1, 31)); // 1/12/2026 fue martes
        assert_eq!(month(2024, 2), (3, 29)); // 1/2/2024 fue jueves
        assert_eq!(month(2027, 1), (4, 31)); // 1/1/2027 es viernes
    }
    #[test]
    fn url() { assert_eq!(web_url("ñ a&b"), "https://www.google.com/search?q=%C3%B1%20a%26b"); }
}
