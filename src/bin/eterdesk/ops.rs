//! Operaciones de archivos. Todo pasa por el shell de Windows: progreso, conflictos, papelera y
//! "Deshacer" son los nativos, y el portapapeles es el mismo que usa el Explorador.
use eterdesk::{from_wide, shell, wide};
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Copy,
    Move,
    Trash,
}

/// Qué hacer si en el destino ya hay algo con ese nombre (lo decide el usuario antes de empezar).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clash {
    None,
    Replace,
    KeepBoth,
}

/// Cuántos elementos de `src` chocarían con algo existente en `dst`.
pub fn clashes(src: &[PathBuf], dst: &Path) -> usize {
    src.iter().filter(|p| p.parent() != Some(dst) && dst.join(p.file_name().unwrap_or_default()).exists()).count()
}

/// Bloquea hasta terminar: llamar desde un hilo. Ok(false) = el usuario canceló.
pub fn run(owner: isize, op: Op, src: &[PathBuf], dst: Option<&Path>, clash: Clash) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    // SHFileOperation no soporta rutas largas: avisar en vez de fallar raro
    if let Some(p) = src.iter().find(|p| p.as_os_str().encode_wide().count() >= 259) {
        return Err(format!("La ruta es demasiado larga para esta operación:\n{}", p.display()));
    }
    let mut from: Vec<u16> = vec![];
    for p in src {
        from.extend(p.as_os_str().encode_wide());
        from.push(0);
    }
    from.push(0);
    let here = |p: &PathBuf| dst.is_some() && p.parent() == dst;
    if op == Op::Move && src.iter().all(here) {
        return Ok(true);
    }
    let dup = op != Op::Trash && (src.iter().any(here) || clash == Clash::KeepBoth);
    let mut to: Option<Vec<u16>> = dst.map(|d| {
        if !dup {
            return wide(d);
        }
        // duplicar: un destino explícito por archivo ("informe - copia.pdf")
        let mut used = vec![];
        src.iter().flat_map(|p| { let t = d.join(p.file_name().unwrap_or_default()); let t = if t.exists() && (here(p) || clash == Clash::KeepBoth) { copy_name(&t, &used) } else { t }; used.push(t.clone()); wide(t) }).collect()
    });
    if let Some(t) = &mut to {
        t.push(0);
    }
    let mut f = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0;
    match op {
        Op::Copy | Op::Move => {
            if dup { f |= FOF_MULTIDESTFILES.0 }
            if clash == Clash::Replace { f |= FOF_NOCONFIRMATION.0 }
        }
        // va a la papelera sin preguntar; si no puede ir a la papelera (USB, red), Windows pregunta
        Op::Trash => f |= FOF_NOCONFIRMATION.0 | FOF_WANTNUKEWARNING.0,
    }
    let mut s = SHFILEOPSTRUCTW {
        hwnd: HWND(owner as _),
        wFunc: match op { Op::Copy => FO_COPY, Op::Move => FO_MOVE, Op::Trash => FO_DELETE },
        pFrom: PCWSTR(from.as_ptr()),
        pTo: to.as_ref().map_or(PCWSTR::null(), |t| PCWSTR(t.as_ptr())),
        fFlags: f as _,
        ..Default::default()
    };
    shell::com_init();
    let r = unsafe { SHFileOperationW(&mut s) };
    let aborted = s.fAnyOperationsAborted.as_bool();
    match r {
        0 => Ok(!aborted),
        1223 | 0x75 => Ok(false),
        _ => Err(format!("Windows no pudo completar la operación (código 0x{r:X}).")),
    }
}

fn copy_name(p: &Path, used: &[PathBuf]) -> PathBuf {
    let (stem, ext) = match p.extension().filter(|_| !p.is_dir()) {
        Some(e) => (p.file_stem().unwrap_or_default().to_string_lossy(), format!(".{}", e.to_string_lossy())),
        None => (p.file_name().unwrap_or_default().to_string_lossy(), String::new()),
    };
    (1..)
        .map(|i| p.with_file_name(if i == 1 { format!("{stem} - copia{ext}") } else { format!("{stem} - copia ({i}){ext}") }))
        .find(|c| !c.exists() && !used.contains(c))
        .unwrap()
}

