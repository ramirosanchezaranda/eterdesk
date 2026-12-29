#![windows_subsystem = "windows"]
//! Dock: una ventana en capas (alfa por píxel) dibujada con GDI+. Sin GPU, sin timers en reposo
//! salvo un tick de 2 s: el consumo inactivo es prácticamente cero.
#[path = "dock/carteles.rs"]
mod carteles;
use eterdesk::config::{self, DockCfg, EcoCfg, Pin};
use eterdesk::dibujo::{self, Icono};
use eterdesk::estado::{self, Estado, Red};
use eterdesk::icono::{self, Estilo};
use eterdesk::shell::{self, Bitmap};
use eterdesk::tema::{DockPatch, Tema};
use eterdesk::{eco::Eco, from_wide, startup, taskbar, wide, APP, DOCK_CLASS, MSG_QUIT, MSG_RELOAD};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::result::Result::Ok;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const T_ANIM: usize = 1;
const T_TICK: usize = 2;
const T_REFRESH: usize = 3;
const T_PEEK: usize = 4;
const WM_APPBAR: u32 = WM_APP + 1;

#[derive(Clone, Debug)]
struct Win {
    hwnd: isize,
    key: String,
    title: String,
}

#[derive(Clone, PartialEq, Debug)]
enum Kind {
    Start,
    Files,
    App,
    Sep,
    /// corte entre islas
    Gap,
    Monitor,
    Trash,
    Clock,
    /// red, sonido y batería
    Status,
    Bell,
    /// un programa espera permiso de administrador
    Permiso,
    /// los íconos junto al reloj de Windows
    Tray,
}

#[derive(Clone)]
struct Item {
    kind: Kind,
    key: String,
    label: String,
    pin: Option<usize>,
    wins: Vec<Win>,
}

struct Icon {
    bmp: *mut GpBitmap,
    _px: Bitmap, // GDI+ lee de esta memoria: tiene que vivir lo mismo que bmp
}
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.bmp as _);
        }
    }
}

struct Surface {
    dc: HDC,
    hbm: HBITMAP,
    gp: *mut GpBitmap,
    g: *mut GpGraphics,
    bits: *mut u8,
    w: i32,
    h: i32,
}
impl Surface {
    unsafe fn new(w: i32, h: i32) -> Surface {
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let hbm = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0).expect("DIB");
        SelectObject(dc, hbm.into());
        let (mut gp, mut g) = (std::ptr::null_mut(), std::ptr::null_mut());
        GdipCreateBitmapFromScan0(w, h, w * 4, PIXEL_PARGB, Some(bits as _), &mut gp);
        GdipGetImageGraphicsContext(gp as _, &mut g);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
        Surface { dc, hbm, gp, g, bits: bits as _, w, h }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.gp as _);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.hbm.into());
        }
    }
}
const PIXEL_PARGB: i32 = 0xE200B; // PixelFormat32bppPARGB

struct Dock {
    hwnd: HWND,
    cfg: DockCfg,
    tema: Tema,
    eco: Eco,
    items: Vec<Item>,
    icons: HashMap<String, Option<Icon>>,
    names: HashMap<String, String>,
    surf: Option<Surface>,
    font: *mut GpFontFamily,
    bold: *mut GpFontFamily,
    scale: f32,
    mon: RECT,
    /// posición x del mouse dentro de la ventana, si está encima
    mouse: Option<f32>,
    amp: f32,
    slide: f32, // 0 visible, 1 escondido (autohide)
    bounce: Option<(String, Instant)>,
    press: Option<(usize, f32)>,
    dragging: bool,
    menu_open: bool,
    fullscreen: bool,
    trash_full: bool,
    light: bool,
    clock: (String, String),
    appbar: bool,
    ticks: u32,
    animating: bool,
    fg: isize,
    glyph: *mut GpFontFamily,
    estado: Estado,
    /// ventanas que pidieron atención y todavía no se miraron
    avisos: std::collections::HashSet<isize>,
    peek: Option<Instant>,
    n_avisos: isize,
    /// hay un permiso esperando: el dock no se esconde
    pide: bool,
}

thread_local!(static D: RefCell<Option<Dock>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Dock) -> R) -> Option<R> {
    D.with(|d| d.try_borrow_mut().ok().and_then(|mut d| d.as_mut().map(f)))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    eterdesk::log_panics("dock");
    match args.first().map(String::as_str) {
        Some("--guard") => return guard(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0)),
        Some("--quit") => return quit_running(),
        Some("--uninstall") => {
            quit_running();
            startup::set_autostart(false);
            return;
        }
        _ => {}
    }
    unsafe {
        let _m = CreateMutexW(None, false, w!("Local\\eterDesk.Dock.single"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        run();
    }
}

/// Espera a que el dock muera; si no llegó a devolver la barra de Windows, la devuelve él.
fn guard(pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, INFINITE);
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    if shell::dock_window().is_none() {
        taskbar::restore(&mut config::load::<DockCfg>("dock.json"));
    }
}

fn quit_running() {
    close_inicio();
    // las ventanas del explorador y del panel bloquearían el .exe al actualizar
    for w in open_windows().iter().filter(|w| w.key.to_lowercase().ends_with("\\eterdesk.exe")) {
        unsafe {
            let _ = PostMessageW(Some(hw(w.hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    if let Some(h) = shell::dock_window() {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let p = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid);
            let _ = PostMessageW(Some(h), MSG_QUIT, WPARAM(0), LPARAM(0));
            if let Ok(p) = p {
                if WaitForSingleObject(p, 4000) != WAIT_OBJECT_0 {
                    let _ = TerminateProcess(p, 1);
                }
            }
        }
    }
    taskbar::restore(&mut config::load::<DockCfg>("dock.json"));
}

unsafe fn run() {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    shell::com_init();
    let mut tok = 0;
    let inp = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    GdiplusStartup(&mut tok, &inp, std::ptr::null_mut());

    let mut cfg: DockCfg = config::load("dock.json");
    if cfg.rev < 5 {
        // la 0.4 había apagado el aumento al pasar el mouse
        cfg.rev = 5;
        cfg.magnify = true;
        config::save("dock.json", &cfg);
    }
    if !cfg.first_run_done {
        cfg.pins = import_taskbar_pins();
        cfg.hide_taskbar = shell::message(
            APP,
            "¿Ocultar la barra de tareas de Windows mientras uses el dock?\n\n\
             El menú Inicio sigue abriendo con la tecla Windows. Los íconos de la bandeja (junto al reloj) \
             quedan ocultos con la barra.\n\n\
             Se puede cambiar cuando quieras con clic derecho en el dock.",
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES;
        cfg.first_run_done = true;
        config::save("dock.json", &cfg);
    }

    let hinst = GetModuleHandleW(None).unwrap();
    let class = wide(DOCK_CLASS);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(class.as_ptr()),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        PCWSTR(class.as_ptr()),
        w!("eterDesk Dock"),
        WS_POPUP,
        0, 0, 10, 10,
        None, None, Some(hinst.into()), None,
    )
    .expect("ventana");

    // Inter Tight va dentro del exe: no hace falta instalarla
    let mut pfc = std::ptr::null_mut();
    GdipNewPrivateFontCollection(&mut pfc);
    let (mut font, mut bold) = (std::ptr::null_mut(), std::ptr::null_mut());
    for (data, name, out) in [
        (eterdesk::font::MEDIUM, w!("eterDesk Inter Tight Medium"), &mut font),
        (eterdesk::font::SEMIBOLD, w!("eterDesk Inter Tight SemiBold"), &mut bold),
    ] {
        GdipPrivateAddMemoryFont(pfc, data.as_ptr() as _, data.len() as i32);
        GdipCreateFontFamilyFromName(name, pfc, out);
    }
    let icons = egui_phosphor::Variant::Regular.font_bytes();
    GdipPrivateAddMemoryFont(pfc, icons.as_ptr() as _, icons.len() as i32);
    let mut glyph = std::ptr::null_mut();
    GdipCreateFontFamilyFromName(w!("Phosphor"), pfc, &mut glyph);
    if glyph.is_null() { glyph = font }
    let fallback = [w!("Segoe UI"), w!("Tahoma"), w!("Arial"), w!("DejaVu Sans")];
    for f in fallback.iter().filter(|_| font.is_null()).copied().collect::<Vec<_>>() {
        if GdipCreateFontFamilyFromName(f, std::ptr::null_mut(), &mut font).0 == 0 {
            break;
        }
    }
    if font.is_null() {
        GdipGetGenericFontFamilySansSerif(&mut font);
    }
    if bold.is_null() {
        bold = font;
    }

    let mut eco = Eco::default();
    eco.apps = config::load::<EcoCfg>("eco.json").apps;
    if let Ok(me) = std::env::current_exe() {
        let _ = std::process::Command::new(me).arg("--guard").arg(std::process::id().to_string()).spawn();
    }
    if cfg.hide_taskbar {
        taskbar::hide(&mut cfg);
    } else {
        taskbar::restore(&mut cfg); // por si la sesión anterior terminó mal
    }
    D.with(|d| {
        *d.borrow_mut() = Some(Dock {
            hwnd, cfg, eco, font, bold, tema: Tema::load(),
            items: vec![], icons: HashMap::new(), names: HashMap::new(), surf: None,
            scale: 1.0, mon: RECT::default(), mouse: None, amp: 0.0, slide: 0.0, bounce: None, press: None,
            dragging: false, menu_open: false, fullscreen: false, trash_full: false, light: is_light(),
            clock: Default::default(), appbar: false, ticks: 0, animating: false, fg: 0,
            glyph, estado: Default::default(), avisos: Default::default(), peek: None, n_avisos: -1, pide: false,
        })
    });
    DragAcceptFiles(hwnd, true);
    WIN_KEY.store(with(|d| d.cfg.win_key).unwrap_or(false), SeqCst);
    hook_keys(hwnd);
    metrics();
    with(|d| { d.tick_slow(); d.refresh(); d.layout_window(); d.draw(); });
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    appbar_sync();
    SetTimer(Some(hwnd), T_TICK, 2000, None);

    let fl = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let hooks = [
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_event), 0, 0, fl),
        SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(on_event), 0, 0, fl),
        SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, None, Some(on_event), 0, 0, fl),
        SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(on_event), 0, 0, fl),
    ];

    let _ = RegisterShellHookWindow(hwnd);
    // cuántas notificaciones hay y los carteles de cada una
    carteles::ON.store(with(|d| d.cfg.carteles).unwrap_or(true), SeqCst);
    carteles::crear(font, bold);
    std::thread::spawn(carteles::vigilar);
    // widgets que se dejaron en el escritorio
    if std::fs::metadata(config::dir().join("escritorio.json")).is_ok_and(|m| m.len() > 4) && Path::new(&sibling("eterdesk.exe")).is_file() {
        let _ = shell::launch(&sibling("eterdesk.exe"), "--escritorio", "", None);
    }
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    for h in hooks {
        let _ = UnhookWinEvent(h);
    }
    // limpieza
    close_inicio();
    if let Some(mut d) = D.with(|d| d.borrow_mut().take()) {
        d.eco.clear();
        taskbar::restore(&mut d.cfg);
        d.icons.clear();
        d.surf = None;
    }
    GdiplusShutdown(tok);
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, _: u32, hwnd: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != 0 || child != 0 || hwnd.is_invalid() {
        return; // solo ventanas, no controles internos
    }
    if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD.0 != 0 {
        return;
    }
    carteles::aparecio(hwnd);
    with(|d| { SetTimer(Some(d.hwnd), T_REFRESH, 60, None); });
}

