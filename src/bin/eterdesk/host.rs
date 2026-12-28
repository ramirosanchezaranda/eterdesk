//! Lo que un widget necesita para dibujarse, igual en el Inicio que en el escritorio.
use crate::glass::{card, glass, Fill, Wall};
use crate::widgets::{self, Act, Spec, Widget};
use crate::ui;
use eframe::egui::*;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub struct Host {
    ctx: Context,
    pub data: HashMap<String, (Instant, Option<Result<Value, String>>)>,
    glows: HashMap<(i32, i32, usize), TextureHandle>,
    sys: HashMap<&'static str, String>,
    tx: mpsc::Sender<(String, Result<Value, String>)>,
    rx: mpsc::Receiver<(String, Result<Value, String>)>,
}

/// Un widget y dónde está en el escritorio, en puntos.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Puesto { pub x: f32, pub y: f32, pub w: Widget }

pub fn hot() -> Color32 { ui::rgb(ui::tema().accent) }

/// Misma escala que el Inicio, para que un widget no cambie de tamaño al pasar de uno a otro.
pub fn escala(scr: Rect) -> f32 { (scr.height() / 900.0).min(scr.width() / 1440.0).clamp(0.6, 1.8) }
pub fn medida(sp: &Spec, s: f32) -> Vec2 {
    let (c, h) = widgets::units(sp);
    vec2(if c == 2 { 418.0 } else { 201.0 }, 225.0 * h) * s
}

fn buzon() -> std::path::PathBuf { eterdesk::config::dir().join("pasar") }

/// Deja algo para otro proceso de eterDesk. Se escribe aparte y se renombra: el otro nunca lo ve a medias.
pub fn pasar<T: Serialize>(a: &str, v: &T) -> bool {
    let d = buzon();
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let (t, f) = (d.join(format!("{n}.tmp")), d.join(format!("{a}-{n}.json")));
    std::fs::create_dir_all(&d).is_ok() && serde_json::to_vec(v).is_ok_and(|b| std::fs::write(&t, b).is_ok()) && std::fs::rename(t, f).is_ok()
}

pub fn recibir<T: DeserializeOwned>(a: &str) -> Vec<T> {
    let mut v: Vec<_> = std::fs::read_dir(buzon()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{a}-")))).collect();
    v.sort();
    v.into_iter().filter_map(|p| { let r = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()); let _ = std::fs::remove_file(p); r }).collect()
}

impl Host {
    pub fn new(ctx: &Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Host { ctx: ctx.clone(), data: HashMap::new(), glows: HashMap::new(), sys: HashMap::new(), tx, rx }
    }

    pub fn poll(&mut self) {
        while let Ok((u, r)) = self.rx.try_recv() { self.data.insert(u, (Instant::now(), Some(r))); }
    }

    /// Pide los datos de un widget si faltan o ya están viejos.
    pub fn fetch(&mut self, sp: &Spec) {
        if sp.fuente.is_empty() { return }
        let every = Duration::from_secs((sp.cada_minutos.clamp(5.0, 1440.0) * 60.0) as u64);
        let fresh = match self.data.get(&sp.fuente) {
            Some((t, None)) => t.elapsed().as_secs() < 30,
            Some((t, Some(Ok(_)))) => t.elapsed() < every,
            Some((t, Some(Err(_)))) => t.elapsed().as_secs() < 60,
            None => false,
        };
        if fresh { return }
        // mientras llega lo nuevo se sigue viendo lo anterior
        let old = self.data.remove(&sp.fuente).and_then(|x| x.1).filter(|x| x.is_ok());
        let at = if old.is_some() { Instant::now().checked_sub(every.saturating_sub(Duration::from_secs(30))).unwrap_or_else(Instant::now) } else { Instant::now() };
        self.data.insert(sp.fuente.clone(), (at, old));
        let (u, t, c) = (sp.fuente.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || { let r = widgets::fetch(&u); let _ = t.send((u, r)); c.request_repaint() });
    }

    pub fn sys_vars(&mut self, cpu: f32, mem: (u64, u64)) {
        use windows::Win32::{Storage::FileSystem::GetDiskFreeSpaceExW, System::Power::*, System::SystemInformation::GetLocalTime};
        let t = unsafe { GetLocalTime() };
        let mut free = 0u64;
        let mut p = SYSTEM_POWER_STATUS::default();
        unsafe { let _ = GetDiskFreeSpaceExW(windows::core::w!("C:\\"), Some(&mut free), None, None); let _ = GetSystemPowerStatus(&mut p); }
        const D: [&str; 7] = ["Domingo", "Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado"];
        const M: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
        let h12 = ui::tema().h12;
        self.sys = HashMap::from([
            ("hora", if h12 { format!("{}:{:02}", (t.wHour + 11) % 12 + 1, t.wMinute) } else { format!("{:02}:{:02}", t.wHour, t.wMinute) }),
            ("fecha", format!("{:02}/{:02}/{}", t.wDay, t.wMonth, t.wYear)),
            ("fecha_larga", format!("{} {} de {}", D[t.wDayOfWeek as usize % 7], t.wDay, M[(t.wMonth as usize + 11) % 12])),
            ("cpu", format!("{:.0}", cpu * 100.0)), ("ram", format!("{:.0}", mem.0 as f64 * 100.0 / mem.1.max(1) as f64)),
            ("ram_gb", ui::size(mem.0)), ("disco_libre", ui::size(free)), ("bateria", if p.BatteryLifePercent > 100 { "sin batería".into() } else { format!("{} %", p.BatteryLifePercent) }),
        ]);
    }

    pub fn plate(&mut self, ui: &Ui, wall: &Wall, scr: Rect, r: Rect, color: &str, s: f32) {
        let p = ui.painter().clone();
        let ra = 30.0 * s;
        match widgets::colors(color, hot()).0 {
            Some(c) => { p.rect_filled(r, ra as u8, c); }
            None if color == "resplandor" => {
                let k = (r.width() as i32, r.height() as i32, ui::tema().glow);
                if self.glows.len() > 24 { self.glows.clear() }
                let t = self.glows.entry(k).or_insert_with(|| { let (w, h) = (r.width(), r.height()); card(ui.ctx(), "resplandor", w, h, &[(0.0, 0.0, ra), (w, 0.0, ra), (w, h, ra), (0.0, h, ra)], Fill::Glow(k.2)) });
                p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                p.rect_filled(r, ra as u8, Color32::from_black_alpha(120)); // el texto se lee también sobre el halo
            }
            None => glass(&p, wall, scr, r, ra, 140, 1.0),
        }
    }

    pub fn paint(&self, ui: &mut Ui, r: Rect, w: &mut Widget, s: f32, live: bool) -> Vec<Act> {
        let sys = |k: &str| self.sys.get(k).cloned();
        let data = self.data.get(&w.spec.fuente).and_then(|x| x.1.as_ref());
        widgets::draw(ui, r, w, &widgets::Env { sys: &sys, data, hot: hot(), s }, live)
    }
}