/// Renombra sin pisar nunca un archivo existente.
pub fn rename(p: &Path, new: &str) -> Result<PathBuf, String> {
    let new = new.trim().trim_end_matches('.');
    if new.is_empty() || new.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("Un nombre no puede estar vacío ni tener  \\ / : * ? \" < > |".into());
    }
    let dst = p.with_file_name(new);
    let (a, b) = (wide(p), wide(&dst));
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) }
        .map(|_| dst)
        .map_err(|e| if e.code() == ERROR_ALREADY_EXISTS.to_hresult() || e.code() == ERROR_FILE_EXISTS.to_hresult() {
            format!("Ya existe «{new}» en esta carpeta.")
        } else {
            e.message()
        })
}

pub fn new_folder(dir: &Path) -> Result<PathBuf, String> {
    for i in 1..1000 {
        let p = dir.join(if i == 1 { "Nueva carpeta".into() } else { format!("Nueva carpeta ({i})") });
        match std::fs::create_dir(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("No se pudo crear la carpeta.".into())
}

unsafe fn put(fmt: u32, bytes: &[u8]) -> bool {
    let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
    let p = GlobalLock(h) as *mut u8;
    if p.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    let _ = GlobalUnlock(h);
    SetClipboardData(fmt, Some(HANDLE(h.0))).is_ok()
}

unsafe fn open_clip() -> bool {
    (0..10).any(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(15)); false })
}

const CF_HDROP: u32 = 15;

pub fn clip_write(paths: &[PathBuf], cut: bool) -> bool {
    let mut b: Vec<u8> = vec![];
    for v in [20u32, 0, 0, 0, 1] {
        b.extend(v.to_le_bytes()); // DROPFILES: offset, punto, fNC, fWide
    }
    for p in paths {
        for c in wide(p) {
            b.extend(c.to_le_bytes());
        }
    }
    b.extend([0, 0]);
    unsafe {
        if !open_clip() {
            return false;
        }
        // sin ventana dueña EmptyClipboard deja el dueño en NULL y SetClipboardData puede fallar
        let _ = EmptyClipboard();
        let mut ok = put(CF_HDROP, &b);
        ok &= put(RegisterClipboardFormatW(w!("Preferred DropEffect")), &(if cut { 2u32 } else { 5 }).to_le_bytes());
        let _ = CloseClipboard();
        ok
    }
}

/// (rutas, es_cortar)
pub fn clip_read() -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        if !open_clip() {
            return None;
        }
        let mut v = vec![];
        if let Ok(h) = GetClipboardData(CF_HDROP) {
            let d = HDROP(h.0);
            for i in 0..DragQueryFileW(d, u32::MAX, None) {
                let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                DragQueryFileW(d, i, Some(&mut b));
                v.push(PathBuf::from(from_wide(&b)));
            }
        }
        let mut cut = false;
        if let Ok(h) = GetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect"))) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u32;
            if !p.is_null() {
                cut = p.read_unaligned() & 2 != 0;
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        (!v.is_empty()).then_some((v, cut))
    }
}

pub fn clip_has_files() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP).is_ok() }
}

pub fn clip_clear() {
    unsafe {
        if open_clip() {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}

pub fn properties(p: &Path) {
    let w = wide(p);
    unsafe {
        let _ = SHObjectProperties(None, SHOP_FILEPATH, PCWSTR(w.as_ptr()), PCWSTR::null());
    }
}

pub fn terminal(dir: &Path) -> Result<(), String> {
    let d = dir.to_string_lossy();
    let d = d.trim_end_matches('\\');
    shell::launch("wt.exe", &format!("-d \"{}\"", if d.ends_with(':') { format!("{d}\\.") } else { d.into() }), "", Some(dir))
        .or_else(|_| shell::launch("powershell.exe", "", "", Some(dir)))
}

// ───────── menú contextual nativo (7-Zip, "Enviar a", antivirus…) ─────────

thread_local!(static CM2: std::cell::RefCell<Option<IContextMenu2>> = const { std::cell::RefCell::new(None) });

unsafe extern "system" fn menu_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(m, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM) {
        if let Some(c) = CM2.with(|c| c.borrow().clone()) {
            if c.HandleMenuMsg(m, w, l).is_ok() {
                return LRESULT(if m == WM_INITMENUPOPUP { 0 } else { 1 });
            }
        }
    }
    DefWindowProcW(h, m, w, l)
}

pub fn native_menu(paths: Vec<PathBuf>, done: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        shell::com_init();
        let _ = unsafe { native_menu_inner(&paths) };
        done();
    });
}