// ───────────────────────── ventanas abiertas ─────────────────────────

/// Ventanas de eterDesk que no cuentan como apps abiertas
fn propia(t: &str) -> bool { [eterdesk::INICIO_TITLE, eterdesk::CENTRO_TITLE, "eterDesk Escritorio"].contains(&t) }

unsafe fn process_exe(pid: u32) -> (String, String) {
    let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return Default::default() };
    let mut b = [0u16; 1024];
    let mut n = 1024;
    let path = match QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n) {
        Ok(_) => from_wide(&b[..n as usize]),
        _ => String::new(),
    };
    let mut a = [0u16; 512];
    let mut n = 512;
    type F = unsafe extern "system" fn(HANDLE, *mut u32, *mut u16) -> i32;
    let wine = GetModuleHandleW(w!("ntdll")).ok().and_then(|m| GetProcAddress(m, windows::core::s!("wine_get_version"))).is_some();
    let f = GetModuleHandleW(w!("kernel32")).ok().filter(|_| !wine).and_then(|m| GetProcAddress(m, windows::core::s!("GetApplicationUserModelId")));
    let aumid = match f {
        Some(f) if std::mem::transmute::<_, F>(f)(h, &mut n, a.as_mut_ptr()) == 0 => from_wide(&a),
        _ => String::new(),
    };
    let _ = CloseHandle(h);
    (path, aumid)
}

unsafe fn window_aumid(h: HWND) -> Option<String> {
    let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
    let v = s.GetValue(&PKEY_AppUserModel_ID).ok()?;
    let s = v.to_string();
    (!s.is_empty()).then_some(s)
}

unsafe fn is_app_window(h: HWND) -> bool {
    if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
        return false;
    }
    let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
    if ex.contains(WS_EX_APPWINDOW) {
        // forzada a la barra de tareas
    } else if ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
        return false;
    }
    let mut c = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as _, 4);
    c == 0 && !matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
}

unsafe fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = GetClassNameW(h, &mut b);
    from_wide(&b[..n as usize])
}

unsafe fn window_key(h: HWND) -> String {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    let (exe, mut aumid) = process_exe(pid);
    if exe.to_lowercase().ends_with("\\applicationframehost.exe") {
        aumid = window_aumid(h).unwrap_or_default();
    }
    if aumid.contains('!') { format!("shell:AppsFolder\\{aumid}") } else { exe }
}

pub const PERMISO: &str = "~permiso";

/// La ventana que deja Windows cuando un programa pide permiso de administrador (o la contraseña) desde el fondo.
/// Es de un proceso del sistema que no se puede consultar: por eso no entra en la lista común. Solo se la
/// muestra; aceptar o no sigue siendo cosa del usuario en la pantalla de Windows.
unsafe fn es_permiso(h: HWND) -> bool {
    let c = class_name(h);
    if !(c.contains("Secure UAP") || c == "Credential Dialog Xaml Host") || !IsWindowVisible(h).as_bool() { return false }
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    // que un programa cualquiera no pueda hacerse pasar: o no se deja abrir, o está en System32
    let exe = process_exe(pid).0.to_lowercase();
    exe.is_empty() || ["consent.exe", "svchost.exe", "credentialuibroker.exe"].iter().any(|x| exe.ends_with(&format!("\\windows\\system32\\{x}")))
}

/// Windows no siempre avisa cuando un proceso del sistema abre o cierra su ventana: se mira en cada vuelta.
fn permisos_abiertos() -> usize {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL { if es_permiso(h) { *(l.0 as *mut usize) += 1 } true.into() }
    let mut n = 0usize;
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(&mut n as *mut _ as isize)); }
    n
}

/// De adelante hacia atrás (orden Z).
fn open_windows() -> Vec<Win> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<Win>);
        if es_permiso(h) {
            v.push(Win { hwnd: h.0 as isize, key: PERMISO.into(), title: "Ver el pedido".into() });
        } else if is_app_window(h) {
            let mut b = [0u16; 256];
            let n = GetWindowTextW(h, &mut b);
            if propia(&from_wide(&b[..n as usize])) {
                return true.into();
            }
            let key = window_key(h);
            if !key.is_empty() {
                v.push(Win { hwnd: h.0 as isize, key, title: from_wide(&b[..n as usize]) });
            }
        }
        true.into()
    }
    let mut v: Vec<Win> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn hw(h: isize) -> HWND {
    HWND(h as _)
}

// ───────────────────────── fijados ─────────────────────────

fn import_taskbar_pins() -> Vec<Pin> {
    let Some(dir) = dirs::config_dir().map(|d| d.join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar")) else {
        return vec![];
    };
    let mut v = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if let Some(p) = pin_from_file(&e.path()) {
            if !p.target.to_lowercase().ends_with("\\explorer.exe") {
                v.push(p);
            }
        }
    }
    v
}

fn pin_from_file(p: &Path) -> Option<Pin> {
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    let name = p.file_stem()?.to_string_lossy().into_owned();
    let path = p.to_string_lossy().into_owned();
    match ext.as_str() {
        "exe" => Some(pin_for_key(&path)),
        "lnk" => {
            let (target, args) = shell::resolve_lnk(p)?;
            // con argumentos (Discord, PWAs) el ícono bueno suele ser el del acceso directo
            let icon = if args.is_empty() { String::new() } else { path };
            Some(Pin { name, target, args, icon })
        }
        _ => None,
    }
}

/// Apps tipo Squirrel (Discord, Slack…) viven en app-1.2.3\ y esa ruta cambia al actualizarse.
fn pin_for_key(key: &str) -> Pin {
    let name = shell::display_name(key);
    let p = Path::new(key);
    if let (Some(dir), Some(exe)) = (p.parent(), p.file_name()) {
        let upd = dir.parent().map(|d| d.join("Update.exe"));
        if dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with("app-")) {
            if let Some(u) = upd.filter(|u| u.exists()) {
                return Pin { name, target: u.display().to_string(), args: format!("--processStart {}", exe.to_string_lossy()), icon: key.into() };
            }
        }
    }
    Pin { name, target: key.into(), ..Default::default() }
}

