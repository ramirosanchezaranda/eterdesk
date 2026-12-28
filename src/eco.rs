//! Modo eco: lo mismo que "Modo de eficiencia" del Administrador de tareas (EcoQoS + prioridad baja),
//! aplicado solo mientras la app NO está en primer plano.
use crate::from_wide;
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;

pub fn processes() -> Vec<(u32, String)> {
    let mut v = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok {
            v.push((e.th32ProcessID, from_wide(&e.szExeFile).to_lowercase()));
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    v
}

fn set(pid: u32, eco: bool, prio: PROCESS_CREATION_FLAGS) -> Option<u32> {
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let old = GetPriorityClass(h);
        let m = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
        let st = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if eco { m } else { 0 }, // 0 = que vuelva a decidir Windows
            StateMask: if eco { m } else { 0 },
        };
        let _ = SetProcessInformation(h, ProcessPowerThrottling, &st as *const _ as _, size_of_val(&st) as u32);
        let r = SetPriorityClass(h, prio);
        let _ = CloseHandle(h);
        r.ok().map(|_| old)
    }
}

/// pid -> (exe, prioridad original)
#[derive(Default)]
pub struct Eco {
    pub apps: Vec<String>,
    on: HashMap<u32, (String, u32)>,
}

impl Eco {
    pub fn update(&mut self, foreground_exe: &str) {
        if self.apps.is_empty() && self.on.is_empty() {
            return;
        }
        let procs = processes();
        let want = |n: &str| self.apps.iter().any(|a| a == n) && n != foreground_exe;
        let undo: Vec<u32> = self
            .on
            .iter()
            .filter(|(p, (n, _))| !want(n) || !procs.iter().any(|(q, m)| q == *p && m == n))
            .map(|(p, _)| *p)
            .collect();
        for p in undo {
            let (n, prio) = self.on.remove(&p).unwrap();
            if procs.iter().any(|(q, m)| *q == p && *m == n) {
                set(p, false, PROCESS_CREATION_FLAGS(prio));
            }
        }
        let add: Vec<_> = procs.into_iter().filter(|(p, n)| want(n) && !self.on.contains_key(p)).collect();
        for (p, n) in add {
            if let Some(old) = set(p, true, IDLE_PRIORITY_CLASS) {
                let old = if old == 0 || old == IDLE_PRIORITY_CLASS.0 { NORMAL_PRIORITY_CLASS.0 } else { old };
                self.on.insert(p, (n, old));
            }
        }
    }

    pub fn clear(&mut self) {
        self.apps.clear();
        self.update("");
    }
}
