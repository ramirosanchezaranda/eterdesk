//! Personalización de eterDesk. Lo escribe Ajustes; lo leen el dock, el Inicio y el explorador.
use serde::{Deserialize, Serialize};

pub type Rgb = [u8; 3];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Tema {
    /// 0 como Windows, 1 claro, 2 oscuro
    pub mode: u8,
    /// Foco, día de hoy, app activa
    pub accent: Rgb,
    /// Carpetas, íconos y enlaces
    pub second: Rgb,
    /// 0 Inter Tight, 1 ZT Formom
    pub title_font: u8,
    pub glow: usize,
    /// 0 fondo de pantalla, 1 resplandor, 2 negro
    pub start_bg: u8,
    pub cols: usize,
    pub rows: usize,
    pub icon: f32,
    pub dim: f32,
    pub w_time: bool,
    pub w_sys: bool,
    pub w_cal: bool,
    pub name: String,
    pub h12: bool,
    pub anim: bool,
    /// transiciones con rebote suave; si no, parejas
    pub elastica: bool,
    pub dock_alpha: u8,
    pub dock_mag: f32,
    pub dock_bounce: bool,
    pub dock_dots: bool,
    pub dock_monitor: bool,
    pub dock_trash: bool,
    pub dock_clock: bool,
    /// notificaciones, red, sonido, batería e íconos junto al reloj
    pub dock_status: bool,
    /// 0 placa, 1 vidrio, 2 monocromo
    pub icons: u8,
    /// El dock en tres islas separadas; false = una barra corrida
    pub islas: bool,
    /// en el Inicio, widgets a la izquierda de las apps
    pub w_left: bool,
    /// íconos de eterDesk para las herramientas que trae Windows
    pub propios: bool,
}

impl Default for Tema {
    fn default() -> Self {
        Tema {
            mode: 0, accent: [217, 240, 92], second: [106, 166, 218], title_font: 0, glow: 0, start_bg: 0, cols: 6, rows: 4, icon: 1.0, dim: 1.0,
            w_time: true, w_sys: true, w_cal: true, name: String::new(), h12: false, anim: true, dock_alpha: 195, dock_mag: 1.65, dock_bounce: true,
            dock_dots: true, dock_monitor: true, dock_trash: true, dock_clock: true, dock_status: true, icons: 0, islas: false, w_left: true, propios: true, elastica: true,
        }
    }
}

impl Tema {
    pub fn load() -> Tema {
        let mut t: Tema = crate::config::load("tema.json");
        // un archivo editado a mano no puede romper la interfaz
        t.cols = t.cols.clamp(4, 9);
        t.rows = t.rows.clamp(3, 6);
        t.icon = t.icon.clamp(0.6, 1.3);
        t.dim = t.dim.clamp(0.0, 2.0);
        t.dock_mag = t.dock_mag.clamp(1.1, 2.2);
        t.dock_alpha = t.dock_alpha.max(60);
        t.glow = t.glow.min(GLOWS.len() - 1);
        t
    }
    pub fn save(&self) {
        crate::config::save("tema.json", self);
    }
}

pub struct Glow {
    pub name: &'static str,
    pub rim: [f32; 3],
    pub hot: [f32; 3],
    pub halo: [f32; 3],
    pub sky: [f32; 3],
    pub core: [f32; 3],
}

pub const GLOWS: [Glow; 6] = [
    Glow { name: "Eclipse", rim: [0.97, 0.45, 0.24], hot: [1.0, 0.82, 0.68], halo: [0.32, 0.47, 0.95], sky: [0.30, 0.42, 0.72], core: [0.42, 0.14, 0.10] },
    Glow { name: "Plata", rim: [0.72, 0.76, 0.86], hot: [1.0, 1.0, 1.0], halo: [0.36, 0.52, 0.95], sky: [0.22, 0.28, 0.42], core: [0.16, 0.18, 0.24] },
    Glow { name: "Aurora", rim: [0.55, 0.90, 0.38], hot: [0.93, 1.0, 0.70], halo: [0.12, 0.62, 0.60], sky: [0.36, 0.26, 0.66], core: [0.05, 0.22, 0.20] },
    Glow { name: "Magenta", rim: [0.95, 0.26, 0.66], hot: [1.0, 0.78, 0.55], halo: [0.48, 0.24, 0.86], sky: [0.30, 0.22, 0.62], core: [0.36, 0.06, 0.24] },
    Glow { name: "Brasa", rim: [0.95, 0.22, 0.10], hot: [1.0, 0.70, 0.36], halo: [0.60, 0.10, 0.08], sky: [0.26, 0.08, 0.08], core: [0.36, 0.05, 0.03] },
    Glow { name: "Salvia", rim: [0.72, 0.78, 0.58], hot: [0.97, 0.98, 0.86], halo: [0.32, 0.46, 0.34], sky: [0.20, 0.30, 0.26], core: [0.16, 0.20, 0.12] },
];

/// Combinaciones de un clic: (nombre, resplandor, acento, secundario, tipografía de títulos)
pub const TEMAS: [(&str, usize, Rgb, Rgb, u8); 6] = [
    ("eterDesk", 0, [217, 240, 92], [106, 166, 218], 0),
    ("eterCore", 1, [130, 170, 255], [168, 182, 212], 1),
    ("Aurora", 2, [178, 236, 110], [92, 186, 176], 0),
    ("Magenta", 3, [223, 255, 58], [226, 110, 184], 0),
    ("Brasa", 4, [255, 138, 76], [226, 92, 70], 1),
    ("Salvia", 5, [225, 229, 172], [150, 168, 132], 1),
];

/// Cambios al dock pedidos por Ajustes. Lo que viene en None no se toca.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct DockPatch {
    pub icon_size: Option<i32>,
    pub magnify: Option<bool>,
    pub autohide: Option<bool>,
    pub hide_taskbar: Option<bool>,
    pub win_key: Option<bool>,
    pub carteles: Option<bool>,
}