fn pin_matches(p: &Pin, key: &str) -> bool {
    if let Some(exe) = p.args.split("--processStart").nth(1).and_then(|a| a.split_whitespace().next()) {
        return key.to_lowercase().ends_with(&format!("\\{}", exe.trim_matches('"').to_lowercase()));
    }
    p.target.eq_ignore_ascii_case(key)
}

fn is_light() -> bool {
    match Tema::load().mode { 1 => true, 2 => false, _ => shell::light_theme() }
}

fn sibling(exe: &str) -> String {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(exe).display().to_string())).unwrap_or_else(|| exe.into())
}

// ───────────────────────── colores y dibujo ─────────────────────────

fn argb(a: u32, rgb: u32) -> u32 {
    a << 24 | rgb
}

fn mix(c: u32, to: u32, t: f32) -> u32 {
    [16, 8, 0].iter().map(|s| { let (a, b) = ((c >> s & 255) as f32, (to >> s & 255) as f32); ((a + (b - a) * t) as u32) << s }).sum()
}

unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    let mut p = std::ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut p);
    let d = (r * 2.0).min(w).min(h);
    GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(p);
    p
}

unsafe fn fill_round(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32) {
    let p = round_path(x, y, w, h, r);
    let mut b = std::ptr::null_mut();
    GdipCreateSolidFill(c, &mut b);
    GdipFillPath(g, b as _, p);
    GdipDeleteBrush(b as _);
    GdipDeletePath(p);
}

unsafe fn stroke_round(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32, t: f32) {
    let p = round_path(x, y, w, h, r);
    let mut pen = std::ptr::null_mut();
    GdipCreatePen1(c, t, UnitPixel, &mut pen);
    GdipDrawPath(g, pen, p);
    GdipDeletePen(pen);
    GdipDeletePath(p);
}

impl Dock {
    fn px(&self, v: f32) -> f32 {
        v * self.scale
    }

    /// Tamaño base del ícono; se achica solo si no entran todos.
    fn icon(&self) -> f32 {
        let want = self.px(self.cfg.icon_size as f32);
        let units: f32 = self.items.iter().map(|i| self.unit(&i.kind)).sum();
        let room = (self.mon.right - self.mon.left) as f32 * 0.86;
        want.min(room / units.max(1.0)).max(self.px(16.0))
    }

    /// Ancho de cada ítem en múltiplos del ícono, con su margen.
    fn unit(&self, k: &Kind) -> f32 {
        match k {
            Kind::Sep => 0.36,
            Kind::Gap => 0.46,
            Kind::Clock => 1.5,
            Kind::Status => 0.26 + 0.54 * if self.estado.bateria.is_some() { 3.0 } else { 2.0 },
            Kind::Bell => 0.66,
            Kind::Tray => 0.56,
            _ => 1.2,
        }
    }

    fn bar_h(&self) -> f32 {
        self.icon() * 1.42
    }

    fn gap(&self) -> f32 {
        self.px(6.0)
    }

    /// (x, ancho, escala) de cada ítem más (x, ancho) de la barra.
    fn layout(&self) -> (Vec<(f32, f32, f32)>, f32, f32) {
        let ic = self.icon();
        let base: Vec<f32> = self.items.iter().map(|i| self.unit(&i.kind) * ic).collect();
        let total: f32 = base.iter().sum();
        let win_w = self.surf.as_ref().map_or(total, |s| s.w as f32);
        let x0 = (win_w - total) / 2.0;
        let pad = ic * 0.14;
        let amp = if self.cfg.magnify { self.amp } else { 0.0 };
        let mx = self.mouse_x().clamp(x0, x0 + total);
        let mut out = Vec::with_capacity(base.len());
        let (mut bx, mut acc) = (x0, 0.0);
        let mut anchor = 0.0;
        for (i, w) in base.iter().enumerate() {
            let c = bx + w / 2.0;
            let d = ((mx - c).abs() / (ic * 3.0)).min(1.0);
            let bump = (d * std::f32::consts::FRAC_PI_2).cos().powi(2);
            let s = match self.items[i].kind {
                Kind::Sep | Kind::Gap | Kind::Clock | Kind::Status | Kind::Bell | Kind::Tray => 1.0,
                _ => 1.0 + (self.tema.dock_mag - 1.0) * bump * amp,
            };
            if mx >= bx && (mx < bx + w || i + 1 == base.len()) {
                anchor = acc + (mx - bx) * s;
            }
            out.push((acc, w * s, s));
            acc += w * s;
            bx += w;
        }
        // el punto bajo el cursor no se mueve: así el ícono no se escapa
        let left = mx - anchor;
        for o in &mut out {
            o.0 += left;
        }
        (out, left - pad, acc + pad * 2.0)
    }

