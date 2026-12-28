use crate::icons::Icons;
use crate::ops::{self, Clash, Drive, Op};
use crate::ui::{self, bold, elide, icon_btn, pal, Pal};
use eframe::egui::*;
use egui_phosphor::regular as ic;
use eterdesk::config::{self, FilesCfg};
use eterdesk::{shell, wide};
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    name: String,
    wname: Vec<u16>,
    lower: String,
    ext: String,
    dir: bool,
    size: u64,
    mtime: u64,
    attr: u32,
}

enum Preview {
    Image,
    Text(String),
    Info,
}

enum Msg {
    Listing(u64, Result<Vec<Entry>, String>),
    Found(u64, Vec<Entry>, bool),
    Drives(Vec<Drive>),
    OpDone(Result<bool, String>),
    Changed(u64),
    Text(PathBuf, Option<String>),
    Refresh,
}

pub struct Files {
    cfg: FilesCfg,
    path: PathBuf, // vacío = Este equipo
    back: Vec<PathBuf>,
    fwd: Vec<PathBuf>,
    entries: Vec<Entry>,
    view: Vec<usize>,
    loading: bool,
    error: Option<String>,
    sel: HashSet<PathBuf>,
    cursor: Option<PathBuf>,
    anchor: Option<PathBuf>,
    scroll_to: bool,
    search: String,
    searching: Option<bool>, // Some(en curso) = mostrando resultados recursivos
    focus_search: bool,
    path_edit: Option<String>,
    rename: Option<(PathBuf, String, bool)>,
    select_after: Option<PathBuf>,
    rename_after: bool,
    cut: HashSet<PathBuf>,
    drag: bool,
    drop_on: Option<PathBuf>,
    marquee: Option<Pos2>,
    quick: Option<(PathBuf, Preview)>,
    typed: (String, Option<Instant>),
    v_was: bool,
    toast: Option<(String, Instant)>,
    busy: usize,
    /// operación en pausa hasta que el usuario diga qué hacer con los repetidos
    ask: Option<(Op, Vec<PathBuf>, PathBuf, usize)>,
    drives: Vec<Drive>,
    favs: Vec<(&'static str, &'static str, PathBuf)>,
    icons: Icons,
    gen: Arc<AtomicU64>,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    ctx: Context,
}

fn entry(path: PathBuf, m: &std::fs::Metadata) -> Entry {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let attr = m.file_attributes();
    let dir = attr & 0x10 != 0;
    let ext = if dir { String::new() } else { path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() };
    Entry { wname: wide(&name), lower: name.to_lowercase(), name, ext, dir, size: m.file_size(), mtime: m.last_write_time(), attr, path }
}

fn list(dir: &Path) -> Result<Vec<Entry>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "No tenés permiso para ver esta carpeta.".to_string(),
        std::io::ErrorKind::NotFound => "Esta carpeta ya no existe.".into(),
        _ => format!("No se pudo abrir la carpeta: {e}"),
    })?;
    Ok(rd.flatten().filter_map(|e| e.metadata().ok().map(|m| entry(e.path(), &m))).collect())
}

const IMG: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "tif", "tiff", "avif", "jfif"];
const THUMB: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "pdf", "psd"];
const OWN: &[&str] = &["exe", "lnk", "ico", "url", "msi", "cur", "scr", "appref-ms"];
const TXT: &[&str] = &["txt", "md", "rs", "ts", "tsx", "js", "jsx", "json", "py", "html", "css", "scss", "toml", "yml", "yaml", "xml", "csv", "log", "ini", "cfg", "sh", "bat", "ps1", "sql", "c", "h", "cpp", "java", "kt", "go", "php", "env", "gitignore"];

