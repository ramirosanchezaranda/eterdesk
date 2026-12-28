//! Red por cable, Wi-Fi y Bluetooth.
use windows::core::{GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp, WiFi::*};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

#[derive(Clone, Debug, PartialEq)]
pub struct Placa { pub nombre: String, pub detalle: String, pub ip: String, pub wifi: bool, pub mbps: u64 }

/// Conexiones activas que salen a internet (tienen puerta de enlace).
pub fn placas() -> Vec<Placa> {
    unsafe {
        let mut n = 32768u32;
        let mut b = vec![0u64; n as usize / 8];
        let p = b.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        if GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS, None, Some(p), &mut n) != 0 { return vec![] }
        let mut v = vec![];
        let mut a = p;
        while !a.is_null() {
            let x = &*a;
            a = x.Next;
            if x.OperStatus != IfOperStatusUp || x.FirstGatewayAddress.is_null() || x.FirstUnicastAddress.is_null() { continue }
            let s = &*((*x.FirstUnicastAddress).Address.lpSockaddr as *const SOCKADDR_IN);
            let ip = std::net::Ipv4Addr::from(u32::from_be(s.sin_addr.S_un.S_addr)).to_string();
            v.push(Placa { nombre: x.FriendlyName.to_string().unwrap_or_default(), detalle: x.Description.to_string().unwrap_or_default(), ip, wifi: x.IfType == 71, mbps: if x.ReceiveLinkSpeed == u64::MAX { 0 } else { x.ReceiveLinkSpeed / 1_000_000 } });
        }
        v
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wifi { pub nombre: String, pub senal: u32, pub conectada: bool, pub segura: bool, pub perfil: String }

struct Wlan(HANDLE);
impl Drop for Wlan { fn drop(&mut self) { unsafe { WlanCloseHandle(self.0, None); } } }
impl Wlan {
    fn open() -> Option<(Wlan, GUID)> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 { return None }
            let w = Wlan(h);
            let mut l = std::ptr::null_mut();
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() { return None }
            let g = ((*l).dwNumberOfItems > 0).then(|| (*l).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(l as _);
            g.map(|g| (w, g))
        }
    }
}

pub fn buscar() { if let Some((w, g)) = Wlan::open() { unsafe { WlanScan(w.0, &g, None, None, None); } } }

/// None = la PC no tiene Wi-Fi
pub fn redes() -> Option<Vec<Wifi>> {
    let (w, g) = Wlan::open()?;
    unsafe {
        let mut l = std::ptr::null_mut();
        if WlanGetAvailableNetworkList(w.0, &g, 0, None, &mut l) != 0 || l.is_null() { return Some(vec![]) }
        let items = std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize);
        let mut v: Vec<Wifi> = vec![];
        for n in items {
            let nombre = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..n.dot11Ssid.uSSIDLength.min(32) as usize]).into_owned();
            if nombre.is_empty() { continue }
            let r = Wifi { nombre, senal: n.wlanSignalQuality, conectada: n.dwFlags & 1 != 0, segura: n.bSecurityEnabled.as_bool(), perfil: crate::from_wide(&n.strProfileName) };
            // la misma red sale dos veces cuando ya tiene perfil guardado
            match v.iter_mut().find(|x| x.nombre == r.nombre) { Some(x) => if r.conectada || (x.perfil.is_empty() && !r.perfil.is_empty()) { *x = r }, None => v.push(r) }
        }
        WlanFreeMemory(l as _);
        v.sort_by_key(|r| (!r.conectada, r.perfil.is_empty(), std::cmp::Reverse(r.senal)));
        Some(v)
    }
}

/// Se conecta a una red ya guardada en Windows.
pub fn conectar(perfil: &str) -> bool {
    let Some((w, g)) = Wlan::open() else { return false };
    let p = crate::wide(perfil);
    let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(p.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
    unsafe { WlanConnect(w.0, &g, &c, None) == 0 }
}

pub fn desconectar() { if let Some((w, g)) = Wlan::open() { unsafe { WlanDisconnect(w.0, &g, None); } } }

/// Interruptores de Wi-Fi y Bluetooth: (es bluetooth, prendido). Usar fuera del hilo de la interfaz.
pub fn radios() -> Vec<(bool, bool)> {
    let f = || -> windows::core::Result<Vec<(bool, bool)>> {
        let mut v: Vec<(bool, bool)> = vec![];
        for r in Radio::GetRadiosAsync()?.get()? {
            let k = r.Kind()?;
            if k != RadioKind::WiFi && k != RadioKind::Bluetooth { continue }
            let b = k == RadioKind::Bluetooth;
            if !v.iter().any(|x| x.0 == b) { v.push((b, r.State()? == RadioState::On)) }
        }
        Ok(v)
    };
    f().unwrap_or_default()
}

pub fn prender(bluetooth: bool, on: bool) -> bool {
    let f = || -> windows::core::Result<()> {
        Radio::RequestAccessAsync()?.get()?;
        for r in Radio::GetRadiosAsync()?.get()? {
            if r.Kind()? == if bluetooth { RadioKind::Bluetooth } else { RadioKind::WiFi } { r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.get()?; }
        }
        Ok(())
    };
    f().is_ok()
}