    fn mouse_x(&self) -> f32 {
        thread_local!(static LAST: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) });
        if let Some(x) = self.mouse {
            LAST.set(x);
        }
        LAST.get()
    }

    fn hit(&self, x: f32) -> Option<usize> {
        let (l, _, _) = self.layout();
        l.iter().position(|(a, w, _)| x >= *a && x < a + w).filter(|i| !matches!(self.items[*i].kind, Kind::Sep | Kind::Gap))
    }

    fn refresh(&mut self) {
        let wins = open_windows();
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        self.fg = fg;
        self.avisos.remove(&fg);
        let item = |kind, label: &str| Item { kind, key: String::new(), label: label.into(), pin: None, wins: vec![] };
        let (files, me) = (sibling("eterdesk.exe"), std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default());
        let mut left = vec![item(Kind::Start, "Inicio"), item(Kind::Files, "Archivos")];
        left[1].key = files.clone();
        for (i, p) in self.cfg.pins.iter().enumerate() {
            left.push(Item { kind: Kind::App, key: p.target.clone(), label: p.name.clone(), pin: Some(i), wins: vec![] });
        }
        let (mut run, mut panel, mut ajustes): (Vec<Item>, Vec<Win>, Vec<Win>) = (vec![], vec![], vec![]);
        let mut permiso: Vec<Win> = vec![];
        for w in wins {
            if w.key == PERMISO { permiso.push(w); continue }
            if w.key.eq_ignore_ascii_case(&me) {
                continue;
            }
            if w.key.eq_ignore_ascii_case(&files) && w.title == "Recursos" {
                panel.push(w);
                continue;
            }
            if w.key.eq_ignore_ascii_case(&files) && w.title == "Ajustes" {
                ajustes.push(w);
                continue;
            }
            let slot = if w.key.eq_ignore_ascii_case(&files) {
                Some(&mut left[1])
            } else {
                left.iter_mut().find(|i| i.pin.is_some_and(|p| pin_matches(&self.cfg.pins[p], &w.key)))
            };
            if let Some(i) = slot {
                i.wins.push(w);
            } else if let Some(i) = run.iter_mut().find(|i| i.key.eq_ignore_ascii_case(&w.key)) {
                i.wins.push(w);
            } else {
                let label = self.names.entry(w.key.clone()).or_insert_with(|| shell::display_name(&w.key)).clone();
                run.push(Item { kind: Kind::App, key: w.key.clone(), label, pin: None, wins: vec![w] });
            }
        }
        // orden estable: las que ya estaban conservan su lugar, las nuevas van al final
        let old: Vec<String> = self.items.iter().filter(|i| i.kind == Kind::App && i.pin.is_none()).map(|i| i.key.clone()).collect();
        run.sort_by_key(|i| old.iter().position(|k| *k == i.key).unwrap_or(usize::MAX));
        if !run.is_empty() {
            left.push(item(Kind::Sep, ""));
            left.extend(run);
        }
        let t = &self.tema;
        if t.dock_monitor || t.dock_trash || t.dock_clock || t.dock_status || !panel.is_empty() || !permiso.is_empty() { left.push(item(if t.islas { Kind::Gap } else { Kind::Sep }, "")) }
        // el que ya está adelante no necesita aviso
        let piden: Vec<isize> = permiso.iter().map(|w| w.hwnd).filter(|h| *h != fg).collect();
        self.avisos.extend(&piden);
        if carteles::permisos(&piden) {
            self.bounce = Some((PERMISO.into(), Instant::now()));
            self.animate();
        }
        self.pide = !piden.is_empty();
        let t = &self.tema;
        if !permiso.is_empty() { left.push(Item { key: PERMISO.into(), wins: permiso, ..item(Kind::Permiso, "Piden permiso de administrador") }) }
        if t.dock_monitor || !panel.is_empty() { left.push(Item { wins: panel, ..item(Kind::Monitor, "Recursos") }) }
        if t.dock_trash { left.push(item(Kind::Trash, "Papelera")) }
        if t.dock_status {
            left.push(item(Kind::Status, &self.estado.texto()));
            left.push(item(Kind::Bell, &match AVISOS.load(SeqCst) { n if n > 0 => format!("Notificaciones: {n}"), _ => "Notificaciones".into() }));
        }
        if t.dock_clock { left.push(item(Kind::Clock, &self.clock.1)) }
        if t.islas { left.insert(1, item(Kind::Gap, "")) }
        left[0].wins = ajustes; // la ventana Ajustes cuelga del botón Inicio
        self.items = left;
        for i in 0..self.items.len() {
            self.ensure_icon(i);
        }

        // modo eco según la app en primer plano
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hw(fg), Some(&mut pid)) };
        let exe = unsafe { process_exe(pid).0 };
        let exe = Path::new(&exe).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        self.eco.update(&exe);
        self.check_fullscreen();
        unsafe {
            // por encima también del Inicio a pantalla completa
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING);
        }
    }

    fn icon_key(&self, i: usize) -> String {
        let it = &self.items[i];
        match it.pin.map(|p| &self.cfg.pins[p]).filter(|p| !p.icon.is_empty()) {
            Some(p) => p.icon.clone(),
            None => it.key.clone(),
        }
    }

    /// Dibujo propio de cada botón de eterDesk.
    fn propio(&self, k: &Kind) -> (&'static str, Icono) {
        match k {
            Kind::Start => ("~inicio", Icono::Inicio),
            Kind::Files => ("~archivos", Icono::Archivos),
            Kind::Monitor => ("~recursos", Icono::Recursos),
            Kind::Permiso => (PERMISO, Icono::Escudo),
            _ if self.trash_full => ("~llena", Icono::PapeleraLlena),
            _ => ("~vacia", Icono::Papelera),
        }
    }

    fn ensure_icon(&mut self, i: usize) {
        if matches!(self.items[i].kind, Kind::Start | Kind::Files | Kind::Monitor | Kind::Trash | Kind::Permiso) {
            let (k, ic) = self.propio(&self.items[i].kind);
            if !self.icons.contains_key(k) { self.icons.insert(k.into(), to_icon(dibujo::dibujar(ic, self.tema.accent))); }
            return;
        }
        if self.items[i].kind != Kind::App {
            return;
        }
        let k = self.icon_key(i);
        if self.icons.contains_key(&k) {
            return;
        }
        // un programa sin ícono propio puede tener uno en la ventana
        let own = self.items[i].wins.first().filter(|_| eterdesk::dibujo::para(&k).is_none() && shell::generic_icon(&k)).and_then(|w| shell::window_icon(HWND(w.hwnd as _)));
        let img = own.or_else(|| shell::app_icon_for(&k)).or_else(|| shell::app_icon(&self.items[i].key));
        let e = Estilo::from(self.tema.icons);
        self.icons.insert(k, img.map(|b| icono::adaptar(&b, 160, e)).and_then(to_icon));
    }

    fn check_fullscreen(&mut self) {
        let full = unsafe {
            let f = GetForegroundWindow();
            let mut r = RECT::default();
            let cls = class_name(f);
            let mut t = [0u16; 32];
            let n = GetWindowTextW(f, &mut t);
            !f.is_invalid()
                && f != self.hwnd
                && !propia(&from_wide(&t[..n as usize]))
                && !matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame" | "#32769")
                && GetWindowRect(f, &mut r).is_ok()
                && r.left <= self.mon.left && r.top <= self.mon.top && r.right >= self.mon.right && r.bottom >= self.mon.bottom
        };
        if full != self.fullscreen {
            self.fullscreen = full;
            unsafe {
                let _ = ShowWindow(self.hwnd, if full { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
        }
    }

    /// Cosas que cambian de a poco: hora, papelera, tema.
    fn tick_slow(&mut self) -> bool {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        const D: [&str; 7] = ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"];
        const M: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
        let c = (
            format!("{:02}:{:02}", t.wHour, t.wMinute),
            format!("{} {} {}", D[t.wDayOfWeek as usize % 7], t.wDay, M[(t.wMonth as usize + 11) % 12]),
        );
        let mut ch = c != self.clock;
        self.clock = c;
        if self.ticks % 5 == 0 {
            let (f, l) = (shell::trash_count() > 0, is_light());
            if f != self.trash_full {
                self.trash_full = f;
                for i in 0..self.items.len() { self.ensure_icon(i) }
                ch = true;
            }
            ch |= l != self.light;
            self.light = l;
        }
        self.ticks += 1;
        ch |= self.lee_estado();
        let n = AVISOS.load(SeqCst);
        ch |= n != std::mem::replace(&mut self.n_avisos, n);
        ch
    }

    fn lee_estado(&mut self) -> bool {
        if !self.tema.dock_status { return false }
        let e = estado::leer();
        let ch = e != self.estado;
        self.estado = e;
        ch
    }

    /// Dibujo de la letra de íconos, centrado en el punto.
    unsafe fn icono(&self, t: &str, cx: f32, cy: f32, z: f32, c: u32) {
        let (mut f, mut p) = (std::ptr::null_mut(), std::ptr::null_mut());
        // como trazo y no como texto: así se centra por su forma y no por los márgenes de la letra
        GdipCreatePath(FillModeWinding, &mut p);
        GdipCreateStringFormat(0, 0, &mut f);
        let w = wide(t);
        GdipAddPathString(p, PCWSTR(w.as_ptr()), -1, self.glyph, 0, z, &RectF { X: cx - z, Y: cy - z, Width: z * 2.0, Height: z * 2.0 }, f);
        GdipDeleteStringFormat(f);
        let mut r = RectF::default();
        GdipGetPathWorldBounds(p, &mut r, std::ptr::null(), std::ptr::null());
        let mut m = std::ptr::null_mut();
        GdipCreateMatrix2(1.0, 0.0, 0.0, 1.0, cx - r.X - r.Width / 2.0, cy - r.Y - r.Height / 2.0, &mut m);
        GdipTransformPath(p, m);
        GdipDeleteMatrix(m);
        let mut b = std::ptr::null_mut();
        GdipCreateSolidFill(c, &mut b);
        GdipFillPath(self.surf.as_ref().unwrap().g, b as _, p);
        GdipDeleteBrush(b as _);
        GdipDeletePath(p);
    }

    fn layout_window(&mut self) {
        let ic = self.icon();
        let total: f32 = self.items.iter().map(|i| self.unit(&i.kind) * ic).sum();
        let w = (total + ic * 5.0).min((self.mon.right - self.mon.left) as f32) as i32;
        let h = (self.bar_h() + self.gap() + ic * (self.tema.dock_mag - 1.0) + self.px(46.0)) as i32;
        if self.surf.as_ref().map_or(true, |s| s.w != w || s.h != h) {
            // el mouse se mide dentro de la ventana, que está centrada: corregirlo
            if let (Some(m), Some(s)) = (self.mouse.as_mut(), self.surf.as_ref()) {
                *m += (w - s.w) as f32 / 2.0;
            }
            self.surf = None;
            self.surf = Some(unsafe { Surface::new(w, h) });
        }
    }

    unsafe fn text(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, c: u32) {
        let g = self.surf.as_ref().unwrap().g;
        let (mut f, mut fmt, mut b) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        GdipCreateFont(if bold { self.bold } else { self.font }, size, 0, UnitPixel, &mut f);
        GdipCreateStringFormat(0x1000, 0, &mut fmt); // NoWrap
        GdipSetStringFormatAlign(fmt, StringAlignmentCenter);
        GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
        GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
        GdipCreateSolidFill(c, &mut b);
        let t = wide(s);
        GdipDrawString(g, PCWSTR(t.as_ptr()), -1, f, &RectF { X: x, Y: y, Width: w, Height: h }, fmt, b as _);
        GdipDeleteBrush(b as _);
        GdipDeleteStringFormat(fmt);
        GdipDeleteFont(f);
    }

    unsafe fn text_width(&self, s: &str, size: f32) -> f32 {
        let g = self.surf.as_ref().unwrap().g;
        let mut f = std::ptr::null_mut();
        GdipCreateFont(self.font, size, 0, UnitPixel, &mut f);
        let t = wide(s);
        let mut r = RectF::default();
        let l = RectF { X: 0.0, Y: 0.0, Width: 2000.0, Height: 100.0 };
        GdipMeasureString(g, PCWSTR(t.as_ptr()), -1, f, &l, std::ptr::null(), &mut r, std::ptr::null_mut(), std::ptr::null_mut());
        GdipDeleteFont(f);
        r.Width
    }

    fn draw(&mut self) {
        let Some(s) = self.surf.as_ref() else { return };
        let (g, sw, sh) = (s.g, s.w as f32, s.h as f32);
        let ic = self.icon();
        let bh = self.bar_h();
        let (lay, bx, bw) = self.layout();
        let by = sh - self.gap() - bh + self.slide * (bh + self.gap());
        let hex = |c: [u8; 3]| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
        let (accent, _) = (hex(self.tema.accent), hex(self.tema.second));
        let (fg, bg, line) = if self.light { (0x181717, 0xf8faed, 0x000000) } else { (0xf8faed, 0x181717, 0xffffff) };
        unsafe {
            std::ptr::write_bytes(s.bits, 0, (s.w * s.h * 4) as usize);
            // zonas casi transparentes para que el mouse no "caiga" entre íconos ni bajo la barra
            if self.amp > 0.01 {
                let up = ic * (self.tema.dock_mag - 1.0) * self.amp;
                fill_round(g, bx, by - up, bw, sh - by + up, 1.0, argb(1, 0));
            } else if self.slide > 0.5 {
                fill_round(g, bx, sh - self.px(3.0), bw, self.px(3.0), 1.0, argb(1, 0));
            } else {
                fill_round(g, bx, by, bw, sh - by, 1.0, argb(1, 0));
            }
            let r = bh * if self.tema.islas { 0.36 } else { 0.3 };
            // cada isla va de un corte al siguiente, con el mismo margen que los bordes
            let pad = ic * 0.14;
            let mut from = bx;
            let cuts = self.items.iter().zip(&lay).filter(|(i, _)| i.kind == Kind::Gap).map(|(_, l)| (l.0 + pad, l.0 + l.1 - pad));
            for (end, next) in cuts.chain(Some((bx + bw, 0.0))) {
                fill_round(g, from, by, end - from, bh, r, argb(self.tema.dock_alpha as u32, bg));
                stroke_round(g, from + 0.5, by + 0.5, end - from - 1.0, bh - 1.0, r, argb(if self.light { 28 } else { 46 }, line), 1.0);
                from = next;
            }

            let floor = by + bh - ic * 0.22; // apoyo de los íconos
            let hot = self.mouse.filter(|_| self.amp > 0.3 && !self.menu_open).and_then(|x| self.hit(x));
            for (i, it) in self.items.iter().enumerate() {
                let (x, w, sc) = lay[i];
                let sz = ic * sc;
                let mut y = floor - sz;
                if let Some((k, t)) = &self.bounce {
                    if *k == it.key && !it.key.is_empty() {
                        let t = t.elapsed().as_secs_f32();
                        y -= (t * std::f32::consts::PI / 0.45).sin().abs() * ic * 0.45 * (1.0 - t / 1.8).max(0.0);
                    }
                }
                let ix = x + (w - sz) / 2.0;
                // sin aumento, el ícono bajo el mouse se levanta apenas
                if hot == Some(i) && !self.cfg.magnify { y -= ic * 0.09 * self.amp }
                let own = |c1: u32| fill_round(g, ix, y, sz, sz, sz * 0.27, argb(255, c1));
                match it.kind {
                    Kind::Gap => {}
                    Kind::Sep => fill_round(g, x + w / 2.0 - 0.5, by + bh * 0.2, self.px(1.0), bh * 0.6, 0.5, argb(60, line)),
                    Kind::Start | Kind::Files | Kind::Monitor | Kind::Trash | Kind::Permiso => {
                        if let Some(Some(b)) = self.icons.get(self.propio(&it.kind).0) {
                            GdipDrawImageRectRect(g, b.bmp as _, ix, y, sz, sz, 0.0, 0.0, b._px.w as f32, b._px.h as f32, UnitPixel, std::ptr::null(), 0, std::ptr::null_mut());
                        }
                    }
                    Kind::Clock => {
                        let c = argb(255, fg);
                        self.text(&self.clock.0, x, by + bh * 0.16, w, bh * 0.38, ic * 0.36, true, c);
                        self.text(&self.clock.1, x, by + bh * 0.52, w, bh * 0.3, ic * 0.225, false, argb(190, fg));
                    }
                    Kind::Status | Kind::Bell | Kind::Tray => {
                        let c = argb(255, fg);
                        let cy = by + bh / 2.0;
                        if hot == Some(i) { fill_round(g, x + ic * 0.03, cy - ic * 0.42, w - ic * 0.06, ic * 0.84, ic * 0.24, argb(34, fg)) }
                        use egui_phosphor::regular as g6;
                        let v: Vec<&str> = match it.kind {
                            Kind::Tray => vec![g6::CARET_UP],
                            Kind::Bell => vec![g6::BELL],
                            _ => {
                                let e = &self.estado;
                                let mut v = vec![
                                    match e.red { Red::Nada => g6::WIFI_SLASH, Red::Wifi => g6::WIFI_HIGH, Red::Cable => g6::NETWORK },
                                    match e.volumen { None => g6::SPEAKER_X, _ if e.mudo => g6::SPEAKER_X, Some(0) => g6::SPEAKER_X, Some(1..=45) => g6::SPEAKER_LOW, _ => g6::SPEAKER_HIGH },
                                ];
                                if let Some((b, c)) = e.bateria { v.push(if c { g6::BATTERY_CHARGING } else { match b { 0..=12 => g6::BATTERY_WARNING, 13..=35 => g6::BATTERY_LOW, 36..=65 => g6::BATTERY_MEDIUM, 66..=90 => g6::BATTERY_HIGH, _ => g6::BATTERY_FULL } }) }
                                v
                            }
                        };
                        let step = ic * 0.54;
                        let x0 = x + w / 2.0 - step * (v.len() - 1) as f32 / 2.0;
                        if it.kind == Kind::Bell && AVISOS.load(SeqCst) > 0 {
                            let n = AVISOS.load(SeqCst);
                            let z = ic * 0.36;
                            let c = if n > 9 { z * 1.35 } else { z };
                            fill_round(g, x + w / 2.0 + ic * 0.02, cy - ic * 0.40, c, z, z / 2.0, argb(255, 0xff453a));
                            self.text(&if n > 9 { "9+".into() } else { n.to_string() }, x + w / 2.0 + ic * 0.02 - 4.0, cy - ic * 0.39, c + 8.0, z, ic * 0.24, true, argb(255, 0xffffff));
                        }
                        for (k, t) in v.iter().enumerate() { self.icono(t, x0 + step * k as f32, cy, ic * if it.kind == Kind::Tray { 0.32 } else { 0.40 }, c) }
                    }
                    Kind::App => {
                        let k = self.icon_key(i);
                        match self.icons.get(&k).filter(|_| it.kind == Kind::App) {
                            Some(Some(b)) => {
                                if self.tema.icons != 0 { fill_round(g, ix, y, sz, sz, sz * 0.27, argb(38, fg)) }
                                GdipDrawImageRectRect(
                                    g, b.bmp as _, ix, y, sz, sz, 0.0, 0.0, b._px.w as f32, b._px.h as f32,
                                    UnitPixel, std::ptr::null(), 0, std::ptr::null_mut(),
                                );
                            }
                            _ => {
                                own(0x6b7280);
                                let l = it.label.chars().next().unwrap_or('?').to_uppercase().to_string();
                                self.text(&l, ix, y, sz, sz, sz * 0.5, true, argb(255, 0xffffff));
                            }
                        }
                    }
                }
                if it.wins.iter().any(|w| self.avisos.contains(&w.hwnd)) {
                    // la app pidió atención (un mensaje nuevo, una descarga lista)
                    let z = ic * 0.26;
                    fill_round(g, ix + sz - z * 0.72, y - z * 0.28, z, z, z / 2.0, argb(255, bg));
                    fill_round(g, ix + sz - z * 0.60, y - z * 0.16, z * 0.76, z * 0.76, z * 0.38, argb(255, 0xff5a36));
                }
                if !it.wins.is_empty() && self.tema.dock_dots {
                    let active = it.wins.iter().any(|w| w.hwnd == self.fg);
                    let (dw, dh) = (if active { ic * 0.52 } else { ic * 0.20 }, ic * 0.07);
                    fill_round(g, x + (w - dw) / 2.0, by + bh - ic * 0.135, dw, dh, dh / 2.0, if active { argb(255, if self.light { mix(accent, 0, 0.35) } else { accent }) } else { argb(140, fg) });
                }
            }
            if let Some(i) = hot.filter(|i| self.items[*i].kind != Kind::Clock) {
                let (x, w, sc) = lay[i];
                let fs = self.px(13.0);
                let tw = (self.text_width(&self.items[i].label, fs) + self.px(18.0)).min(self.px(320.0));
                let th = self.px(26.0);
                let tx = (x + w / 2.0 - tw / 2.0).clamp(1.0, (sw - tw - 1.0).max(1.0));
                let ty = (floor - ic * sc - th - self.px(9.0)).max(1.0);
                fill_round(g, tx, ty, tw, th, self.px(7.0), argb(238, bg));
                stroke_round(g, tx + 0.5, ty + 0.5, tw - 1.0, th - 1.0, self.px(7.0), argb(40, line), 1.0);
                self.text(&self.items[i].label, tx + self.px(4.0), ty, tw - self.px(8.0), th, fs, false, argb(255, fg));
            }
            GdipFlush(g, FlushIntentionSync);
            let pos = POINT { x: self.mon.left + ((self.mon.right - self.mon.left) - s.w) / 2, y: self.bottom() - s.h };
            let size = SIZE { cx: s.w, cy: s.h };
            // la demo deja el dibujo con su transparencia, para armar las capturas
            #[cfg(feature = "demo")]
            if let Some(im) = image::RgbaImage::from_raw(s.w as u32, s.h as u32, std::slice::from_raw_parts(s.bits, (s.w * s.h * 4) as usize).chunks_exact(4).flat_map(|p| { let a = p[3].max(1) as u32; [2, 1, 0].map(|k| (p[k] as u32 * 255 / a).min(255) as u8).into_iter().chain([p[3]]) }).collect()) { let _ = im.save("C:\\dock.png"); }
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&pos), Some(&size), Some(s.dc), Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA);
        }
    }

    /// Borde inferior: sobre la barra de Windows si está visible, si no el del monitor.
    fn bottom(&self) -> i32 {
        if !self.cfg.hide_taskbar {
            unsafe {
                if let Ok(t) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
                    let mut r = RECT::default();
                    if IsWindowVisible(t).as_bool() && GetWindowRect(t, &mut r).is_ok() && r.right - r.left > r.bottom - r.top && r.top > (self.mon.top + self.mon.bottom) / 2 && r.top < self.mon.bottom - 4 {
                        return r.top;
                    }
                }
            }
        }
        self.mon.bottom
    }

    fn animate(&mut self) {
        if !self.animating {
            self.animating = true;
            unsafe {
                SetTimer(Some(self.hwnd), T_ANIM, 10, None);
            }
        }
    }

    fn step(&mut self) {
        let over = self.mouse.is_some() || self.menu_open;
        let ta = if over { 1.0 } else { 0.0 };
        let ts = if self.cfg.autohide && !over && !self.pide { 1.0 } else { 0.0 };
        self.amp += (ta - self.amp) * 0.24;
        self.slide += (ts - self.slide) * 0.2;
        if (self.amp - ta).abs() < 0.01 { self.amp = ta }
        if (self.slide - ts).abs() < 0.01 { self.slide = ts }
        if self.bounce.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(1800)) {
            self.bounce = None;
        }
        if self.amp == ta && self.slide == ts && self.bounce.is_none() {
            self.animating = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), T_ANIM);
            }
        }
        self.draw();
    }

    fn save(&self) {
        config::save("dock.json", &self.cfg);
    }

    fn relayout(&mut self) {
        self.refresh();
        self.layout_window();
        self.draw();
    }
}

