//! Carga de íconos y miniaturas en segundo plano.
use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use eterdesk::icono::{self, Estilo};
use eterdesk::shell::{self, Bitmap};
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Condvar, Mutex};

struct Job {
    key: String,
    path: String,
    size: i32,
    icon_only: bool,
    /// placa de este tamaño y estilo
    fit: Option<(i32, Estilo)>,
}
type Queue = Arc<(Mutex<VecDeque<Job>>, Condvar)>;

pub struct Icons {
    q: Queue,
    rx: mpsc::Receiver<(String, Option<Bitmap>)>,
    map: HashMap<String, Option<TextureHandle>>,
}

impl Icons {
    pub fn new(ctx: &Context) -> Self {
        let q: Queue = Default::default();
        let (tx, rx) = mpsc::channel();
        for _ in 0..3 {
            let (q, tx, ctx) = (q.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                shell::com_init();
                loop {
                    let mut l = q.0.lock().unwrap();
                    let j = loop {
                        // lo último pedido es lo que se está viendo
                        match l.pop_back() {
                            Some(j) => break j,
                            None => l = q.1.wait(l).unwrap(),
                        }
                    };
                    drop(l);
                    let b = match j.fit { Some((n, e)) => shell::app_icon_for(&j.path).map(|b| icono::adaptar(&b, n, e)), None => shell::image(&j.path, j.size, j.icon_only) };
                    if tx.send((j.key, b)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Icons { q, rx, map: HashMap::new() }
    }

    pub fn poll(&mut self, ctx: &Context) {
        for (k, b) in self.rx.try_iter().take(24) {
            let t = b.map(|b| {
                let px = b.px.chunks_exact(4).map(|p| Color32::from_rgba_premultiplied(p[2], p[1], p[0], p[3])).collect();
                ctx.load_texture(&k, ColorImage { size: [b.w as usize, b.h as usize], pixels: px }, TextureOptions { mipmap_mode: Some(eframe::egui::TextureFilter::Linear), ..TextureOptions::LINEAR })
            });
            self.map.insert(k, t);
        }
    }

    pub fn get(&mut self, key: &str, path: &str, size: i32, icon_only: bool) -> Option<TextureHandle> {
        self.ask(key, path, size, icon_only, None)
    }

    /// Ícono adaptado a la placa común.
    pub fn app(&mut self, id: &str, path: &str, e: Estilo) -> Option<TextureHandle> {
        self.ask(&format!("{id}|{e:?}"), path, 256, true, Some((192, e)))
    }

    fn ask(&mut self, key: &str, path: &str, size: i32, icon_only: bool, fit: Option<(i32, Estilo)>) -> Option<TextureHandle> {
        if let Some(t) = self.map.get(key) {
            return t.clone();
        }
        self.map.insert(key.into(), None);
        self.q.0.lock().unwrap().push_back(Job { key: key.into(), path: path.into(), size, icon_only, fit });
        self.q.1.notify_one();
        None
    }

    /// Al cambiar de carpeta: descartar lo pendiente y no acumular texturas sin límite.
    pub fn trim(&mut self) {
        for j in self.q.0.lock().unwrap().drain(..) {
            self.map.remove(&j.key);
        }
        if self.map.len() > 900 {
            self.map.clear();
        }
    }
}
