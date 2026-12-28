//! Programas que arrancan con Windows. Se activan/desactivan igual que el Administrador de tareas
//! (clave StartupApproved): nunca se borra la entrada original.
use std::path::PathBuf;
use winreg::{enums::*, RegKey, RegValue};

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN32: &str = "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub command: String,
    pub enabled: bool,
    /// true = de toda la máquina, cambiarlo pide administrador
    pub machine: bool,
    /// "Run", "Run32" o "StartupFolder"
    pub kind: &'static str,
}

fn hive(machine: bool) -> RegKey {
    RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
}

fn enabled(machine: bool, kind: &str, name: &str) -> bool {
    hive(machine)
        .open_subkey(format!("{APPROVED}\\{kind}"))
        .and_then(|k| k.get_raw_value(name))
        .map_or(true, |v| v.bytes.first().map_or(true, |b| b & 1 == 0))
}

pub fn list() -> Vec<Item> {
    let mut v = vec![];
    for (machine, path, kind) in [(false, RUN, "Run"), (true, RUN, "Run"), (true, RUN32, "Run32")] {
        if let Ok(k) = hive(machine).open_subkey(path) {
            for (name, _) in k.enum_values().flatten() {
                if name.is_empty() {
                    continue;
                }
                let command: String = k.get_value(&name).unwrap_or_default();
                v.push(Item { enabled: enabled(machine, kind, &name), name, command, machine, kind });
            }
        }
    }
    let tail = "Microsoft\\Windows\\Start Menu\\Programs\\Startup";
    let folders = [
        (false, dirs::config_dir().map(|d| d.join(tail))),
        (true, std::env::var_os("ProgramData").map(|d| PathBuf::from(d).join(tail))),
    ];
    for (machine, dir) in folders {
        for e in dir.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let command = e.path().to_string_lossy().into_owned();
            v.push(Item { enabled: enabled(machine, "StartupFolder", &name), name, command, machine, kind: "StartupFolder" });
        }
    }
    v.sort_by_key(|i| i.name.to_lowercase());
    v
}

pub fn set_enabled(machine: bool, kind: &str, name: &str, on: bool) -> std::io::Result<()> {
    let (k, _) = hive(machine).create_subkey_with_flags(format!("{APPROVED}\\{kind}"), KEY_SET_VALUE)?;
    let mut bytes = vec![if on { 2u8 } else { 3 }, 0, 0, 0];
    let t = if on { 0 } else { unsafe { filetime() } };
    bytes.extend_from_slice(&t.to_le_bytes());
    k.set_raw_value(name, &RegValue { bytes: bytes.into(), vtype: REG_BINARY })
}

unsafe fn filetime() -> u64 {
    let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime();
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

pub fn autostart() -> bool {
    hive(false).open_subkey(RUN).and_then(|k| k.get_value::<String, _>(crate::APP)).is_ok()
        && enabled(false, "Run", crate::APP)
}

pub fn set_autostart(on: bool) {
    if let Ok(e) = std::env::current_exe() {
        set_autostart_for(&e, on);
    }
}

pub fn set_autostart_for(e: &std::path::Path, on: bool) {
    if let Ok((k, _)) = hive(false).create_subkey(RUN) {
        if on {
            let _ = k.set_value(crate::APP, &format!("\"{}\"", e.display()));
            let _ = set_enabled(false, "Run", crate::APP, true);
        } else {
            let _ = k.delete_value(crate::APP);
        }
    }
}
