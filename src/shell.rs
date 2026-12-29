use crate::{from_wide, wide};
use std::path::Path;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// BGRA premultiplicado, de arriba hacia abajo.
#[derive(Clone)]
pub struct Bitmap {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
}

pub fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

unsafe fn read_bitmap(hbm: HBITMAP) -> Option<Bitmap> {
    let mut bm = BITMAP::default();
    if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
        return None;
    }
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut px = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let n = GetDIBits(dc, hbm, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    (n > 0).then_some(Bitmap { w, h, px })
}

fn fix_alpha(b: &mut Bitmap) {
    if b.px.chunks_exact(4).all(|p| p[3] == 0) {
        b.px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    } else if b.px.chunks_exact(4).any(|p| p[0].max(p[1]).max(p[2]) > p[3]) {
        for p in b.px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
}

pub fn hicon_bitmap(icon: HICON) -> Option<Bitmap> {
    unsafe {
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let color = read_bitmap(ii.hbmColor);
        let mask = read_bitmap(ii.hbmMask);
        let _ = DeleteObject(ii.hbmColor.into());
        let _ = DeleteObject(ii.hbmMask.into());
        let mut b = color?;
        // Íconos viejos sin canal alfa: la transparencia está en la máscara.
        if b.px.chunks_exact(4).all(|p| p[3] == 0) {
            if let Some(m) = mask.filter(|m| m.w == b.w && m.h >= b.h) {
                for (p, k) in b.px.chunks_exact_mut(4).zip(m.px.chunks_exact(4)) {
                    if k[0] == 0 { p[3] = 255 } else { p.fill(0) }
                }
            }
        }
        fix_alpha(&mut b);
        Some(b)
    }
}

/// Ícono (o miniatura) que Windows usa para `target`: archivo, carpeta o "shell:AppsFolder\...".
pub fn image(target: &str, size: i32, icon_only: bool) -> Option<Bitmap> {
    unsafe {
        let w = wide(target);
        let item: windows::core::Result<IShellItemImageFactory> =
            SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None);
        if let Ok(f) = item {
            let flags = if icon_only { SIIGBF_ICONONLY } else { SIIGBF_RESIZETOFIT };
            if let Ok(h) = f.GetImage(SIZE { cx: size, cy: size }, flags) {
                let b = read_bitmap(h);
                let _ = DeleteObject(h.into());
                if let Some(mut b) = b {
                    fix_alpha(&mut b);
                    if b.w > 8 && b.px.chunks_exact(4).any(|p| p[3] != 0) {
                        return Some(b);
                    }
                }
            }
        }
        // Plan B: ícono de 32 px por la API clásica.
        let mut fi = SHFILEINFOW::default();
        let attr = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
        let mut fl = SHGFI_ICON | SHGFI_LARGEICON;
        if !Path::new(target).exists() {
            fl |= SHGFI_USEFILEATTRIBUTES;
        }
        if SHGetFileInfoW(PCWSTR(w.as_ptr()), attr, Some(&mut fi), size_of::<SHFILEINFOW>() as u32, fl) == 0 {
            return None;
        }
        let b = hicon_bitmap(fi.hIcon);
        let _ = DestroyIcon(fi.hIcon);
        b
    }
}

/// Posición del ícono en la lista del sistema. `kind`: solo por extensión, sin mirar el archivo.
unsafe fn sys_index(target: &str, kind: bool) -> Option<i32> {
    let w = wide(target);
    let mut fi = SHFILEINFOW::default();
    let size = size_of::<SHFILEINFOW>() as u32;
    let attr = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    if kind {
        return (SHGetFileInfoW(PCWSTR(w.as_ptr()), attr, Some(&mut fi), size, SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES) != 0).then_some(fi.iIcon);
    }
    let mut id = std::ptr::null_mut();
    SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut id, 0, None).ok()?;
    let r = SHGetFileInfoW(PCWSTR(id as *const u16), attr, Some(&mut fi), size, SHGFI_PIDL | SHGFI_SYSICONINDEX);
    CoTaskMemFree(Some(id as _));
    (r != 0).then_some(fi.iIcon)
}

