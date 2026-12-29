//! Cambios sobre Windows. Regla: antes de tocar un valor se guarda el original en windows.json,
//! y "Volver Windows a como estaba" los repone todos.
use eterdesk::{config, tema::Rgb, wide};
use serde::{Deserialize, Serialize};
use std::path::Path;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use winreg::{enums::*, RegKey, RegValue};

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Saved {
    path: String,
    name: String,
    /// None = el valor no existía
    value: Option<(u8, Vec<u8>)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Backup {
    values: Vec<Saved>,
    animation: Option<bool>,
    classic_menu: Option<bool>,
    wallpaper: Option<String>,
}

const THEMES: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const ADV: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";
const ACCENT: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent";
const DWM: &str = "Software\\Microsoft\\Windows\\DWM";
const DESKTOP: &str = "Control Panel\\Desktop";
const CLASSIC: &str = "Software\\Classes\\CLSID\\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";

pub struct Toggle {
    pub label: &'static str,
    pub help: &'static str,
    path: &'static str,
    name: &'static str,
    on: u32,
    off: u32,
    default: bool,
}

pub const LOOK: [Toggle; 5] = [
    Toggle { label: "Apps en modo oscuro", help: "", path: THEMES, name: "AppsUseLightTheme", on: 0, off: 1, default: false },
    Toggle { label: "Windows en modo oscuro", help: "Barra de tareas, menús y centro de control", path: THEMES, name: "SystemUsesLightTheme", on: 0, off: 1, default: false },
    Toggle { label: "Transparencias", help: "", path: THEMES, name: "EnableTransparency", on: 1, off: 0, default: true },
    Toggle { label: "Color en los bordes de las ventanas", help: "", path: DWM, name: "ColorPrevalence", on: 1, off: 0, default: false },
    Toggle { label: "Color en la barra de tareas", help: "Windows lo aplica solo en modo oscuro", path: THEMES, name: "ColorPrevalence", on: 1, off: 0, default: false },
];

pub const FILES: [Toggle; 4] = [
    Toggle { label: "Mostrar extensiones de archivo", help: "", path: ADV, name: "HideFileExt", on: 0, off: 1, default: false },
    Toggle { label: "Mostrar archivos ocultos", help: "", path: ADV, name: "Hidden", on: 1, off: 2, default: false },
    Toggle { label: "El Explorador abre en Este equipo", help: "", path: ADV, name: "LaunchTo", on: 1, off: 2, default: false },
    Toggle { label: "Íconos centrados en la barra de tareas", help: "Windows 11", path: ADV, name: "TaskbarAl", on: 1, off: 0, default: true },
];

fn cu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

fn kind(t: &RegType) -> u8 {
    match t { REG_SZ => 1, REG_EXPAND_SZ => 2, REG_BINARY => 3, _ => 4 }
}

fn backup(f: impl FnOnce(&mut Backup)) {
    let mut b: Backup = config::load("windows.json");
    f(&mut b);
    config::save("windows.json", &b);
}

pub fn has_backup() -> bool {
    let b: Backup = config::load("windows.json");
    !b.values.is_empty() || b.animation.is_some() || b.classic_menu.is_some() || b.wallpaper.is_some()
}

fn write(path: &str, name: &str, v: RegValue) -> std::io::Result<()> {
    let (k, _) = cu().create_subkey(path)?;
    backup(|b| if !b.values.iter().any(|s| s.path == path && s.name == name) {
        let old = k.get_raw_value(name).ok().map(|v| (kind(&v.vtype), v.bytes.to_vec()));
        b.values.push(Saved { path: path.into(), name: name.into(), value: old });
    });
    k.set_raw_value(name, &v)
}

fn dword(v: u32) -> RegValue {
    RegValue { bytes: v.to_le_bytes().to_vec().into(), vtype: REG_DWORD }
}

impl Toggle {
    pub fn get(&self) -> bool {
        cu().open_subkey(self.path).and_then(|k| k.get_value::<u32, _>(self.name)).map_or(self.default, |v| v == self.on)
    }
    pub fn set(&self, on: bool) -> Result<(), String> {
        write(self.path, self.name, dword(if on { self.on } else { self.off })).map_err(|e| e.to_string())?;
        refresh();
        Ok(())
    }
}

/// Avisa a Windows y a las apps abiertas. En un hilo: una ventana colgada no puede trabar Ajustes.
fn refresh() {
    std::thread::spawn(|| unsafe {
        for s in [w!("ImmersiveColorSet"), w!("TraySettings"), w!("Environment")] {
            let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.0 as isize), SMTO_ABORTIFHUNG, 200, None);
        }
        use windows::Win32::UI::Shell::*;
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    });
}

pub fn animations() -> bool {
    let mut b = BOOL_::default();
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut b as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    b.as_bool()
}
type BOOL_ = windows::core::BOOL;

fn put_animations(on: bool) {
    let ai = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: on as i32 };
    unsafe {
        let fl = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
        let _ = SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, Some(on as usize as _), fl);
        let _ = SystemParametersInfoW(SPI_SETANIMATION, ai.cbSize, Some(&ai as *const _ as _), fl);
    }
}

pub fn set_animations(on: bool) {
    let old = animations();
    backup(|b| { b.animation.get_or_insert(old); });
    put_animations(on);
}

/// Menú contextual completo de Windows 10 en lugar del corto de Windows 11.
pub fn classic_menu() -> bool {
    cu().open_subkey(format!("{CLASSIC}\\InprocServer32")).is_ok()
}

