//! Red, sonido y batería para el dock.
use windows::Win32::Media::Audio::{eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::NetworkManagement::IpHelper::{GetBestInterface, GetIfEntry, MIB_IFROW};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Red { #[default] Nada, Wifi, Cable }

#[derive(Clone, PartialEq, Default, Debug)]
pub struct Estado {
    pub red: Red,
    /// 0 a 100; None = sin salida de audio
    pub volumen: Option<u8>,
    pub mudo: bool,
    /// carga y si está enchufada; None = PC de escritorio
    pub bateria: Option<(u8, bool)>,
}

pub fn leer() -> Estado {
    unsafe {
        let mut e = Estado::default();
        // interfaz por la que se sale a internet; no manda nada, solo consulta la tabla de rutas
        let mut i = 0;
        if GetBestInterface(u32::from_ne_bytes([8, 8, 8, 8]), &mut i) == 0 {
            let mut r = MIB_IFROW { dwIndex: i, ..Default::default() };
            e.red = if GetIfEntry(&mut r) == 0 && r.dwType == 71 { Red::Wifi } else { Red::Cable };
        }
        let audio = || -> windows::core::Result<(f32, bool)> {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let v: IAudioEndpointVolume = en.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            Ok((v.GetMasterVolumeLevelScalar()?, v.GetMute()?.as_bool()))
        };
        if let Ok((v, m)) = audio() { e.volumen = Some((v * 100.0).round() as u8); e.mudo = m }
        let mut p = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut p).is_ok() && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100 { e.bateria = Some((p.BatteryLifePercent, p.ACLineStatus == 1)) }
        e
    }
}

impl Estado {
    pub fn texto(&self) -> String {
        let mut t = vec![match self.red { Red::Nada => "Sin conexión", Red::Wifi => "Wi-Fi", Red::Cable => "Red por cable" }.to_string()];
        t.push(match self.volumen { None => "Sin audio".into(), Some(_) if self.mudo => "Silenciado".into(), Some(v) => format!("Volumen {v} %") });
        if let Some((b, c)) = self.bateria { t.push(format!("Batería {b} %{}", if c { ", cargando" } else { "" })) }
        t.join(" · ")
    }
}