unsafe fn sys_icon(index: i32) -> Option<Bitmap> {
    for list in [SHIL_JUMBO, SHIL_EXTRALARGE, SHIL_LARGE] {
        let Ok(l) = SHGetImageList::<IImageList>(list as i32) else { continue };
        let Ok(ic) = l.GetIcon(index, ILD_TRANSPARENT.0) else { continue };
        let b = hicon_bitmap(ic);
        let _ = DestroyIcon(ic);
        if b.as_ref().is_some_and(|b| b.px.chunks_exact(4).any(|p| p[3] != 0)) { return b }
    }
    None
}

/// Windows conoce esa app o ese archivo.
pub fn existe(target: &str) -> bool { unsafe { sys_index(target, false).is_some() } }

/// El programa no trae ícono propio y Windows le pone el genérico.
pub fn generic_icon(target: &str) -> bool {
    unsafe { target.to_lowercase().ends_with(".exe") && sys_index(target, false).is_some_and(|i| Some(i) == sys_index("x.exe", true)) }
}

/// El ícono que muestra una ventana abierta.
pub fn window_icon(h: HWND) -> Option<Bitmap> {
    unsafe {
        let mut r = 0usize;
        SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 150, Some(&mut r));
        if r == 0 { r = GetClassLongPtrW(h, GCLP_HICON) }
        if r == 0 { None } else { hicon_bitmap(HICON(r as _)) }
    }
}

/// De los archivos de logo de una app de la Tienda, el mejor: sin placa y lo más grande hasta 256.
fn mejor_logo(stem: &str, names: &[String]) -> Option<String> {
    let stem = stem.to_lowercase();
    names.iter().filter_map(|n| {
        let l = n.to_lowercase();
        let rest = l.strip_prefix(&stem)?.strip_suffix(".png")?;
        if !(rest.is_empty() || rest.starts_with('.')) || rest.contains("contrast") { return None }
        let num = |k: &str| rest.split(['.', '_']).find_map(|t| t.strip_prefix(k)?.parse::<i32>().ok());
        let px = num("targetsize-").or(num("scale-").map(|s| 44 * s / 100)).unwrap_or(44).min(256);
        let plate = if rest.contains("altform-unplated") { 2000 } else if rest.contains("altform-lightunplated") { 1500 } else if rest.contains("targetsize-") { 500 } else { 0 };
        // uno sin placa pero diminuto no le gana a uno grande
        Some((px + if px >= 40 { plate } else { 0 }, n.clone()))
    }).max().map(|x| x.1)
}

/// Logo original de una app de la Tienda, sin el fondo de acento que le agrega Windows.
unsafe fn store_logo(target: &str) -> Option<Bitmap> {
    use windows::Win32::Foundation::PROPERTYKEY;
    const INSTALL: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 15 };
    const LOGO: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x86d40b4d_9069_443c_819a_2a54090dccec), pid: 2 };
    let w = wide(target);
    let it: IShellItem2 = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
    let get = |k: &PROPERTYKEY| { let p = it.GetString(k).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.filter(|s| !s.is_empty()) };
    let logo = Path::new(&get(&INSTALL)?).join(get(&LOGO)?);
    let names: Vec<String> = std::fs::read_dir(logo.parent()?).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let best = mejor_logo(&logo.file_stem()?.to_string_lossy(), &names)?;
    let im = image::open(logo.with_file_name(best)).ok()?.into_rgba8();
    let mut b = Bitmap { w: im.width() as i32, h: im.height() as i32, px: im.into_raw() };
    for p in b.px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        let m = |v: u8| ((v as u32 * a + 127) / 255) as u8;
        (p[0], p[1], p[2]) = (m(p[2]), m(p[1]), m(p[0]));
    }
    Some(b)
}