impl Files {
    pub fn new(ctx: &Context, start: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        let favs = [
            ("Inicio", ic::HOUSE, dirs::home_dir()),
            ("Escritorio", ic::DESKTOP, dirs::desktop_dir()),
            ("Descargas", ic::DOWNLOAD_SIMPLE, dirs::download_dir()),
            ("Documentos", ic::FILE_TEXT, dirs::document_dir()),
            ("Imágenes", ic::IMAGE, dirs::picture_dir()),
            ("Música", ic::MUSIC_NOTES, dirs::audio_dir()),
            ("Videos", ic::FILM_STRIP, dirs::video_dir()),
        ];
        let favs = favs.into_iter().filter_map(|(n, i, p)| p.filter(|p| p.is_dir()).map(|p| (n, i, p))).collect();
        // las unidades de red pueden colgar varios segundos: siempre fuera del hilo de la interfaz
        let (t, c) = (tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut last = vec![];
            loop {
                let d = ops::drives();
                if d != last {
                    last = d.clone();
                    if t.send(Msg::Drives(d)).is_err() {
                        return;
                    }
                    c.request_repaint();
                }
                std::thread::sleep(Duration::from_secs(4));
            }
        });
        let start = start.or_else(dirs::home_dir).unwrap_or_default();
        let mut s = Files {
            cfg: config::load("files.json"),
            path: start.clone(), back: vec![], fwd: vec![], entries: vec![], view: vec![], loading: false, error: None,
            sel: HashSet::new(), cursor: None, anchor: None, scroll_to: false, search: String::new(), searching: None, focus_search: false,
            path_edit: None, rename: None, select_after: None, rename_after: false, cut: HashSet::new(), drag: false, drop_on: None,
            marquee: None, quick: None, typed: Default::default(), v_was: false, toast: None, busy: 0, ask: None, drives: vec![], favs,
            icons: Icons::new(ctx), gen: Default::default(), tx, rx, ctx: ctx.clone(),
        };
        s.load(start);
        s
    }

    // ───── navegación ─────

    fn send(&self) -> impl Fn(Msg) + Send + 'static {
        let (t, c) = (self.tx.clone(), self.ctx.clone());
        move |m| {
            let _ = t.send(m);
            c.request_repaint();
        }
    }

    fn go(&mut self, p: PathBuf) {
        if p != self.path || self.searching.is_some() {
            self.back.push(std::mem::take(&mut self.path));
            self.fwd.clear();
            self.load(p);
        }
    }

    fn load(&mut self, p: PathBuf) {
        self.path = p;
        self.entries.clear();
        self.view.clear();
        self.sel.clear();
        self.cursor = None;
        self.anchor = None;
        self.search.clear();
        self.searching = None;
        self.rename = None;
        self.quick = None;
        self.icons.trim();
        self.reload();
        if !self.path.as_os_str().is_empty() {
            let (g, me) = (self.gen.clone(), self.gen.load(SeqCst));
            let send = self.send();
            // vigila mientras no se navegue a otro lado (reload no cambia de generación)
            ops::watch(self.path.clone(), move || g.load(SeqCst) == me, move || send(Msg::Changed(me)));
        }
        self.title();
    }

    fn title(&self) {
        self.ctx.send_viewport_cmd(ViewportCommand::Title(format!("{} — Archivos", self.dir_name(&self.path))));
    }

    fn dir_name(&self, p: &Path) -> String {
        if p.as_os_str().is_empty() {
            return "Este equipo".into();
        }
        p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| {
            self.drives.iter().find(|d| d.root == p).map(|d| d.label.clone()).unwrap_or_else(|| p.display().to_string())
        })
    }

    /// Relee la carpeta actual sin perder selección ni posición.
    fn reload(&mut self) {
        self.error = None;
        if self.path.as_os_str().is_empty() {
            self.gen.fetch_add(1, SeqCst);
            self.loading = false;
            return;
        }
        if self.entries.is_empty() {
            self.loading = true;
            self.gen.fetch_add(1, SeqCst);
        }
        let (g, dir, send) = (self.gen.load(SeqCst), self.path.clone(), self.send());
        std::thread::spawn(move || send(Msg::Listing(g, list(&dir))));
    }

    fn deep_search(&mut self) {
        let q = self.search.trim().to_lowercase();
        if q.is_empty() || self.path.as_os_str().is_empty() {
            return;
        }
        let me = self.gen.fetch_add(1, SeqCst) + 1;
        self.searching = Some(true);
        self.entries.clear();
        self.view.clear();
        self.sel.clear();
        let (g, root, send, hidden) = (self.gen.clone(), self.path.clone(), self.send(), self.cfg.show_hidden);
        std::thread::spawn(move || {
            let (mut stack, mut hits, mut total) = (vec![root], vec![], 0);
            let mut last = Instant::now();
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                    if g.load(SeqCst) != me {
                        return;
                    }
                    let Ok(m) = e.metadata() else { continue };
                    let e = entry(e.path(), &m);
                    if !hidden && e.attr & 6 != 0 {
                        continue;
                    }
                    if e.dir && e.attr & 0x400 == 0 {
                        stack.push(e.path.clone()); // sin seguir enlaces: evita ciclos
                    }
                    if e.lower.contains(&q) {
                        hits.push(e);
                        total += 1;
                    }
                }
                if last.elapsed() > Duration::from_millis(250) && !hits.is_empty() {
                    send(Msg::Found(me, std::mem::take(&mut hits), false));
                    last = Instant::now();
                }
                if total >= 5000 {
                    break;
                }
            }
            send(Msg::Found(me, hits, true));
        });
    }

    fn end_search(&mut self) {
        self.search.clear();
        if self.searching.is_some() {
            let p = self.path.clone();
            self.load(p);
        } else {
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        let q = if self.searching.is_some() { String::new() } else { self.search.trim().to_lowercase() };
        let e = &self.entries;
        let mut v: Vec<usize> = (0..e.len())
            .filter(|&i| (self.cfg.show_hidden || e[i].attr & 6 == 0) && (q.is_empty() || e[i].lower.contains(&q)))
            .collect();
        let (sort, desc) = (self.cfg.sort, self.cfg.desc);
        v.sort_by(|&a, &b| {
            let (a, b) = (&e[a], &e[b]);
            let o = match sort {
                1 => a.mtime.cmp(&b.mtime),
                2 => a.ext.cmp(&b.ext),
                3 => a.size.cmp(&b.size),
                _ => std::cmp::Ordering::Equal,
            }
            .then_with(|| ops::natural_cmp(&a.wname, &b.wname));
            b.dir.cmp(&a.dir).then(if desc { o.reverse() } else { o })
        });
        self.view = v;
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            let now = self.gen.load(SeqCst);
            match m {
                Msg::Listing(g, r) if g == now && self.searching.is_none() => {
                    self.loading = false;
                    match r {
                        Ok(v) => self.entries = v,
                        Err(e) => { self.entries.clear(); self.error = Some(e) }
                    }
                    self.rebuild();
                    let alive: HashSet<&PathBuf> = self.entries.iter().map(|e| &e.path).collect();
                    self.sel.retain(|p| alive.contains(p));
                    if let Some(p) = self.select_after.take_if(|p| alive.contains(p)) {
                        self.sel = HashSet::from([p.clone()]);
                        self.cursor = Some(p.clone());
                        self.anchor = Some(p.clone());
                        self.scroll_to = true;
                        if std::mem::take(&mut self.rename_after) {
                            self.start_rename(&p);
                        }
                    }
                }
                Msg::Found(g, v, done) if g == now => {
                    self.entries.extend(v);
                    self.searching = Some(!done);
                    self.rebuild();
                }
                Msg::Drives(d) => { self.drives = d; self.title() }
                Msg::OpDone(r) => {
                    self.busy -= 1;
                    if let Err(e) = r { self.say(e) }
                    self.refresh();
                }
                Msg::Changed(g) if g == now => self.refresh(),
                Msg::Refresh => self.refresh(),
                Msg::Text(p, t) => if let Some((q, pr)) = &mut self.quick {
                    if *q == p { *pr = t.map_or(Preview::Info, Preview::Text) }
                },
                _ => {}
            }
        }
    }

    fn refresh(&mut self) {
        if self.searching.is_none() && self.rename.is_none() {
            self.reload();
        } else if self.searching.is_some() {
            self.entries.retain(|e| e.path.exists());
            self.rebuild();
        }
    }

    fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    // ───── acciones ─────

    fn selected(&self) -> Vec<PathBuf> {
        self.view.iter().map(|&i| &self.entries[i].path).filter(|p| self.sel.contains(*p)).cloned().collect()
    }

    fn op(&mut self, op: Op, src: Vec<PathBuf>, dst: Option<PathBuf>) {
        if src.is_empty() {
            return;
        }
        if let Some(d) = &dst {
            if op != Op::Trash && src.iter().any(|s| d.starts_with(s)) {
                return self.say("No se puede poner una carpeta dentro de sí misma.");
            }
        }
        if let Some(d) = dst.as_ref().filter(|_| op != Op::Trash) {
            let n = ops::clashes(&src, d);
            if n > 0 {
                self.ask = Some((op, src, d.clone(), n));
                return;
            }
        }
        self.start_op(op, src, dst, Clash::None);
    }

    fn start_op(&mut self, op: Op, src: Vec<PathBuf>, dst: Option<PathBuf>, clash: Clash) {
        self.busy += 1;
        let (send, own) = (self.send(), ops::own_window());
        std::thread::spawn(move || send(Msg::OpDone(ops::run(own, op, &src, dst.as_deref(), clash))));
    }

    fn open(&mut self, p: &Path) {
        if p.is_dir() {
            return self.go(p.to_path_buf());
        }
        if let Err(e) = shell::launch(&p.to_string_lossy(), "", "", p.parent()) {
            self.say(e);
        }
    }

    fn copy(&mut self, cut: bool) {
        let v = self.selected();
        if v.is_empty() {
            return;
        }
        if !ops::clip_write(&v, cut) {
            return self.say("El portapapeles está ocupado por otro programa. Probá de nuevo.");
        }
        self.cut = if cut { v.into_iter().collect() } else { HashSet::new() };
    }

    fn paste(&mut self) {
        if self.path.as_os_str().is_empty() || self.searching.is_some() {
            return;
        }
        if let Some((v, cut)) = ops::clip_read() {
            if cut && ops::clashes(&v, &self.path) == 0 {
                ops::clip_clear();
            }
            self.cut.clear();
            self.op(if cut { Op::Move } else { Op::Copy }, v, Some(self.path.clone()));
        }
    }

    fn new_folder(&mut self) {
        if self.path.as_os_str().is_empty() || self.searching.is_some() {
            return;
        }
        match ops::new_folder(&self.path) {
            Ok(p) => { self.select_after = Some(p); self.rename_after = true; self.reload() }
            Err(e) => self.say(e),
        }
    }

    fn start_rename(&mut self, p: &Path) {
        let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.rename = Some((p.into(), n, true));
    }

    fn end_rename(&mut self, commit: bool) {
        if let Some((p, n, _)) = self.rename.take() {
            if commit && p.file_name().is_some_and(|o| o.to_string_lossy() != n) {
                match ops::rename(&p, &n) {
                    Ok(q) => {
                        if self.searching.is_some() {
                            if let (Some(e), Ok(m)) = (self.entries.iter_mut().find(|e| e.path == p), std::fs::metadata(&q)) { *e = entry(q, &m) }
                            self.rebuild();
                            return;
                        }
                        self.select_after = Some(q)
                    }
                    Err(e) => self.say(e),
                }
            }
            self.refresh();
        }
    }

    fn quick_look(&mut self, p: PathBuf) {
        let Some(e) = self.entries.iter().find(|e| e.path == p) else { return };
        let cloud = ops::is_cloud_only(e.attr);
        let kind = if !cloud && (IMG.contains(&e.ext.as_str()) || THUMB.contains(&e.ext.as_str())) {
            Preview::Image
        } else {
            if !cloud && !e.dir && (TXT.contains(&e.ext.as_str()) || e.ext.is_empty()) {
                let (send, p) = (self.send(), p.clone());
                std::thread::spawn(move || {
                    use std::io::Read;
                    let mut b = vec![];
                    let ok = std::fs::File::open(&p).and_then(|f| f.take(60_000).read_to_end(&mut b)).is_ok();
                    let t = (ok && !b.contains(&0)).then(|| String::from_utf8_lossy(&b).replace('\t', "    "));
                    send(Msg::Text(p, t));
                });
            }
            Preview::Info
        };
        self.quick = Some((p, kind));
    }

    fn select(&mut self, p: &Path, m: Modifiers) {
        let p = p.to_path_buf();
        if m.shift && self.anchor.is_some() {
            let pos = |q: &Path| self.view.iter().position(|&i| self.entries[i].path == q);
            if let (Some(a), Some(b)) = (pos(self.anchor.as_ref().unwrap()), pos(&p)) {
                let r = a.min(b)..=a.max(b);
                let new: Vec<_> = self.view[r].iter().map(|&i| self.entries[i].path.clone()).collect();
                if !m.command { self.sel.clear() }
                self.sel.extend(new);
            }
        } else if m.command {
            if !self.sel.remove(&p) { self.sel.insert(p.clone()); }
            self.anchor = Some(p.clone());
        } else {
            self.sel = HashSet::from([p.clone()]);
            self.anchor = Some(p.clone());
        }
        self.cursor = Some(p);
    }

    fn keys(&mut self, cols: usize) {
        let ctx = self.ctx.clone();
        // egui se come Ctrl+V si no hay texto en el portapapeles: leer la tecla directo
        let v = ctx.input(|i| i.focused) && ops::key_down(0x11) && ops::key_down(0x56);
        let paste = v && !std::mem::replace(&mut self.v_was, v);
        self.v_was = v;
        if self.ask.is_some() || self.rename.is_some() || self.path_edit.is_some() || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if paste {
            self.paste();
        }
        use Key::*;
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        const NO: Modifiers = Modifiers::NONE;
        const C: Modifiers = Modifiers::COMMAND;
        let (copy, cut) = ctx.input(|i| (i.events.contains(&Event::Copy), i.events.contains(&Event::Cut)));
        if copy { self.copy(false) }
        if cut { self.copy(true) }
        if hit(Modifiers::ALT, ArrowLeft) || hit(NO, Backspace) || ctx.input(|i| i.pointer.button_pressed(PointerButton::Extra1)) { self.nav(true) }
        if hit(Modifiers::ALT, ArrowRight) || ctx.input(|i| i.pointer.button_pressed(PointerButton::Extra2)) { self.nav(false) }
        if hit(Modifiers::ALT, ArrowUp) { self.up() }
        if hit(NO, F5) { self.reload() }
        if hit(C | Modifiers::SHIFT, N) { self.new_folder() }
        if hit(C, N) { self.new_window(self.path.clone()) }
        if hit(C, L) { self.path_edit = Some(self.path.display().to_string()) }
        if hit(C, F) { self.focus_search = true }
        if hit(C, H) { self.cfg.show_hidden ^= true; self.save_cfg(); self.rebuild() }
        if hit(C, A) { self.sel = self.view.iter().map(|&i| self.entries[i].path.clone()).collect() }
        if hit(NO, Escape) {
            if self.quick.take().is_none() {
                if !self.search.is_empty() || self.searching.is_some() { self.end_search() } else { self.sel.clear() }
            }
        }
        if hit(NO, Space) && self.typed.1.map_or(true, |t| t.elapsed().as_millis() > 900) {
            if self.quick.take().is_none() {
                if let Some(p) = self.cursor.clone() { self.quick_look(p) }
            }
            return;
        }
        if self.path.as_os_str().is_empty() {
            return;
        }
        if hit(NO, Delete) { let v = self.selected(); self.op(Op::Trash, v, None) }
        if hit(NO, F2) { if let [p] = &self.selected()[..] { let p = p.clone(); self.start_rename(&p) } }
        if hit(NO, Enter) {
            let v = self.selected();
            if v.len() <= 15 { v.iter().for_each(|p| self.open(p)) } else { self.say("Son demasiados para abrir juntos (máximo 15).") }
            return;
        }
        // flechas
        let n = self.view.len();
        if n > 0 {
            let cur = self.cursor.as_ref().and_then(|c| self.view.iter().position(|&i| self.entries[i].path == *c));
            let mut to = None;
            for (k, d) in [(ArrowDown, cols as isize), (ArrowUp, -(cols as isize)), (ArrowRight, 1), (ArrowLeft, -1), (PageDown, 8 * cols as isize), (PageUp, -8 * cols as isize), (Home, isize::MIN / 2), (End, isize::MAX / 2)] {
                if (k == ArrowRight || k == ArrowLeft) && self.cfg.list_view { continue }
                for m in [NO, Modifiers::SHIFT] {
                    if ctx.input(|i| i.modifiers.shift == m.shift && !i.modifiers.alt && !i.modifiers.command) && hit(m, k) {
                        let t = cur.map_or(0, |c| (c as isize).saturating_add(d));
                        if !(cur.is_some() && (k == ArrowUp && t < 0)) { to = Some((t.clamp(0, n as isize - 1) as usize, m)) }
                    }
                }
            }
            // escribir salta al archivo
            let txt: String = ctx.input(|i| if i.modifiers.command || i.modifiers.alt { String::new() } else { i.events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect() });
            let fresh = self.typed.1.map_or(true, |t| t.elapsed().as_millis() > 900);
            if !txt.is_empty() && !(fresh && txt == " ") {
                if fresh { self.typed.0.clear() }
                self.typed.0 += &txt.to_lowercase();
                self.typed.1 = Some(Instant::now());
                to = self.view.iter().position(|&i| self.entries[i].lower.starts_with(&self.typed.0)).map(|i| (i, NO)).or(to);
                // si nada coincide, no dejar elegido otro archivo: un Supr después borraría el equivocado
                if to.is_none() { self.sel.clear() }
            }
            if let Some((t, m)) = to {
                let p = self.entries[self.view[t]].path.clone();
                self.select(&p, m);
                self.scroll_to = true;
                if self.quick.is_some() { self.quick_look(p) }
            }
        }
    }

    fn save_cfg(&self) {
        config::save("files.json", &self.cfg);
    }

    fn nav(&mut self, back: bool) {
        let from = self.path.clone();
        if let Some(p) = if back { self.back.pop() } else { self.fwd.pop() } {
            if back { self.fwd.push(from.clone()) } else { self.back.push(from.clone()) }
            self.load(p);
            self.select_after = Some(from);
        }
    }

    fn up(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let from = self.path.clone();
            self.go(self.path.parent().map(Path::to_path_buf).unwrap_or_default());
            self.select_after = Some(from);
        }
    }

    fn new_window(&mut self, p: PathBuf) {
        if let Ok(e) = std::env::current_exe() {
            let _ = std::process::Command::new(e).arg(p).spawn();
        }
    }

    // ───── interfaz ─────

    pub fn show(&mut self, ctx: &Context) {
        self.poll();
        self.icons.poll(ctx);
        self.drop_on = None;
        let p = pal(ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() && !self.path.as_os_str().is_empty() {
            self.op(Op::Copy, dropped, Some(self.path.clone()));
        }
        SidePanel::left("side").exact_width(196.0).resizable(false).show_separator_line(false)
            .frame(Frame::new().fill(p.side).inner_margin(Margin::symmetric(10, 8)))
            .show(ctx, |ui| self.sidebar(ui, &p));
        TopBottomPanel::top("top").show_separator_line(false).frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 10, right: 12, top: 8, bottom: 6 }))
            .show(ctx, |ui| { self.toolbar(ui, &p); ui::controls(ui, ctx.screen_rect()) });
        TopBottomPanel::bottom("status").show_separator_line(false).frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(14, 6)))
            .show(ctx, |ui| self.status(ui, &p));
        let mut cols = 1;
        CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 8, right: 4, top: 0, bottom: 0 })).show(ctx, |ui| {
            let (x, o) = ui::entrada(ui, "carpeta", eframe::egui::util::hash(&self.path));
            ui.multiply_opacity(o);
            let r = ui.available_rect_before_wrap().translate(vec2(0.0, 16.0 * x));
            let ui = &mut ui.new_child(UiBuilder::new().max_rect(r));
            if self.path.as_os_str().is_empty() { self.computer(ui, &p) } else { cols = self.content(ui, &p) }
        });
        self.keys(cols);
        self.quick_window(ctx, &p);
        self.ask_window(ctx, &p);

        if self.drag {
            if let Some(m) = ctx.pointer_latest_pos() {
                let n = self.sel.len();
                let copy = self.drop_on.as_ref().is_some_and(|d| self.drop_copies(d));
                let t = match (&self.drop_on, copy) {
                    (Some(d), c) => format!("{} a «{}»", if c { "Copiar" } else { "Mover" }, self.dir_name(d)),
                    _ => if n == 1 { "1 elemento".into() } else { format!("{n} elementos") },
                };
                Area::new(Id::new("drag")).order(Order::Tooltip).fixed_pos(m + vec2(14.0, 10.0)).interactable(false).show(ctx, |ui| {
                    Frame::popup(ui.style()).fill(p.accent).stroke(Stroke::NONE).show(ui, |ui| ui.add(Label::new(RichText::new(t).color(Color32::WHITE)).extend()));
                });
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) { self.drag = false }
            if !ctx.input(|i| i.pointer.primary_down()) {
                self.drag = false;
                if let Some(d) = self.drop_on.take() {
                    let op = if self.drop_copies(&d) { Op::Copy } else { Op::Move };
                    let v = self.selected();
                    self.op(op, v, Some(d));
                }
            }
        }
        if let Some((t, at)) = &self.toast {
            if at.elapsed().as_secs() < 6 {
                Area::new(Id::new("toast")).anchor(Align2::CENTER_BOTTOM, vec2(98.0, -44.0)).order(Order::Foreground).show(ctx, |ui| {
                    Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| { ui.set_max_width(420.0); ui.label(t) });
                });
                ctx.request_repaint_after(Duration::from_millis(500));
            } else {
                self.toast = None;
            }
        }
    }

    /// Como en Windows: entre unidades distintas copia, en la misma mueve. Ctrl fuerza copiar.
    fn drop_copies(&self, d: &Path) -> bool {
        let root = |p: &Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
        self.ctx.input(|i| i.modifiers.command) || self.sel.iter().next().is_some_and(|s| root(s) != root(d))
    }

    fn side_item(&mut self, ui: &mut Ui, p: &Pal, icon: &str, name: &str, path: Option<&Path>) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        let on = path == Some(&self.path);
        let target = self.drag && path.is_some_and(|x| !x.as_os_str().is_empty()) && ui.rect_contains_pointer(r);
        if target { self.drop_on = path.map(Path::to_path_buf) }
        if on || target || resp.hovered() {
            ui.painter().rect_filled(r, 7, if target { p.sel } else if on { p.hover.gamma_multiply(1.6) } else { p.hover });
        }
        ui.painter().text(r.left_center() + vec2(18.0, 0.0), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), p.accent);
        let g = elide(ui, name, FontId::proportional(13.5), p.text, r.width() - 42.0, 1, false);
        ui.painter().galley(r.left_center() + vec2(34.0, -g.size().y / 2.0), g, p.text);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
        resp
    }

    fn sidebar(&mut self, ui: &mut Ui, p: &Pal) {
        ui::drag_zone(ui, Rect::from_min_size(ui.max_rect().min - vec2(10.0, 8.0), vec2(196.0, 46.0)));
        ui.horizontal(|ui| { ui.set_height(28.0); ui.add_space(8.0); ui.label(RichText::new("Archivos").font(FontId::new(19.0, FontFamily::Name("title".into())))) });
        ui.add_space(12.0);
        ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let head = |ui: &mut Ui, t: &str| { ui.horizontal(|ui| { ui.add_space(8.0); ui.label(bold(t, 11.5).color(p.dim)) }); ui.add_space(3.0); };
            head(ui, "Favoritos");
            for (n, i, path) in self.favs.clone() {
                if self.side_item(ui, p, i, n, Some(&path)).clicked() { self.go(path) }
            }
            ui.add_space(14.0);
            head(ui, "Ubicaciones");
            if self.side_item(ui, p, ic::DESKTOP_TOWER, "Este equipo", Some(Path::new(""))).clicked() { self.go(PathBuf::new()) }
            for d in self.drives.clone() {
                let i = if d.removable { ic::USB } else { ic::HARD_DRIVE };
                if self.side_item(ui, p, i, &d.label, Some(&d.root)).clicked() { self.go(d.root) }
            }
            if self.side_item(ui, p, ic::TRASH, "Papelera", None).clicked() {
                let _ = shell::launch("shell:RecycleBinFolder", "", "", None);
            }
        });
    }

    fn toolbar(&mut self, ui: &mut Ui, p: &Pal) {
        ui::drag_zone(ui, ui.max_rect().expand2(vec2(10.0, 8.0)));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icon_btn(ui, ic::CARET_LEFT, "Atrás (Alt + Izq.)", false, !self.back.is_empty()).clicked() { self.nav(true) }
            if icon_btn(ui, ic::CARET_RIGHT, "Adelante (Alt + Der.)", false, !self.fwd.is_empty()).clicked() { self.nav(false) }
            ui.add_space(6.0);
            let w = (ui.available_width() - 372.0 - ui::CTRL_W).max(80.0);
            ui.allocate_ui_with_layout(vec2(w, 28.0), Layout::left_to_right(Align::Center), |ui| { ui.set_width(w); self.breadcrumbs(ui, p) });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(ui::CTRL_W);
                let hint = if self.path.as_os_str().is_empty() { "Buscar" } else { "Buscar · Enter: subcarpetas" };
                let r = ui.add_enabled(!self.path.as_os_str().is_empty(), TextEdit::singleline(&mut self.search).hint_text(RichText::new(hint).color(p.dim)).background_color(p.card).desired_width(170.0).margin(Margin::symmetric(9, 5)));
                if std::mem::take(&mut self.focus_search) { r.request_focus() }
                if r.changed() {
                    if self.searching.is_some() { let q = std::mem::take(&mut self.search); self.end_search(); self.search = q }
                    self.rebuild();
                }
                if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(Key::Enter)) { self.deep_search() }
                    if ui.input(|i| i.key_pressed(Key::Escape)) { self.end_search() }
                }
                ui.add_space(6.0);
                let here = !self.path.as_os_str().is_empty() && self.searching.is_none();
                if icon_btn(ui, ic::FOLDER_PLUS, "Nueva carpeta (Ctrl+Shift+N)", false, here).clicked() { self.new_folder() }
                let h = self.cfg.show_hidden;
                if icon_btn(ui, if h { ic::EYE } else { ic::EYE_SLASH }, "Archivos ocultos (Ctrl+H)", h, true).clicked() { self.cfg.show_hidden ^= true; self.save_cfg(); self.rebuild() }
                ui.add_space(6.0);
                let l = self.cfg.list_view;
                if icon_btn(ui, ic::LIST_BULLETS, "Lista", l, true).clicked() { self.cfg.list_view = true; self.save_cfg() }
                if icon_btn(ui, ic::SQUARES_FOUR, "Íconos", !l, true).clicked() { self.cfg.list_view = false; self.save_cfg() }
            });
        });
    }

    fn breadcrumbs(&mut self, ui: &mut Ui, p: &Pal) {
        if let Some(t) = &mut self.path_edit {
            let r = ui.add(TextEdit::singleline(t).desired_width(f32::INFINITY).margin(Margin::symmetric(9, 5)));
            if !r.has_focus() && !r.lost_focus() { r.request_focus() }
            if r.lost_focus() {
                let mut t = self.path_edit.take().unwrap().trim().trim_matches('"').to_string();
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    // %APPDATA% y similares
                    while let Some((a, b)) = t.split_once('%').and_then(|(a, r)| r.split_once('%').map(|(v, b)| (format!("{a}{}", std::env::var(v).unwrap_or_default()), b.to_string()))) { t = a + &b }
                    if t.len() == 2 && t.ends_with(':') { t.push('\\') }
                    let q = PathBuf::from(&t);
                    if t.is_empty() || q.is_dir() { self.go(q) }
                    else if q.is_file() { self.go(q.parent().unwrap().into()); self.select_after = Some(q) }
                    else { self.say(format!("No existe «{t}».")) }
                }
            }
            return;
        }
        let mut parts: Vec<PathBuf> = self.path.ancestors().map(Path::to_path_buf).filter(|p| !p.as_os_str().is_empty()).collect();
        parts.push(PathBuf::new());
        parts.reverse();
        // lo que no entra se corta por la izquierda: importa dónde estás, no la raíz
        let f = |last: bool| if last { FontId::new(14.5, FontFamily::Name("bold".into())) } else { FontId::proportional(13.5) };
        let mut room = ui.available_width() - 30.0;
        let mut show = vec![];
        for (i, q) in parts.iter().enumerate().rev() {
            let last = i + 1 == parts.len();
            let g = elide(ui, &self.dir_name(q), f(last), if last { p.text } else { p.dim }, 220.0, 1, false);
            room -= g.size().x + 26.0;
            if room < 0.0 && !last { break }
            show.push((q.clone(), g, last));
        }
        ui.spacing_mut().item_spacing.x = 0.0;
        for (q, g, last) in show.into_iter().rev() {
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 26.0), Sense::click());
            let target = self.drag && !q.as_os_str().is_empty() && !last && ui.rect_contains_pointer(r);
            if target { self.drop_on = Some(q.clone()) }
            if resp.hovered() || target { ui.painter().rect_filled(r, 6, if target { p.sel } else { p.hover }); }
            ui.painter().galley(r.left_center() + vec2(6.0, -g.size().y / 2.0), g, p.text);
            if !last { ui.label(RichText::new(ic::CARET_RIGHT).size(11.0).color(p.dim)); }
            if resp.clicked() { if last { self.path_edit = Some(self.path.display().to_string()) } else { self.go(q) } }
            if last { resp.on_hover_text("Clic para escribir la ruta (Ctrl+L)"); }
        }
    }

    fn status(&mut self, ui: &mut Ui, p: &Pal) {
        ui.horizontal(|ui| {
            let dim = |s: String| RichText::new(s).size(12.0).color(p.dim);
            if !self.path.as_os_str().is_empty() {
                let n = self.view.len();
                let mut t = if n == 1 { "1 elemento".into() } else { format!("{n} elementos") };
                if !self.sel.is_empty() {
                    let (mut b, mut files) = (0, false);
                    for e in self.entries.iter().filter(|e| !e.dir && self.sel.contains(&e.path)) { b += e.size; files = true }
                    t += &format!(" · {} seleccionado{}", self.sel.len(), if self.sel.len() == 1 { "" } else { "s" });
                    if files { t += &format!(" ({})", ui::size(b)) }
                }
                match self.searching { Some(true) => t = format!("Buscando… {t}"), Some(false) if n >= 5000 => t += " (se muestran los primeros 5000)", _ => {} }
                ui.label(dim(t));
            }
            if self.busy > 0 || self.searching == Some(true) { ui.add(Spinner::new().size(12.0)); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(d) = self.drives.iter().find(|d| self.path.starts_with(&d.root)) { ui.label(dim(format!("{} libres", ui::size(d.free)))); }
            });
        });
    }

    fn computer(&mut self, ui: &mut Ui, p: &Pal) {
        ui.add_space(8.0);
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            ui.add_space(6.0);
            for d in &self.drives {
                let (r, resp) = ui.allocate_exact_size(vec2(252.0, 92.0), Sense::click());
                ui.painter().rect_filled(r, 10, p.card);
                if resp.hovered() { ui.painter().rect_filled(r, 10, p.hover); }
                let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink(14.0)));
                c.spacing_mut().item_spacing = vec2(8.0, 4.0);
                c.horizontal(|ui| {
                    ui.label(RichText::new(if d.removable { ic::USB } else { ic::HARD_DRIVE }).size(20.0).color(p.accent));
                    ui.add(Label::new(bold(&d.label, 14.0)).truncate());
                });
                c.add_space(4.0);
                let used = (d.total - d.free) as f32 / d.total as f32;
                ui::bar(&mut c, used, 224.0, if used > 0.9 { Color32::from_rgb(232, 72, 66) } else { p.accent });
                c.label(RichText::new(format!("{} libres de {}", ui::size(d.free), ui::size(d.total))).size(12.0).color(p.dim));
                if resp.clicked() { go = Some(d.root.clone()) }
            }
        });
        if let Some(g) = go { self.go(g) }
    }

    fn content(&mut self, ui: &mut Ui, p: &Pal) -> usize {
        if let Some(e) = self.error.clone().or_else(|| {
            (self.view.is_empty() && !self.loading && self.searching != Some(true)).then(|| {
                if !self.search.is_empty() || self.searching.is_some() { "Sin resultados." } else { "Esta carpeta está vacía." }.to_string()
            })
        }) {
            let r = ui.interact(ui.max_rect(), ui.id().with("empty"), Sense::click());
            r.context_menu(|ui| self.menu_bg(ui));
            ui.painter().text(r.rect.center(), Align2::CENTER_CENTER, e, FontId::proportional(14.0), p.dim);
            return 1;
        }
        if self.cfg.list_view { self.header(ui, p) }
        let list = self.cfg.list_view;
        let mut cols = 1;
        ScrollArea::vertical().id_salt(&self.path).auto_shrink(false).drag_to_scroll(false).show_viewport(ui, |ui, vp| {
            let w = ui.available_width() - 8.0;
            let cell = if list { vec2(w, 30.0) } else { cols = ((w / 118.0) as usize).max(1); vec2(w / cols as f32, 132.0) };
            let n = self.view.len();
            let rows = n.div_ceil(cols);
            let (full, _) = ui.allocate_exact_size(vec2(w, (rows as f32 * cell.y + 24.0).max(vp.height())), Sense::hover());
            let at = |i: usize| Rect::from_min_size(full.min + vec2((i % cols) as f32 * cell.x, (i / cols) as f32 * cell.y), cell);

            let bg = ui.interact(full, ui.id().with("bg"), Sense::click_and_drag());
            let mods = ui.input(|i| i.modifiers);
            if bg.clicked() { if !mods.command && !mods.shift { self.sel.clear() } }
            if bg.secondary_clicked() { self.sel.clear() }
            bg.context_menu(|ui| self.menu_bg(ui));
            if bg.drag_started_by(PointerButton::Primary) { self.marquee = ui.input(|i| i.pointer.press_origin()).map(|o| o - full.min.to_vec2()) }
            let band = match (self.marquee, ui.input(|i| i.pointer.latest_pos())) {
                (Some(o), Some(m)) if bg.dragged_by(PointerButton::Primary) => {
                    let r = Rect::from_two_pos(o + full.min.to_vec2(), m);
                    let (a, b) = (((r.top() - full.top()) / cell.y).max(0.0) as usize, ((r.bottom() - full.top()) / cell.y).max(0.0) as usize);
                    if !mods.command { self.sel.clear() }
                    for i in a * cols..((b + 1) * cols).min(n) {
                        if at(i).shrink(if list { 0.0 } else { 14.0 }).intersects(r) { self.sel.insert(self.entries[self.view[i]].path.clone()); }
                    }
                    ui.scroll_to_rect(Rect::from_center_size(m, vec2(1.0, 30.0)), None);
                    Some(r)
                }
                _ => { self.marquee = None; None }
            };

            if std::mem::take(&mut self.scroll_to) {
                if let Some(i) = self.cursor.as_ref().and_then(|c| self.view.iter().position(|&i| self.entries[i].path == *c)) {
                    ui.scroll_to_rect(at(i), None);
                }
            }
            let first = (vp.top() / cell.y).max(0.0) as usize * cols;
            let last = (((vp.bottom() / cell.y).ceil() as usize) * cols).min(n);
            for i in first.min(n)..last {
                // la vista puede cambiar en el medio si un clic navega
                let Some(e) = self.view.get(i).and_then(|&j| self.entries.get(j)).cloned() else { break };
                self.item(ui, p, &e, at(i), i, list);
            }
            if let Some(r) = band {
                ui.painter().rect(r, 3, p.accent.gamma_multiply(0.14), Stroke::new(1.0_f32, p.accent.gamma_multiply(0.7)), StrokeKind::Inside);
            }
        });
        cols
    }

    fn header(&mut self, ui: &mut Ui, p: &Pal) {
        let w = ui.available_width() - 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
        for (k, (t, x, cw)) in columns(w).into_iter().enumerate() {
            let c = Rect::from_min_size(pos2(r.left() + x, r.top()), vec2(cw, 26.0));
            let resp = ui.interact(c, ui.id().with(("col", k)), Sense::click());
            let on = self.cfg.sort as usize == k;
            let a = if on { if self.cfg.desc { ic::CARET_DOWN } else { ic::CARET_UP } } else { "" };
            ui.painter().text(c.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("{t} {a}"), FontId::proportional(12.0), if on || resp.hovered() { p.text } else { p.dim });
            if resp.clicked() {
                self.cfg.desc = if on { !self.cfg.desc } else { k == 1 || k == 3 };
                self.cfg.sort = k as u8;
                self.save_cfg();
                self.rebuild();
            }
        }
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0_f32, p.line));
    }

    fn item(&mut self, ui: &mut Ui, p: &Pal, e: &Entry, cell: Rect, idx: usize, list: bool) {
        let r = if list { cell.shrink2(vec2(2.0, 0.5)) } else { cell.shrink2(vec2(4.0, 3.0)) };
        let resp = ui.interact(r, Id::new(("item", &e.path)), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, self.sel.contains(&e.path), &e.name));
        let mods = ui.input(|i| i.modifiers);
        let renaming = self.rename.as_ref().is_some_and(|(q, ..)| *q == e.path);
        if resp.clicked() { ui.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) }); self.select(&e.path, mods) }
        if resp.secondary_clicked() && !self.sel.contains(&e.path) { self.select(&e.path, Modifiers::NONE) }
        if resp.drag_started_by(PointerButton::Primary) && !renaming {
            if !self.sel.contains(&e.path) { self.select(&e.path, Modifiers::NONE) }
            self.drag = true;
        }
        let sel = self.sel.contains(&e.path);
        let target = self.drag && e.dir && !sel && ui.rect_contains_pointer(r);
        if target { self.drop_on = Some(e.path.clone()) }
        if sel || target {
            ui.painter().rect_filled(r, 8, p.sel);
        } else if resp.hovered() && !self.drag {
            ui.painter().rect_filled(r, 8, p.hover);
        } else if list && idx % 2 == 1 {
            ui.painter().rect_filled(r, 8, p.hover.gamma_multiply(0.35));
        }
        let ghost = if e.attr & 2 != 0 || self.cut.contains(&e.path) { 0.5 } else { 1.0 };
        let (box_, sz) = if list { (Rect::from_center_size(r.left_center() + vec2(19.0, 0.0), Vec2::splat(20.0)), 20.0) } else { (Rect::from_center_size(pos2(r.center().x, r.top() + 44.0), Vec2::splat(68.0)), 68.0) };
        if e.dir {
            folder(ui.painter(), box_, ghost);
        } else {
            self.file_icon(ui, p, e, box_, ghost);
        }
        if e.attr & 0x400 != 0 && e.ext != "lnk" && !ops::is_cloud_only(e.attr) && e.dir {
            ui.painter().text(box_.left_bottom() + vec2(sz * 0.12, -sz * 0.12), Align2::CENTER_CENTER, ic::ARROW_BEND_UP_RIGHT, FontId::proportional((sz * 0.25).max(10.0)), Color32::WHITE);
        }
        let col = p.text.gamma_multiply(ghost);
        let cols = columns(cell.width());
        if renaming {
            let tr = if list { Rect::from_min_size(pos2(r.left() + 34.0, r.top() + 2.0), vec2(cols[0].2 - 44.0, 25.0)) } else { Rect::from_min_size(pos2(r.left(), r.top() + 84.0), vec2(r.width(), 25.0)) };
            self.rename_box(ui, tr, e);
        } else if list {
            let g = elide(ui, &e.name, FontId::proportional(13.5), col, cols[0].2 - 46.0, 1, false);
            ui.painter().galley(r.left_center() + vec2(36.0, -g.size().y / 2.0), g, col);
            let kind = if e.dir { "Carpeta".into() } else if e.ext.is_empty() { "Archivo".into() } else { e.ext.to_uppercase() };
            let kind = if self.searching.is_some() { e.path.parent().and_then(|d| d.strip_prefix(&self.path).ok()).map(|d| d.display().to_string()).unwrap_or_default() } else { kind };
            for (k, t) in [(1, ops::date(e.mtime)), (2, kind), (3, if e.dir { "—".into() } else { ui::size(e.size) })] {
                let g = elide(ui, &t, FontId::proportional(12.5), p.dim, cols[k].2 - 12.0, 1, false);
                ui.painter().galley(pos2(cell.left() + cols[k].1 + 8.0, r.center().y - g.size().y / 2.0), g, p.dim);
            }
        } else {
            let g = elide(ui, &e.name, FontId::proportional(12.5), col, r.width() - 10.0, 2, true);
            ui.painter().galley(pos2(r.center().x, r.top() + 86.0), g, col);
        }
        if self.searching.is_some() && !list { resp.clone().on_hover_text(e.path.display().to_string()); }
        resp.context_menu(|ui| self.menu_item(ui, e));
        if resp.double_clicked() && !mods.command && !mods.shift { self.open(&e.path) }
        if resp.middle_clicked() && e.dir { self.new_window(e.path.clone()) }
    }

    fn file_icon(&mut self, ui: &Ui, p: &Pal, e: &Entry, b: Rect, ghost: f32) {
        let x = e.ext.as_str();
        let thumb = (IMG.contains(&x) || THUMB.contains(&x)) && !ops::is_cloud_only(e.attr);
        let key = if thumb || OWN.contains(&x) { format!("{}|{}", e.path.display(), e.mtime) } else { format!("ext:{x}") };
        match self.icons.get(&key, &e.path.to_string_lossy(), if thumb { 192 } else { 96 }, !thumb) {
            Some(t) => {
                let s = t.size_vec2();
                let k = (b.width() / s.x).min(b.height() / s.y).min(if thumb { f32::MAX } else { 2.2 });
                let r = Rect::from_center_size(b.center(), s * k);
                Image::new(&t).corner_radius(if thumb { 4 } else { 0 }).tint(Color32::WHITE.gamma_multiply(ghost)).paint_at(ui, r);
            }
            None => {
                // hoja neutra mientras carga
                let r = Rect::from_center_size(b.center(), b.size() * vec2(0.7, 0.88));
                ui.painter().rect(r, (b.width() * 0.08) as u8, if p.dark { Color32::from_gray(74) } else { Color32::WHITE }, Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
            }
        }
    }

    fn rename_box(&mut self, ui: &mut Ui, r: Rect, e: &Entry) {
        let Some((_, t, first)) = &mut self.rename else { return };
        let id = Id::new("rename");
        let resp = ui.put(r, TextEdit::singleline(t).id(id).margin(Margin::symmetric(6, 4)));
        if std::mem::take(first) {
            resp.request_focus();
            // seleccionar el nombre sin la extensión
            let n = if e.dir { t.chars().count() } else { e.path.file_stem().map_or(0, |s| s.to_string_lossy().chars().count()) };
            let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(n))));
            st.store(ui.ctx(), id);
        } else if resp.lost_focus() {
            let esc = ui.input(|i| i.key_pressed(Key::Escape));
            self.end_rename(!esc);
            // que ese mismo Enter no abra el archivo
            ui.input_mut(|i| { i.consume_key(Modifiers::NONE, Key::Enter); i.consume_key(Modifiers::NONE, Key::Escape) });
        }
    }

    fn menu_item(&mut self, ui: &mut Ui, e: &Entry) {
        ui.set_min_width(210.0);
        let one = self.sel.len() <= 1;
        let mut b = |icon: &str, t: &str| { let r = ui.button(format!("{icon}  {t}")).clicked(); if r { ui.close_menu() } r };
        if b(ic::ARROW_SQUARE_OUT, "Abrir") { let v = self.selected(); if v.len() <= 15 { v.iter().for_each(|p| self.open(p)) } }
        if one && e.dir && b(ic::BROWSERS, "Abrir en otra ventana") { self.new_window(e.path.clone()) }
        if one && !e.dir && b(ic::APP_WINDOW, "Abrir con…") { shell::open_with(&e.path.to_string_lossy()) }
        if one && b(ic::EYE, "Vista rápida (Espacio)") { self.quick_look(e.path.clone()) }
        if self.searching.is_some() && b(ic::FOLDER_OPEN, "Ir a su carpeta") { if let Some(d) = e.path.parent() { self.go(d.into()); self.select_after = Some(e.path.clone()) } }
        if b(ic::SCISSORS, "Cortar") { self.copy(true) }
        if b(ic::COPY, "Copiar") { self.copy(false) }
        if b(ic::LINK, "Copiar ruta") { let v: Vec<_> = self.selected().iter().map(|p| p.display().to_string()).collect(); self.ctx.copy_text(v.join("\r\n")) }
        if one && b(ic::PENCIL_SIMPLE, "Renombrar (F2)") { self.start_rename(&e.path) }
        if b(ic::TRASH, "Mover a la papelera (Supr)") { let v = self.selected(); self.op(Op::Trash, v, None) }
        if b(ic::DOTS_THREE, "Más opciones de Windows…") {
            let send = self.send();
            ops::native_menu(self.selected(), move || send(Msg::Refresh));
        }
        if one && b(ic::INFO, "Propiedades") { ops::properties(&e.path) }
    }

    fn menu_bg(&mut self, ui: &mut Ui) {
        ui.set_min_width(210.0);
        let mut b = |icon: &str, t: &str, on: bool| { let r = ui.add_enabled(on, Button::new(format!("{icon}  {t}"))).clicked(); if r { ui.close_menu() } r };
        let here = self.searching.is_none();
        if b(ic::FOLDER_PLUS, "Nueva carpeta", here) { self.new_folder() }
        if b(ic::CLIPBOARD, "Pegar", here && ops::clip_has_files()) { self.paste() }
        if b(ic::TERMINAL_WINDOW, "Abrir terminal acá", true) { if let Err(e) = ops::terminal(&self.path) { self.say(e) } }
        if b(ic::ARROWS_CLOCKWISE, "Actualizar (F5)", here) { self.reload() }
        let sorts = ["Nombre", "Fecha", "Tipo", "Tamaño"];
        for (k, t) in sorts.iter().enumerate() {
            let on = self.cfg.sort as usize == k;
            if b(if on { ic::CHECK } else { ic::ARROWS_DOWN_UP }, &format!("Ordenar por {}", t.to_lowercase()), true) {
                self.cfg.desc = if on { !self.cfg.desc } else { k == 1 || k == 3 };
                self.cfg.sort = k as u8;
                self.save_cfg();
                self.rebuild();
            }
        }
        if b(ic::INFO, "Propiedades de la carpeta", true) { ops::properties(&self.path) }
    }

    fn ask_window(&mut self, ctx: &Context, p: &Pal) {
        let Some((op, src, dst, n)) = &self.ask else { return };
        let mut pick = None;
        let r = Modal::new(Id::new("choque")).frame(Frame::popup(&ctx.style()).inner_margin(18).corner_radius(12)).show(ctx, |ui| {
            ui.set_width(400.0);
            let t = if *n == 1 {
                let f = src.iter().find(|s| ops::clashes(std::slice::from_ref(s), dst) > 0).and_then(|s| s.file_name()).unwrap_or_default();
                format!("«{}» ya existe en «{}»", f.to_string_lossy(), self.dir_name(dst))
            } else {
                format!("{n} elementos ya existen en «{}»", self.dir_name(dst))
            };
            ui.label(bold(t, 15.0));
            ui.add_space(4.0);
            ui.label(RichText::new("Si reemplazás, lo que está en el destino se pierde. En carpetas, se combina el contenido.").color(p.dim));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Conservar ambos").clicked() { pick = Some(Clash::KeepBoth) }
                if ui.button(RichText::new("Reemplazar").color(Color32::from_rgb(232, 72, 66))).clicked() { pick = Some(Clash::Replace) }
                if ui.button("Cancelar").clicked() { pick = Some(Clash::None) }
            });
        });
        if let Some(c) = pick {
            let (op, src, dst, _) = (*op, src.clone(), dst.clone(), ());
            self.ask = None;
            if c != Clash::None { self.start_op(op, src, Some(dst), c) }
        } else if r.should_close() {
            self.ask = None;
        }
    }

    fn quick_window(&mut self, ctx: &Context, p: &Pal) {
        let Some((path, kind)) = &self.quick else { return };
        let Some(e) = self.entries.iter().find(|e| e.path == *path).cloned() else { self.quick = None; return };
        let scr = ctx.screen_rect();
        let max = vec2((scr.width() - 160.0).min(900.0), (scr.height() - 170.0).min(700.0)).max(vec2(240.0, 160.0));
        let mut close = false;
        let (mut open, mut img) = (false, None);
        if matches!(kind, Preview::Image) { img = self.icons.get(&format!("big|{}|{}", e.path.display(), e.mtime), &e.path.to_string_lossy(), 1024, false) }
        let text = if let Preview::Text(t) = kind { Some(t.clone()) } else { None };
        let is_img = matches!(kind, Preview::Image);
        Area::new(Id::new("ql-bg")).order(Order::Middle).fixed_pos(scr.min).show(ctx, |ui| {
            let r = ui.allocate_rect(scr, Sense::click());
            ui.painter().rect_filled(scr, 0, Color32::from_black_alpha(90));
            close |= r.clicked();
        });
        Area::new(Id::new("ql")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            Frame::window(ui.style()).inner_margin(12).show(ui, |ui| {
                ui.set_max_width(max.x);
                let w = if text.is_some() { max.x } else if let Some(t) = &img { let s = t.size_vec2(); (s.x * (max.x / s.x).min(max.y / s.y).min(1.5)).max(260.0) } else { 340.0 };
                ui.set_width(w);
                ui.horizontal(|ui| {
                    if icon_btn(ui, ic::X, "Cerrar (Espacio)", false, true).clicked() { close = true }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Abrir").clicked() { open = true }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(bold(&e.name, 14.0)).truncate()));
                    });
                });
                ui.add_space(6.0);
                if let Some(t) = &img {
                    let s = t.size_vec2();
                    ui.vertical_centered(|ui| ui.add(Image::new(t).fit_to_exact_size(s * (max.x / s.x).min(max.y / s.y).min(1.5)).corner_radius(6)));
                } else if let Some(t) = &text {
                    ScrollArea::both().max_height(max.y).auto_shrink([false, true]).show(ui, |ui| ui.add(Label::new(RichText::new(t).monospace()).extend()));
                } else {
                    ui.vertical_centered(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(110.0, 110.0), Sense::hover());
                        if e.dir { folder(ui.painter(), r, 1.0) } else { self.file_icon(ui, p, &e, r, 1.0) }
                        if is_img { ui.add(Spinner::new()); }
                        ui.add_space(6.0);
                        if !e.dir { ui.label(ui::size(e.size)); }
                        ui.label(RichText::new(format!("Modificado {}", ops::date(e.mtime))).color(p.dim));
                    });
                }
            });
        });
        if open { self.open(&e.path) }
        if close || open { self.quick = None }
    }
}