fn to_icon(b: Bitmap) -> Option<Icon> {
    let mut bmp = std::ptr::null_mut();
    unsafe {
        GdipCreateBitmapFromScan0(b.w, b.h, b.w * 4, PIXEL_PARGB, Some(b.px.as_ptr()), &mut bmp);
    }
    (!bmp.is_null()).then_some(Icon { bmp, _px: b })
}

// ───────────────────────── fuera del borrow: cosas que reentran al wndproc ─────────────────────────

fn metrics() {
    with(|d| unsafe {
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        d.mon = mi.rcMonitor;
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        d.scale = x as f32 / 96.0;
    });
}

/// Reserva el espacio del dock para que las ventanas maximizadas no queden debajo.
fn appbar_sync() {
    let Some((hwnd, was, want, mon, h)) = with(|d| {
        (d.hwnd, d.appbar, !d.cfg.autohide, d.mon, (d.bar_h() + d.gap() * 1.6) as i32)
    }) else { return };
    let mut a = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, uEdge: ABE_BOTTOM, ..Default::default() };
    unsafe {
        if want {
            if !was {
                SHAppBarMessage(ABM_NEW, &mut a);
            }
            a.rc = RECT { top: mon.bottom - h, ..mon };
            SHAppBarMessage(ABM_QUERYPOS, &mut a);
            a.rc.top = a.rc.bottom - h;
            SHAppBarMessage(ABM_SETPOS, &mut a);
        } else if was {
            SHAppBarMessage(ABM_REMOVE, &mut a);
        }
    }
    with(|d| { d.appbar = want; d.draw(); });
}