/// Acceso directo que Windows no resuelve: se usa el ícono del programa al que apunta.
unsafe fn link_icon(lnk: &str) -> Option<Bitmap> {
    let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let w = wide(lnk);
    l.cast::<IPersistFile>().ok()?.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
    let mut b = [0u16; 1024];
    l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
    let t = from_wide(&b);
    if t.is_empty() || t.to_lowercase().ends_with(".lnk") { None } else { app_icon(&t) }
}

/// El de una herramienta de Windows dibujado por eterDesk si el usuario lo eligió; si no, el de la app.
pub fn app_icon_for(target: &str) -> Option<Bitmap> {
    let t = crate::tema::Tema::load();
    match crate::dibujo::para(target).filter(|_| t.propios) { Some(i) => Some(crate::dibujo::dibujar(i, t.accent)), None => app_icon(target) }
}

/// Ícono de una app para mostrar en una placa propia: sin marco, sin fondo de acento, sin flechas ni marcas.
pub fn app_icon(target: &str) -> Option<Bitmap> {
    unsafe {
        let store = target.to_lowercase().starts_with("shell:appsfolder");
        if store {
            if let Some(b) = store_logo(target) { return Some(b) }
            // sin acceso a los archivos: se le saca el fondo a la imagen que arma Windows
            return image(target, 256, true).map(|b| crate::icono::sin_fondo(crate::icono::sin_marco(b)));
        }
        if target.to_lowercase().ends_with(".lnk") && sys_index(target, false).is_none_or(|i| Some(i) == sys_index("x.sinextension", true)) {
            if let Some(b) = link_icon(target) { return Some(b) }
        }
        // el genérico de "archivo desconocido" no sirve: ahí se prueba con el otro método
        sys_index(target, false).filter(|i| Some(*i) != sys_index("x.sinextension", true)).and_then(|i| sys_icon(i)).or_else(|| image(target, 256, true)).map(crate::icono::sin_marco)
    }
}

#[cfg(test)]
mod t {
    #[test]
    fn elige_logo_sin_placa() {
        let v: Vec<String> = ["Square44x44Logo.scale-200.png", "Square44x44Logo.targetsize-16_altform-unplated.png", "Square44x44Logo.targetsize-256.png", "Square44x44Logo.targetsize-256_altform-unplated.png", "Square44x44Logo.targetsize-256_altform-unplated_contrast-black.png", "Square44x44LogoX.scale-400.png"].map(String::from).to_vec();
        assert_eq!(super::mejor_logo("Square44x44Logo", &v).unwrap(), v[3]);
        assert_eq!(super::mejor_logo("square44x44logo", &v[..2]).unwrap(), v[0]);
        assert!(super::mejor_logo("Otro", &v).is_none());
    }
}

pub fn trash_image(full: bool) -> Option<Bitmap> {
    unsafe {
        let mut si = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
        SHGetStockIconInfo(if full { SIID_RECYCLERFULL } else { SIID_RECYCLER }, SHGSI_SYSICONINDEX, &mut si).ok()?;
        for list in [SHIL_JUMBO, SHIL_EXTRALARGE, SHIL_LARGE] {
            if let Ok(l) = SHGetImageList::<IImageList>(list as i32) {
                if let Ok(ic) = l.GetIcon(si.iSysImageIndex, ILD_TRANSPARENT.0) {
                    let b = hicon_bitmap(ic);
                    let _ = DestroyIcon(ic);
                    if b.is_some() {
                        return b;
                    }
                }
            }
        }
        None
    }
}

pub fn trash_count() -> i64 {
    unsafe {
        let mut q = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        if SHQueryRecycleBinW(PCWSTR::null(), &mut q).is_ok() { q.i64NumItems } else { 0 }
    }
}