/// (título, x, ancho)
fn columns(w: f32) -> [(&'static str, f32, f32); 4] {
    let (d, t, s) = (142.0, 100.0, 84.0);
    let n = (w - d - t - s).max(120.0);
    [("Nombre", 0.0, n), ("Fecha", n, d), ("Tipo", n + d, t), ("Tamaño", n + d + t, s)]
}

/// Carpeta con pestaña en diagonal, la misma forma que las tarjetas del Inicio.
pub fn folder(pt: &Painter, b: Rect, a: f32) {
    let (w, h) = (b.width(), b.height());
    let at = |x: f32, y: f32| b.min + vec2(w * x, h * y);
    let r = |x: f32, y: f32, ww: f32, hh: f32| Rect::from_min_size(at(x, y), vec2(w * ww, h * hh));
    let k = (w * 0.1).max(2.0) as u8;
    let k2 = ui::rgb(ui::tema().second);
    let (back, front) = (k2.lerp_to_gamma(Color32::BLACK, 0.28).gamma_multiply(a), k2.lerp_to_gamma(Color32::WHITE, 0.12).gamma_multiply(a));
    pt.rect_filled(r(0.04, 0.13, 0.36, 0.4), k, back);
    pt.add(Shape::convex_polygon(vec![at(0.3, 0.13), at(0.36, 0.13), at(0.41, 0.155), at(0.52, 0.25), at(0.3, 0.3)], back, Stroke::NONE));
    pt.rect_filled(r(0.04, 0.23, 0.92, 0.55), k, back);
    pt.rect_filled(r(0.04, 0.33, 0.92, 0.53), k, front);
}