/// Lo mismo que hace la barra de Windows con el escudo que titila: pasar a la pantalla de permiso.
unsafe fn ver_permiso(h: isize) {
    if IsWindow(Some(hw(h))).as_bool() { SwitchToThisWindow(hw(h), true) }
}

unsafe fn focus(h: isize) {
    let h = hw(h);
    if IsIconic(h).as_bool() {
        let _ = ShowWindowAsync(h, SW_RESTORE);
    }
    if !SetForegroundWindow(h).as_bool() {
        SwitchToThisWindow(h, true);
    }
}

fn keys(k: &[VIRTUAL_KEY]) {
    let mk = |v: VIRTUAL_KEY, up| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    let v: Vec<INPUT> = k.iter().map(|x| mk(*x, false)).chain(k.iter().rev().map(|x| mk(*x, true))).collect();
    unsafe {
        SendInput(&v, size_of::<INPUT>() as i32);
    }
}

/// Notificaciones sin leer; -1 = Windows no dio permiso
static AVISOS: AtomicIsize = AtomicIsize::new(-1);

fn centro_abierto() -> Option<HWND> {
    let t = wide(eterdesk::CENTRO_TITLE);
    unsafe { FindWindowW(PCWSTR::null(), PCWSTR(t.as_ptr())).ok().filter(|h| !h.is_invalid()) }
}

/// Panel propio de sonido, red y notificaciones. Un segundo clic lo cierra.
fn centro(avisos: bool) {
    unsafe {
        if let Some(h) = centro_abierto() { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); return }
        if falta() { return }
        let Some((h, top)) = with(|d| (d.hwnd, d.surf.as_ref().map_or(0.0, |s| s.h as f32) - d.gap() * 2.0 - d.bar_h())) else { return };
        let (mut r, mut p) = (RECT::default(), POINT::default());
        let _ = GetWindowRect(h, &mut r);
        let _ = GetCursorPos(&mut p);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let a = format!("--centro {} {} {}", if avisos { "avisos" } else { "controles" }, p.x, r.top + top as i32);
        if let Err(e) = shell::launch(&sibling("eterdesk.exe"), &a, "", None) { shell::message(APP, &e, MB_ICONWARNING); }
    }
}

/// Centro de notificaciones de Windows: Win+N en Windows 11, Win+A en Windows 10.
fn avisos() {
    let mut b = [0u16; 16];
    let mut n = size_of_val(&b) as u32;
    unsafe {
        use windows::Win32::System::Registry::*;
        let _ = RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n));
    }
    let build = String::from_utf16_lossy(&b).trim_end_matches('\0').parse().unwrap_or(22000);
    keys(&[VK_LWIN, if build >= 22000 { VK_N } else { VK_A }]);
}

/// Cambia el dock por la barra de Windows mientras se usa, y después vuelve.
fn peek() {
    let Some(h) = with(|d| { d.peek = Some(Instant::now()); d.mouse = None; d.hwnd }) else { return };
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
        taskbar::peek();
        keys(&[VK_LWIN, VK_B]); // lleva el foco a los íconos junto al reloj
        SetTimer(Some(h), T_PEEK, 400, None);
    }
}

/// Muestra u oculta nuestro Inicio. La primera vez lanza el proceso, que después queda escondido.
fn toggle_inicio() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let n = wide(eterdesk::EV_INICIO);
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(n.as_ptr())) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
            return;
        }
    }
    if falta() { return }
    if let Err(e) = shell::launch(&sibling("eterdesk.exe"), "--inicio", "", None) {
        shell::message(APP, &e, MB_ICONWARNING);
    }
}

/// Inicio, Archivos, Recursos y Ajustes son otro exe. Si no está, se dice por qué y la tecla Windows vuelve a ser de Windows.
fn falta() -> bool {
    if Path::new(&sibling("eterdesk.exe")).is_file() { return false }
    WIN_KEY.store(false, SeqCst);
    std::thread::spawn(|| shell::message(APP, "Falta eterdesk.exe, el programa del Inicio, Archivos, Recursos y Ajustes.\n\nLo más probable es que el antivirus lo haya puesto en cuarentena. Podés verlo en Seguridad de Windows > Historial de protección.\n\nMientras tanto, la tecla Windows abre el Inicio de Windows.", MB_ICONWARNING));
    true
}

fn close_inicio() {
    unsafe {
        for ev in [eterdesk::EV_INICIO, eterdesk::EV_ESCRITORIO] {
            let n = wide(format!("{ev}.salir"));
            if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(n.as_ptr())) {
                let _ = SetEvent(e);
                let _ = CloseHandle(e);
            }
        }
        if let Some(h) = centro_abierto() { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
    }
}

// ───────────────────────── tecla Windows ─────────────────────────

