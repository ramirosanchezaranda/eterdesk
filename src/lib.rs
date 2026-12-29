pub mod avisos;
pub mod estado;
pub mod red;
pub mod sonido;
pub mod config;
pub mod dibujo;
pub mod eco;
pub mod icono;
pub mod shell;
pub mod startup;
pub mod taskbar;
pub mod tema;

pub const APP: &str = "eterDesk";
pub const DOCK_CLASS: &str = "eterDesk.Dock";
/// Mensaje al dock: releer eco.json
pub const MSG_RELOAD: u32 = 0x8000 + 40;
/// Mensaje al dock: cerrarse limpiamente
pub const MSG_QUIT: u32 = 0x8000 + 41;

/// WM_COPYDATA al dock: fijar una app (Pin en JSON)
pub const COPY_PIN: usize = 0xE7E1;
/// WM_COPYDATA al dock: cambiar opciones (DockPatch en JSON)
pub const COPY_SET: usize = 0xE7E2;
/// WM_COPYDATA al dock: mostrar un cartel (Aviso en JSON)
pub const COPY_AVISO: usize = 0xE7E3;
/// Evento que muestra u oculta el Inicio
pub const EV_INICIO: &str = "Local\\eterDesk.Inicio";
/// Evento que avisa a los widgets del escritorio que hay algo nuevo
pub const EV_ESCRITORIO: &str = "Local\\eterDesk.Escritorio";
pub const CENTRO_TITLE: &str = "eterDesk Centro";
pub const INICIO_TITLE: &str = "eterDesk Inicio";

/// Inter Tight (licencia OFL), en res/fonts
pub mod font {
    /// ZT Formom, la de la marca eterCore (libre, también para uso comercial)
    pub const FORMOM: &[u8] = include_bytes!("../res/fonts/ZTFormom.otf");
    pub const LIGHT: &[u8] = include_bytes!("../res/fonts/InterTight-Light.ttf");
    pub const REGULAR: &[u8] = include_bytes!("../res/fonts/InterTight-Regular.ttf");
    pub const MEDIUM: &[u8] = include_bytes!("../res/fonts/InterTight-Medium.ttf");
    pub const SEMIBOLD: &[u8] = include_bytes!("../res/fonts/InterTight-SemiBold.ttf");
}

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn from_wide(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

/// Hay algo peor que un panic: un panic invisible. Queda en %APPDATA%\eterDesk\error.log
pub fn log_panics(who: &'static str) {
    std::panic::set_hook(Box::new(move |i| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config::dir().join("error.log")) {
            let _ = writeln!(f, "[{who}] {i}");
        }
    }));
}