/// ShellExecute. `verb` vacío = abrir. Devuelve el error listo para mostrar.
pub fn launch(target: &str, args: &str, verb: &str, cwd: Option<&Path>) -> Result<(), String> {
    let (t, a, v) = (wide(target), wide(args), wide(verb));
    let c = cwd.map(wide);
    let p = |w: &Vec<u16>, on: bool| if on { PCWSTR(w.as_ptr()) } else { PCWSTR::null() };
    let r = unsafe {
        ShellExecuteW(
            None,
            p(&v, !verb.is_empty()),
            PCWSTR(t.as_ptr()),
            p(&a, !args.is_empty()),
            c.as_ref().map_or(PCWSTR::null(), |c| PCWSTR(c.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    let code = r.0 as usize;
    match code {
        33.. => Ok(()),
        2 | 3 => Err(format!("No se encontró «{target}».")),
        5 => Err("Acceso denegado o cancelado.".into()),
        31 => {
            open_with(target);
            Ok(())
        }
        _ => Err(format!("Windows no pudo abrir «{target}» (código {code}).")),
    }
}

pub fn open_with(path: &str) {
    let path = wide(path);
    std::thread::spawn(move || unsafe {
        com_init();
        let i = OPENASINFO {
            pcszFile: PCWSTR(path.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION,
        };
        let _ = SHOpenWithDialog(None, &i);
    });
}

/// (destino, argumentos) de un acceso directo.
pub fn resolve_lnk(lnk: &Path) -> Option<(String, String)> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let w = wide(lnk);
        l.cast::<IPersistFile>().ok()?.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        l.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let path = from_wide(&buf);
        let mut a = [0u16; 1024];
        let _ = l.GetArguments(&mut a);
        (!path.is_empty()).then(|| (path, from_wide(&a)))
    }
}

/// Nombre para mostrar de un exe (FileDescription) o de una app empaquetada.
pub fn display_name(target: &str) -> String {
    unsafe {
        if target.starts_with("shell:") {
            let w = wide(target);
            if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(w.as_ptr()), None) {
                if let Ok(p) = i.GetDisplayName(SIGDN_NORMALDISPLAY) {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as _));
                    return s;
                }
            }
        } else if let Some(s) = file_description(target) {
            return s;
        }
    }
    Path::new(target).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| target.into())
}

unsafe fn file_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::*;
    let w = wide(path);
    let n = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
    if n == 0 {
        return None;
    }
    let mut data = vec![0u8; n as usize];
    GetFileVersionInfoW(PCWSTR(w.as_ptr()), None, n, data.as_mut_ptr() as _).ok()?;
    let mut p = std::ptr::null_mut();
    let mut len = 0;
    let tr = wide("\\VarFileInfo\\Translation");
    if !VerQueryValueW(data.as_ptr() as _, PCWSTR(tr.as_ptr()), &mut p, &mut len).as_bool() || len < 4 {
        return None;
    }
    let (lang, cp) = (*(p as *const u16), *(p as *const u16).add(1));
    let q = wide(format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"));
    if !VerQueryValueW(data.as_ptr() as _, PCWSTR(q.as_ptr()), &mut p, &mut len).as_bool() || len == 0 {
        return None;
    }
    let s = from_wide(std::slice::from_raw_parts(p as *const u16, len as usize)).trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub fn light_theme() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
        .is_ok_and(|v| v == 1)
}

pub fn message(title: &str, text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (t, x) = (wide(title), wide(text));
    unsafe { MessageBoxW(None, PCWSTR(x.as_ptr()), PCWSTR(t.as_ptr()), flags | MB_SETFOREGROUND | MB_TOPMOST) }
}

pub fn dock_window() -> Option<HWND> {
    let c = wide(crate::DOCK_CLASS);
    unsafe { FindWindowW(PCWSTR(c.as_ptr()), PCWSTR::null()).ok() }
}