static WIN_KEY: AtomicBool = AtomicBool::new(false);
static DOCK: AtomicIsize = AtomicIsize::new(0);
/// Se apretó otra tecla junto con Windows: es un atajo (Win+E, Win+L…) y no hay que tocarlo.
static COMBO: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
    if code == HC_ACTION as i32 && WIN_KEY.load(SeqCst) && !k.flags.contains(LLKHF_INJECTED) {
        let win = k.vkCode == VK_LWIN.0 as u32 || k.vkCode == VK_RWIN.0 as u32;
        let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0; // estado anterior a este evento
        if win && down {
            if !held(VK_LWIN) && !held(VK_RWIN) {
                COMBO.store([VK_CONTROL, VK_SHIFT, VK_MENU].into_iter().any(held), SeqCst);
            }
        } else if down {
            COMBO.store(true, SeqCst);
        } else if win && !COMBO.swap(true, SeqCst) {
            // Soltaron Windows sola. Una tecla muda en el medio evita que se abra el Inicio original,
            // y la tecla se suelta igual para que no quede trabada.
            let mk = |v: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(v), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
            let seq = [mk(0xE8, false), mk(0xE8, true), mk(k.vkCode as u16, true)];
            if SendInput(&seq, size_of::<INPUT>() as i32) == 3 {
                let _ = PostMessageW(Some(hw(DOCK.load(SeqCst))), MSG_INICIO, WPARAM(0), LPARAM(0));
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// En su propio hilo: Windows descarta los ganchos lentos y el dock a veces está dibujando.
fn hook_keys(dock: HWND) {
    DOCK.store(dock.0 as isize, SeqCst);
    std::thread::spawn(|| unsafe {
        let m = GetModuleHandleW(None).unwrap_or_default();
        let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), Some(m.into()), 0) else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(h);
    });
}
const MSG_INICIO: u32 = WM_APP + 2;

fn start(item: &Item) {
    let r = match item.kind {
        Kind::Files | Kind::Monitor if falta() => return,
        Kind::Start => { toggle_inicio(); return }
        Kind::Clock | Kind::Bell => { centro(true); return }
        Kind::Status => { centro(false); return }
        Kind::Tray => { peek(); return }
        Kind::Permiso => { if let Some(w) = item.wins.first() { unsafe { ver_permiso(w.hwnd) } } return }
        Kind::Trash => shell::launch("shell:RecycleBinFolder", "", "", None),
        Kind::Files => shell::launch(&item.key, "", "", None),
        Kind::Monitor => shell::launch(&sibling("eterdesk.exe"), "--recursos", "", None),
        Kind::App => {
            let pin = item.pin.and_then(|p| with(|d| d.cfg.pins.get(p).cloned()).flatten());
            let (t, a) = pin.map_or((item.key.clone(), String::new()), |p| (p.target, p.args));
            let cwd = Path::new(&t).parent().filter(|p| p.is_dir()).map(Path::to_path_buf);
            shell::launch(&t, &a, "", cwd.as_deref())
        }
        Kind::Sep | Kind::Gap => return,
    };
    match r {
        Err(e) => { shell::message(APP, &e, MB_ICONWARNING); }
        _ => { with(|d| { if d.tema.dock_bounce { d.bounce = Some((item.key.clone(), Instant::now())); d.animate(); } }); }
    }
}

fn click(i: usize) {
    let fg = unsafe { GetForegroundWindow() }.0 as isize; // en vivo: el aviso de foco puede no haber llegado
    let Some(Some(it)) = with(|d| d.items.get(i).cloned()) else { return };
    if it.wins.is_empty() || matches!(it.kind, Kind::Start | Kind::Permiso) {
        return start(&it);
    }
    unsafe {
        let mine = it.wins.iter().any(|w| w.hwnd == fg) && !IsIconic(hw(fg)).as_bool();
        match (mine, it.wins.len()) {
            (true, 1) => { let _ = ShowWindowAsync(hw(fg), SW_MINIMIZE); }
            (true, _) => focus(it.wins.last().unwrap().hwnd), // rota entre ventanas de la misma app
            (false, _) => focus(it.wins[0].hwnd),
        }
        with(|d| SetTimer(Some(d.hwnd), T_REFRESH, 120, None));
    }
}

fn menu(i: Option<usize>) {
    let Some(d) = with(|d| {
        d.menu_open = true;
        let top = d.bottom() - (d.bar_h() + d.gap() * 2.0) as i32;
        (d.hwnd, i.and_then(|i| d.items.get(i).cloned()), d.cfg.clone(), top)
    }) else { return };
    let (hwnd, item, cfg, top) = d;
    unsafe {
        let m = CreatePopupMenu().unwrap();
        let add = |id: usize, s: &str, on: bool| {
            let t = wide(s.replace('&', "&&"));
            let _ = AppendMenuW(m, MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED }, id, PCWSTR(t.as_ptr()));
        };
        let sep = || { let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null()); };
        if let Some(it) = &item {
            for (n, w) in it.wins.iter().take(30).enumerate() {
                let t: String = w.title.chars().take(60).collect();
                add(100 + n, &t, false);
            }
            if !it.wins.is_empty() { sep() }
            match it.kind {
                Kind::App | Kind::Files => {
                    add(1, if it.wins.is_empty() { "Abrir" } else { "Nueva ventana" }, false);
                    if it.kind == Kind::App {
                        add(2, if it.pin.is_some() { "Quitar del dock" } else { "Mantener en el dock" }, false);
                        if !it.key.starts_with("shell:") { add(3, "Mostrar en la carpeta", false) }
                    }
                    if !it.wins.is_empty() { add(4, if it.wins.len() > 1 { "Cerrar todas las ventanas" } else { "Cerrar" }, false) }
                }
                Kind::Trash => { add(1, "Abrir", false); add(5, "Vaciar papelera…", false) }
                Kind::Clock | Kind::Bell => { add(1, "Notificaciones", false); add(7, "Notificaciones de Windows", false) }
                Kind::Status => { add(1, "Sonido, red y batería", false); add(13, "Íconos de programas en segundo plano", false); add(9, "Redes disponibles", false); add(10, "Sonido", false); add(11, "Mezclador de volumen", false); if with(|d| d.estado.bateria.is_some()) == Some(true) { add(12, "Batería", false) } }
                Kind::Tray => add(1, "Mostrar la barra de Windows un momento", false),
                Kind::Start => { add(1, "Abrir", false); add(8, "Abrir el Inicio de Windows", false) }
                _ => add(1, "Abrir", false),
            }
            sep();
        }
        add(20, "Aumentar íconos al pasar el mouse", cfg.magnify);
        add(21, "Ocultar el dock automáticamente", cfg.autohide);
        add(22, "Ocultar la barra de Windows", cfg.hide_taskbar);
        add(24, "La tecla Windows abre este Inicio", cfg.win_key);
        add(23, "Iniciar con Windows", startup::autostart());
        sep();
        for (n, (s, t)) in SIZES.iter().enumerate() {
            add(30 + n, t, cfg.icon_size == *s);
        }
        sep();
        add(25, "Ajustes de eterDesk…", false);
        add(29, "Salir de eterDesk", false);

        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, p.x, top, None, hwnd, None).0 as usize;
        let _ = DestroyMenu(m);
        with(|d| { d.menu_open = false; d.mouse = None; d.animate(); });
        match (id, &item) {
            (1, Some(it)) => start(it),
            (2, Some(it)) => {
                with(|d| {
                    match it.pin {
                        Some(p) => { d.cfg.pins.remove(p); }
                        None => d.cfg.pins.push(pin_for_key(&it.key)),
                    }
                    d.save();
                    d.relayout();
                });
            }
            (3, Some(it)) => { let _ = shell::launch("explorer.exe", &format!("/select,\"{}\"", it.key), "", None); }
            (4, Some(it)) => it.wins.iter().for_each(|w| { let _ = PostMessageW(Some(hw(w.hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0)); }),
            (5, _) => {
                // hilo aparte: Windows muestra su propia confirmación
                std::thread::spawn(|| { shell::com_init(); let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), 0); });
            }
            (6, _) => centro(false),
            (7, _) => avisos(),
            (100..=199, Some(it)) => focus(it.wins[id - 100].hwnd),
            (20, _) => { with(|d| { d.cfg.magnify ^= true; d.save(); d.draw(); }); }
            (21, _) => { with(|d| { d.cfg.autohide ^= true; d.save(); d.animate(); }); appbar_sync(); }
            (22, _) => {
                // clonar y soltar: ShowWindow/appbar disparan mensajes de vuelta al dock
                let mut c = cfg.clone();
                c.hide_taskbar ^= true;
                if c.hide_taskbar { taskbar::hide(&mut c) } else { taskbar::restore(&mut c) }
                with(|d| { d.cfg.hide_taskbar = c.hide_taskbar; d.cfg.saved_taskbar_state = c.saved_taskbar_state; d.save(); });
                appbar_sync();
            }
            (24, _) => { with(|d| { d.cfg.win_key ^= true; WIN_KEY.store(d.cfg.win_key, SeqCst); d.save(); }); }
            (8, _) => keys(&[VK_LWIN]),
            (13, _) => peek(),
            (9..=12, _) => { let _ = shell::launch(["ms-availablenetworks:", "ms-settings:sound", "ms-settings:apps-volume", "ms-settings:batterysaver"][id - 9], "", "", None); }
            (25, _) => if !falta() { let _ = shell::launch(&sibling("eterdesk.exe"), "--ajustes", "", None); }
            (23, _) => startup::set_autostart(!startup::autostart()),
            (30..=32, _) => {
                with(|d| { d.cfg.icon_size = SIZES[id - 30].0; d.save(); d.relayout(); });
                appbar_sync();
            }
            (29, _) => { let _ = PostMessageW(Some(hwnd), MSG_QUIT, WPARAM(0), LPARAM(0)); }
            _ => {}
        }
    }
}
fn patch(p: DockPatch) {
    let Some(mut c) = with(|d| d.cfg.clone()) else { return };
    // fuera del borrow: ocultar la barra dispara mensajes de vuelta al dock
    if let Some(v) = p.hide_taskbar.filter(|v| *v != c.hide_taskbar) {
        c.hide_taskbar = v;
        if v { taskbar::hide(&mut c) } else { taskbar::restore(&mut c) }
    }
    c.icon_size = p.icon_size.unwrap_or(c.icon_size).clamp(24, 96);
    c.magnify = p.magnify.unwrap_or(c.magnify);
    c.autohide = p.autohide.unwrap_or(c.autohide);
    c.win_key = p.win_key.unwrap_or(c.win_key);
    c.carteles = p.carteles.unwrap_or(c.carteles);
    WIN_KEY.store(c.win_key, SeqCst);
    carteles::ON.store(c.carteles, SeqCst);
    with(|d| { d.cfg = c; d.save(); d.relayout(); d.animate(); });
    appbar_sync();
}