fn put_classic(on: bool) -> std::io::Result<()> {
    if on {
        cu().create_subkey(format!("{CLASSIC}\\InprocServer32"))?.0.set_value("", &"")
    } else if classic_menu() {
        cu().delete_subkey_all(CLASSIC)
    } else {
        Ok(())
    }
}

pub fn set_classic_menu(on: bool) -> Result<(), String> {
    let old = classic_menu();
    backup(|b| { b.classic_menu.get_or_insert(old); });
    put_classic(on).map_err(|e| e.to_string())
}

pub fn wallpaper() -> String {
    cu().open_subkey(DESKTOP).and_then(|k| k.get_value("Wallpaper")).unwrap_or_default()
}

fn put_wallpaper(p: &str) -> Result<(), String> {
    let w = wide(p);
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w.as_ptr() as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }.map_err(|e| e.message())
}

pub fn set_wallpaper(p: &Path) -> Result<(), String> {
    let old = wallpaper();
    backup(|b| { b.wallpaper.get_or_insert(old); });
    let sz = |s: &str| RegValue { bytes: wide(s).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>().into(), vtype: REG_SZ };
    write(DESKTOP, "WallpaperStyle", sz("10")).and_then(|_| write(DESKTOP, "TileWallpaper", sz("0"))).map_err(|e| e.to_string())?;
    put_wallpaper(&p.display().to_string())
}

/// Color de énfasis de Windows: los mismos valores que escribe Configuración.
pub fn set_accent(c: Rgb) -> Result<(), String> {
    let mix = |t: f32, to: f32| c.map(|v| (v as f32 + (to - v as f32) * t) as u8);
    let shades = [mix(0.6, 255.0), mix(0.4, 255.0), mix(0.2, 255.0), c, mix(0.2, 0.0), mix(0.4, 0.0), mix(0.6, 0.0), [0x88, 0x17, 0x98]];
    let pal: Vec<u8> = shades.iter().flat_map(|s| [s[0], s[1], s[2], 0]).collect();
    let abgr = |c: Rgb| 0xFF00_0000 | (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32;
    let argb = 0xC400_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
    let go = || -> std::io::Result<()> {
        write(ACCENT, "AccentPalette", RegValue { bytes: pal.into(), vtype: REG_BINARY })?;
        write(ACCENT, "AccentColorMenu", dword(abgr(c)))?;
        write(ACCENT, "StartColorMenu", dword(abgr(shades[4])))?;
        write(DWM, "AccentColor", dword(abgr(c)))?;
        write(DWM, "ColorizationColor", dword(argb))?;
        write(DWM, "ColorizationAfterglow", dword(argb))?;
        write(DESKTOP, "AutoColorization", dword(0)) // si no, el fondo lo vuelve a cambiar
    };
    go().map_err(|e| e.to_string())?;
    refresh();
    Ok(())
}

pub fn restore() -> Result<(), String> {
    let b: Backup = config::load("windows.json");
    let mut left = Backup::default();
    for s in b.values {
        let r = cu().create_subkey(&s.path).and_then(|(k, _)| match &s.value {
            Some((t, bytes)) => k.set_raw_value(&s.name, &RegValue { bytes: bytes.clone().into(), vtype: match t { 1 => REG_SZ, 2 => REG_EXPAND_SZ, 3 => REG_BINARY, _ => REG_DWORD } }),
            None => match k.delete_value(&s.name) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e), _ => Ok(()) },
        });
        if r.is_err() { left.values.push(s) }
    }
    if let Some(a) = b.animation { put_animations(a) }
    if let Some(c) = b.classic_menu { if put_classic(c).is_err() { left.classic_menu = Some(c) } }
    if let Some(w) = b.wallpaper { if put_wallpaper(&w).is_err() { left.wallpaper = Some(w) } }
    config::save("windows.json", &left);
    refresh();
    if left.values.is_empty() && left.classic_menu.is_none() && left.wallpaper.is_none() { Ok(()) } else { Err("Algunos valores no se pudieron reponer. Probá de nuevo.".into()) }
}

/// Reinicia el escritorio de Windows (explorer.exe): algunos cambios solo se ven así.
pub fn restart_explorer() {
    use std::os::windows::process::CommandExt;
    std::thread::spawn(|| {
        let _ = std::process::Command::new("taskkill").args(["/f", "/im", "explorer.exe"]).creation_flags(0x0800_0000).status();
        std::thread::sleep(std::time::Duration::from_millis(600));
        let _ = std::process::Command::new("explorer.exe").spawn();
    });
}

pub fn pick_image(owner: isize) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Imágenes"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp") }]).ok()?;
        d.Show(Some(HWND(owner as _))).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(Into::into)
    }
}

pub fn pick_folder(owner: isize) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(Some(HWND(owner as _))).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(Into::into)
    }
}

/// Un cartel propio de eterDesk; false si el dock está cerrado.
pub fn aviso(titulo: &str, texto: &str) -> bool {
    let a = eterdesk::avisos::Aviso { app: "eterDesk".into(), titulo: titulo.into(), texto: texto.into(), ..Default::default() };
    send_dock(eterdesk::COPY_AVISO, &serde_json::to_vec(&a).unwrap_or_default())
}
pub fn send_dock(id: usize, json: &[u8]) -> bool {
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    let Some(h) = eterdesk::shell::dock_window() else { return false };
    let c = COPYDATASTRUCT { dwData: id, cbData: json.len() as u32, lpData: json.as_ptr() as _ };
    unsafe { SendMessageW(h, WM_COPYDATA, Some(WPARAM(0)), Some(LPARAM(&c as *const _ as isize))).0 == 1 }
}

