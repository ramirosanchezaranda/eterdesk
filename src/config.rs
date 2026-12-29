use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Pin {
    pub name: String,
    /// Ruta a un .exe o "shell:AppsFolder\<AUMID>"
    pub target: String,
    #[serde(default)]
    pub args: String,
    /// De dónde sacar el ícono si no es del target (por ejemplo un .lnk)
    #[serde(default)]
    pub icon: String,
}

/// Lo escribe solo el dock.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DockCfg {
    pub first_run_done: bool,
    /// versión de la configuración, para migrar
    pub rev: u8,
    pub pins: Vec<Pin>,
    pub icon_size: i32,
    pub magnify: bool,
    pub autohide: bool,
    pub hide_taskbar: bool,
    /// La tecla Windows abre nuestro Inicio
    pub win_key: bool,
    /// carteles de notificaciones de eterDesk en vez de los de Windows
    pub carteles: bool,
    /// Estado original de la barra de Windows mientras la tenemos oculta
    pub saved_taskbar_state: Option<u32>,
}

impl Default for DockCfg {
    fn default() -> Self {
        DockCfg {
            first_run_done: false,
            rev: 0,
            pins: vec![],
            icon_size: 48,
            magnify: true,
            autohide: false,
            hide_taskbar: false,
            win_key: true,
            carteles: true,
            saved_taskbar_state: None,
        }
    }
}

/// Lo escribe solo el panel de recursos.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct EcoCfg {
    /// Nombres de exe en minúscula
    pub apps: Vec<String>,
}

/// Lo escribe solo el explorador.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct FilesCfg {
    pub list_view: bool,
    pub show_hidden: bool,
    pub sort: u8,
    pub desc: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Slot {
    App(String),
    Folder { name: String, apps: Vec<String> },
}

/// Lo escribe solo el Inicio.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct InicioCfg {
    pub slots: Vec<Slot>,
    /// cuántas veces se abrió cada app desde el Inicio: ordena la búsqueda
    pub uses: std::collections::HashMap<String, u32>,
    /// apps que el usuario sacó del Inicio
    pub hidden: Vec<String>,
    /// notas por día, "2026-12-27"
    pub notes: std::collections::BTreeMap<String, String>,
}

pub fn dir() -> PathBuf {
    let d = dirs::config_dir().unwrap_or_else(std::env::temp_dir).join(crate::APP);
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn load<T: DeserializeOwned + Default>(file: &str) -> T {
    std::fs::read(dir().join(file)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save<T: Serialize>(file: &str, v: &T) {
    let (tmp, dst) = (dir().join(format!("{file}.tmp")), dir().join(file));
    if let Ok(b) = serde_json::to_vec_pretty(v) {
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, dst);
        }
    }
}