const SIZES: [(i32, &str); 3] = [(38, "Íconos chicos"), (48, "Íconos medianos"), (62, "Íconos grandes")];

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp.0 & 0xffff) as i16 as f32;
    match m {
        WM_MOUSEMOVE => {
            with(|d| {
                if d.mouse.is_none() {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                d.mouse = Some(x);
                // arrastrar para reordenar los fijados
                if let Some((i, x0)) = d.press {
                    d.dragging |= (x - x0).abs() > d.px(10.0);
                    if d.dragging {
                        if let (Some(from), Some(j)) = (d.items.get(i).and_then(|i| i.pin), d.hit(x)) {
                            if let Some(to) = d.items[j].pin.filter(|t| *t != from) {
                                let p = d.cfg.pins.remove(from);
                                d.cfg.pins.insert(to, p);
                                d.press = Some((j, x0));
                                d.refresh();
                            }
                        }
                    }
                }
                if !d.animating && d.amp >= 1.0 && d.slide == 0.0 { d.draw() } else { d.animate() }
            });
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize), // el clic no le roba el foco a tu ventana
        WM_MOUSELEAVE => {
            with(|d| { d.mouse = None; d.press = None; if d.dragging { d.dragging = false; d.save() } d.animate(); });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with(|d| d.press = d.hit(x).map(|i| (i, x)));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // la rueda sobre el estado cambia el volumen; las coordenadas vienen de pantalla
            let mut p = POINT { x: x as i32, y: 0 };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
            if with(|d| d.hit(p.x as f32).is_some_and(|i| d.items[i].kind == Kind::Status)) == Some(true) {
                keys(&[if (wp.0 >> 16) as i16 > 0 { VK_VOLUME_UP } else { VK_VOLUME_DOWN }]);
                SetTimer(Some(h), T_REFRESH, 120, None);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let go = with(|d| {
                let p = d.press.take();
                let drag = std::mem::take(&mut d.dragging);
                if drag { d.save() }
                p.filter(|(i, _)| !drag && d.hit(x) == Some(*i)).map(|p| p.0)
            }).flatten();
            if let Some(i) = go { click(i) }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            if let Some(Some(it)) = with(|d| d.hit(x).map(|i| d.items[i].clone())) { start(&it) }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            menu(with(|d| d.hit(x)).flatten());
            LRESULT(0)
        }
        WM_DROPFILES => {
            let drop = HDROP(wp.0 as _);
            for i in 0..DragQueryFileW(drop, u32::MAX, None) {
                let mut b = [0u16; 1024];
                let n = DragQueryFileW(drop, i, Some(&mut b)) as usize;
                if let Some(p) = pin_from_file(Path::new(&from_wide(&b[..n]))) {
                    with(|d| if !d.cfg.pins.contains(&p) { d.cfg.pins.push(p); d.save(); d.relayout(); });
                }
            }
            DragFinish(drop);
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                T_ANIM => { with(|d| d.step()); }
                T_PEEK => {
                    let t = with(|d| d.peek).flatten();
                    if t.is_none_or(|t| t.elapsed().as_millis() > 2500 && !taskbar::in_use(t.elapsed().as_secs() < 5)) {
                        let _ = KillTimer(Some(h), T_PEEK);
                        let hide = with(|d| { d.peek = None; d.cfg.hide_taskbar }) == Some(true);
                        if hide { taskbar::rehide_if_shown() }
                        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                    }
                }
                T_REFRESH => {
                    let _ = KillTimer(Some(h), T_REFRESH);
                    with(|d| { d.lee_estado(); d.relayout() });
                }
                T_TICK => {
                    if with(|d| d.cfg.hide_taskbar && d.peek.is_none()) == Some(true) { taskbar::rehide_if_shown() }
                    with(|d| {
                        let ch = d.tick_slow();
                        if d.ticks % 5 == 0 || permisos_abiertos() != d.items.iter().filter(|i| i.kind == Kind::Permiso).map(|i| i.wins.len()).sum::<usize>() || GetForegroundWindow().0 as isize != d.fg { d.relayout() } else if ch { d.refresh(); d.draw() } else { d.check_fullscreen() }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_APPBAR => {
            match wp.0 as u32 {
                ABN_POSCHANGED => appbar_sync(),
                ABN_FULLSCREENAPP => { with(|d| d.check_fullscreen()); }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            metrics();
            with(|d| d.relayout());
            appbar_sync();
            LRESULT(0)
        }
        MSG_INICIO => {
            toggle_inicio();
            LRESULT(0)
        }
        WM_COPYDATA => {
            let c = &*(lp.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
            if ![eterdesk::COPY_PIN, eterdesk::COPY_SET, eterdesk::COPY_AVISO].contains(&c.dwData) || c.lpData.is_null() || c.cbData > 8192 {
                return LRESULT(0);
            }
            let b = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
            if c.dwData == eterdesk::COPY_SET {
                return LRESULT(serde_json::from_slice::<DockPatch>(b).map(patch).is_ok() as isize);
            }
            if c.dwData == eterdesk::COPY_AVISO {
                let Ok(a) = serde_json::from_slice(b) else { return LRESULT(0) };
                std::thread::spawn(move || { shell::com_init(); carteles::mostrar(a) });
                return LRESULT(1);
            }
            let ok = serde_json::from_slice::<Pin>(b).ok().and_then(|p| with(|d| {
                let new = !d.cfg.pins.iter().any(|q| q.target.eq_ignore_ascii_case(&p.target));
                if new { d.cfg.pins.push(p); d.save(); d.relayout() }
                new
            }));
            LRESULT((ok == Some(true)) as isize)
        }
        MSG_RELOAD => {
            with(|d| {
                d.eco.apps = config::load::<EcoCfg>("eco.json").apps;
                let t = Tema::load();
                if (t.icons, t.propios, t.accent) != (d.tema.icons, d.tema.propios, d.tema.accent) { d.icons.clear() }
                d.tema = t;
                d.light = is_light();
                d.relayout();
            });
            appbar_sync();
            LRESULT(0)
        }
        MSG_QUIT => {
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_ENDSESSION if wp.0 != 0 => {
            // apagado: Windows nos mata después de esto, así que se restaura acá
            if let Some(mut c) = with(|d| d.cfg.clone()) { taskbar::restore(&mut c) }
            LRESULT(0)
        }
        WM_DESTROY => {
            if with(|d| d.appbar) == Some(true) {
                let mut a = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() };
                SHAppBarMessage(ABM_REMOVE, &mut a);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            thread_local!(static SH: u32 = unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) });
            if m == SH.with(|t| *t) {
                // 0x8006: una ventana titila en la barra porque quiere atención
                if wp.0 == 0x8006 && lp.0 != GetForegroundWindow().0 as isize { with(|d| if d.avisos.insert(lp.0) { d.draw() }); }
                return LRESULT(0);
            }
            thread_local!(static TC: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
            if m == TC.with(|t| *t) && m != 0 {
                // se reinició explorer.exe
                if with(|d| { d.appbar = false; d.cfg.hide_taskbar }) == Some(true) {
                    if let Some(mut c) = with(|d| d.cfg.clone()) { taskbar::hide(&mut c) }
                }
                appbar_sync();
            }
            DefWindowProcW(h, m, wp, lp)
        }
    }
}
