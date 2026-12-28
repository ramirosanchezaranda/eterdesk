//! Volumen, salidas de audio y volumen por programa.
use windows::core::{interface, Interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{Endpoints::IAudioEndpointVolume, *};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};

const NOMBRE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

// Windows no publica una forma de cambiar la salida predeterminada; esta es la que usan EarTrumpet y SoundSwitch.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn m0(&self) -> HRESULT;
    unsafe fn m1(&self) -> HRESULT;
    unsafe fn m2(&self) -> HRESULT;
    unsafe fn m3(&self) -> HRESULT;
    unsafe fn m4(&self) -> HRESULT;
    unsafe fn m5(&self) -> HRESULT;
    unsafe fn m6(&self) -> HRESULT;
    unsafe fn m7(&self) -> HRESULT;
    unsafe fn m8(&self) -> HRESULT;
    unsafe fn m9(&self) -> HRESULT;
    unsafe fn predeterminada(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

#[derive(Clone, PartialEq, Debug)]
pub struct Salida { pub id: String, pub nombre: String, pub actual: bool }

#[derive(Clone)]
pub struct Programa { pub nombre: String, pub exe: String, pub volumen: f32, pub mudo: bool, ctl: ISimpleAudioVolume }

impl Programa {
    pub fn volumen(&mut self, v: f32) { self.volumen = v; unsafe { let _ = self.ctl.SetMasterVolume(v, std::ptr::null()); } }
    pub fn mudo(&mut self, m: bool) { self.mudo = m; unsafe { let _ = self.ctl.SetMute(m, std::ptr::null()); } }
}

fn en() -> windows::core::Result<IMMDeviceEnumerator> { unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } }
fn actual() -> windows::core::Result<IMMDevice> { unsafe { en()?.GetDefaultAudioEndpoint(eRender, eConsole) } }
fn endpoint() -> windows::core::Result<IAudioEndpointVolume> { unsafe { actual()?.Activate(CLSCTX_ALL, None) } }
unsafe fn texto(p: PWSTR) -> String { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }

/// (volumen 0..1, silenciado)
pub fn volumen() -> Option<(f32, bool)> { unsafe { let v = endpoint().ok()?; Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) } }

pub fn fijar(v: f32, mudo: bool) {
    unsafe { if let Ok(e) = endpoint() { let _ = e.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null()); let _ = e.SetMute(mudo, std::ptr::null()); } }
}

pub fn salidas() -> Vec<Salida> {
    let f = || -> windows::core::Result<Vec<Salida>> { unsafe {
        let now = actual().and_then(|d| d.GetId()).map(|p| texto(p)).unwrap_or_default();
        let c = en()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut v = vec![];
        for i in 0..c.GetCount()? {
            let d = c.Item(i)?;
            let id = texto(d.GetId()?);
            let nombre = d.OpenPropertyStore(STGM_READ)?.GetValue(&NOMBRE)?.to_string();
            v.push(Salida { actual: id == now, id, nombre });
        }
        Ok(v)
    } };
    f().unwrap_or_default()
}

pub fn elegir(id: &str) -> bool {
    unsafe {
        let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL) else { return false };
        let w = crate::wide(id);
        [eConsole, eMultimedia, eCommunications].into_iter().all(|r| p.predeterminada(PCWSTR(w.as_ptr()), r).is_ok())
    }
}

/// Programas que están usando el audio. `nombre_de`: a partir del pid, (nombre, ruta del exe).
pub fn programas(nombre_de: impl Fn(u32) -> Option<(String, String)>) -> Vec<Programa> {
    let f = || -> windows::core::Result<Vec<Programa>> { unsafe {
        let m: IAudioSessionManager2 = actual()?.Activate(CLSCTX_ALL, None)?;
        let e = m.GetSessionEnumerator()?;
        let mut v: Vec<Programa> = vec![];
        for i in 0..e.GetCount()? {
            let s: IAudioSessionControl2 = e.GetSession(i)?.cast()?;
            if s.GetState()? == AudioSessionStateExpired { continue }
            let Some((nombre, exe)) = s.GetProcessId().ok().filter(|p| *p != 0).and_then(&nombre_de) else { continue };
            if v.iter().any(|p| p.exe == exe) { continue }
            let ctl: ISimpleAudioVolume = s.cast()?;
            v.push(Programa { nombre, exe, volumen: ctl.GetMasterVolume()?, mudo: ctl.GetMute()?.as_bool(), ctl });
        }
        Ok(v)
    } };
    f().unwrap_or_default()
}