unsafe fn native_menu_inner(paths: &[PathBuf]) -> windows::core::Result<()> {
    let mut pidls: Vec<*mut ITEMIDLIST> = vec![];
    for p in paths {
        let w = wide(p);
        let mut pidl = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None)?;
        pidls.push(pidl);
    }
    let mut kids: Vec<*const ITEMIDLIST> = vec![];
    let mut parent: Option<IShellFolder> = None;
    for p in &pidls {
        let mut c = std::ptr::null_mut();
        parent = Some(SHBindToParent(*p, Some(&mut c))?);
        kids.push(c);
    }
    let Some(parent) = parent else { return Ok(()) };
    let cls = w!("eterDesk.Menu");
    let wc = WNDCLASSW { lpfnWndProc: Some(menu_proc), lpszClassName: cls, ..Default::default() };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, cls, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
    let cm: IContextMenu = parent.GetUIObjectOf(hwnd, &kids, None)?;
    let menu = CreatePopupMenu()?;
    cm.QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL | CMF_EXPLORE).ok()?;
    CM2.with(|c| *c.borrow_mut() = cm.cast().ok());
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, None, hwnd, None).0;
    CM2.with(|c| *c.borrow_mut() = None);
    if id > 0 {
        let ci = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd,
            lpVerb: PCSTR((id - 1) as usize as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = cm.InvokeCommand(&ci);
        // algunos comandos siguen usando este hilo un rato después de volver
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut m = MSG::default();
        while std::time::Instant::now() < end {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    let _ = DestroyMenu(menu);
    let _ = DestroyWindow(hwnd);
    for p in pidls {
        ILFree(Some(p));
    }
    Ok(())
}

// ───────── unidades y vigilancia de cambios ─────────

#[derive(Clone, PartialEq, Debug)]
pub struct Drive {
    pub root: PathBuf,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

pub fn drives() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    let mut v = vec![];
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let root = format!("{letter}:\\");
        let w = wide(&root);
        let r = PCWSTR(w.as_ptr());
        unsafe {
            let ty = GetDriveTypeW(r);
            let (mut total, mut free) = (0, 0);
            // lectora vacía o unidad de red caída: no mostrar
            if GetDiskFreeSpaceExW(r, Some(&mut free), Some(&mut total), None).is_err() || total == 0 {
                continue;
            }
            let mut n = [0u16; 261];
            let _ = GetVolumeInformationW(r, Some(&mut n), None, None, None, None);
            let name = from_wide(&n);
            let def = match ty { 2 => "Extraíble", 4 => "Red", 5 => "Disco óptico", _ => "Disco local" };
            v.push(Drive {
                root: root.into(),
                label: format!("{} ({letter}:)", if name.is_empty() { def } else { &name }),
                total, free,
                removable: ty == 2,
            });
        }
    }
    v
}

/// Avisa cuando cambia algo en `dir`. Termina solo cuando `alive` devuelve false.
pub fn watch(dir: PathBuf, alive: impl Fn() -> bool + Send + 'static, changed: impl Fn() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let w = wide(&dir);
        let fl = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let Ok(h) = FindFirstChangeNotificationW(PCWSTR(w.as_ptr()), false, fl) else { return };
        while alive() {
            if windows::Win32::System::Threading::WaitForSingleObject(h, 700) == WAIT_OBJECT_0 {
                std::thread::sleep(std::time::Duration::from_millis(150)); // agrupar ráfagas
                changed();
                if FindNextChangeNotification(h).is_err() {
                    break;
                }
            }
        }
        let _ = FindCloseChangeNotification(h);
    });
}

/// `a` y `b` terminadas en 0. "foto 2" antes que "foto 10", como en Windows.
pub fn natural_cmp(a: &[u16], b: &[u16]) -> std::cmp::Ordering {
    unsafe { StrCmpLogicalW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) }.cmp(&0)
}

pub fn date(filetime: u64) -> String {
    use windows::Win32::System::Time::*;
    let f = FILETIME { dwLowDateTime: filetime as u32, dwHighDateTime: (filetime >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if filetime == 0 || FileTimeToSystemTime(&f, &mut u).is_err() || SystemTimeToTzSpecificLocalTime(None, &u, &mut l).is_err() {
            return "—".into();
        }
    }
    format!("{:02}/{:02}/{} {:02}:{:02}", l.wDay, l.wMonth, l.wYear, l.wHour, l.wMinute)
}

/// Ventana de la app (llamar desde el hilo de la interfaz).
pub fn own_window() -> isize {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() }.0 as isize
}

pub fn key_down(vk: i32) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk) < 0 }
}

/// La app de fotos, documentos en la nube, etc.: leerlos los descargaría.
pub fn is_cloud_only(attr: u32) -> bool {
    attr & (FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0) != 0
}
