//! Ocultar y devolver la barra de tareas de Windows.
//! Regla: el estado original se guarda en disco ANTES de tocar nada, así siempre se puede volver.
use crate::{config, config::DockCfg};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn tray() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok() }
}

fn state(set: Option<u32>) -> u32 {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: tray().unwrap_or_default(), ..Default::default() };
    unsafe {
        match set {
            Some(s) => {
                d.lParam = LPARAM(s as isize);
                SHAppBarMessage(ABM_SETSTATE, &mut d);
                s
            }
            None => SHAppBarMessage(ABM_GETSTATE, &mut d) as u32,
        }
    }
}

pub fn hide(cfg: &mut DockCfg) {
    let Some(t) = tray() else { return };
    if cfg.saved_taskbar_state.is_none() {
        cfg.saved_taskbar_state = Some(state(None));
        config::save("dock.json", cfg);
    }
    state(Some(ABS_AUTOHIDE)); // libera el espacio que reservaba
    unsafe {
        let _ = ShowWindow(t, SW_HIDE);
    }
}

/// Muestra la barra de Windows un momento, para usar los íconos que están junto al reloj.
pub fn peek() {
    if let Some(t) = tray() {
        unsafe {
            let _ = ShowWindow(t, SW_SHOW);
            let _ = SetForegroundWindow(t);
        }
    }
}

/// El usuario sigue en la barra: tiene el foco, el mouse encima o un menú abierto.
pub fn in_use(recent: bool) -> bool {
    unsafe {
        let class = |h: HWND| { let mut b = [0u16; 128]; let n = GetClassNameW(h, &mut b); String::from_utf16_lossy(&b[..n as usize]) };
        let ours = |c: &str| matches!(c, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland" | "XamlExplorerHostIslandWindow" | "#32768" | "TrayNotifyWnd");
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let top = GetAncestor(WindowFromPoint(p), GA_ROOT);
        let fg = class(GetForegroundWindow());
        // la barra conserva el foco aunque ya no se use: después de unos segundos cuenta solo el mouse
        (ours(&fg) && (recent || fg != "Shell_TrayWnd")) || ours(&class(top)) || FindWindowW(w!("#32768"), PCWSTR::null()).is_ok_and(|h| IsWindowVisible(h).as_bool())
    }
}

/// Windows la vuelve a mostrar sola en algunos casos (tecla Win, avisos).
pub fn rehide_if_shown() {
    if let Some(t) = tray() {
        unsafe {
            if IsWindowVisible(t).as_bool() {
                let _ = ShowWindow(t, SW_HIDE);
            }
        }
    }
}

pub fn restore(cfg: &mut DockCfg) {
    if let Some(s) = cfg.saved_taskbar_state.take() {
        state(Some(s));
        if let Some(t) = tray() {
            unsafe {
                let _ = ShowWindow(t, SW_SHOW);
            }
        }
        config::save("dock.json", cfg);
    }
}
