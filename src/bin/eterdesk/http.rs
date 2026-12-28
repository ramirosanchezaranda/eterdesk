//! HTTP con WinHTTP: usa el proxy y los certificados de Windows, sin sumar una librería TLS.
use eterdesk::wide;
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

struct H(*mut core::ffi::c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { let _ = WinHttpCloseHandle(self.0); } }
    }
}

pub const MAX: usize = 4 << 20;

pub fn send(method: &str, url: &str, headers: &[(&str, &str)], body: &[u8], secs: i32) -> Result<(u16, Vec<u8>), String> {
    let (scheme, rest) = url.trim().split_once("://").ok_or("La dirección tiene que empezar con http:// o https://")?;
    let tls = match scheme { "https" => true, "http" => false, _ => return Err("Solo se admite http o https.".into()) };
    let (host, path) = rest.split_once('/').map_or((rest, String::new()), |(h, p)| (h, p.to_string()));
    let (name, port) = match host.rsplit_once(':') { Some((h, p)) => (h, p.parse::<u16>().map_err(|_| "Puerto inválido.")?), None => (host, if tls { 443 } else { 80 }) };
    if name.is_empty() || headers.iter().any(|h| h.1.contains(['\r', '\n'])) { return Err("Dirección inválida.".into()) }
    let err = |e: windows::core::Error| -> String {
        match e.code().0 as u32 & 0xffff {
            12002 => "Tardó demasiado en responder.".into(),
            12007 => format!("No se encontró «{name}». ¿Hay internet?"),
            12029 | 12030 => format!("No se pudo conectar con {host}."),
            12175 => format!("El certificado de {name} no es válido."),
            _ => format!("Error de red ({}).", e.code().0 as u32 & 0xffff),
        }
    };
    unsafe {
        let s = H(WinHttpOpen(w!("eterDesk"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if s.0.is_null() { return Err("Windows no pudo abrir la red.".into()) }
        let _ = WinHttpSetTimeouts(s.0, 5000, 6000, secs * 1000, secs * 1000);
        let hn = wide(name);
        let c = H(WinHttpConnect(s.0, PCWSTR(hn.as_ptr()), port, 0));
        let (m, p) = (wide(method), wide(format!("/{path}")));
        let r = H(WinHttpOpenRequest(c.0, PCWSTR(m.as_ptr()), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if tls { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }));
        if r.0.is_null() { return Err("Dirección inválida.".into()) }
        // sin redirecciones automáticas cuando va una clave: no debe terminar en otro servidor
        if headers.iter().any(|h| h.0.eq_ignore_ascii_case("x-api-key") || h.0.eq_ignore_ascii_case("authorization")) {
            let _ = WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_REDIRECTS.to_le_bytes()));
        }
        let h: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        let hw: Vec<u16> = h.encode_utf16().collect();
        WinHttpSendRequest(r.0, (!hw.is_empty()).then_some(&hw), (!body.is_empty()).then_some(body.as_ptr() as _), body.len() as u32, body.len() as u32, 0).map_err(err)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(err)?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut()).map_err(err)?;
        let mut out = vec![];
        loop {
            let mut b = [0u8; 16384];
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n).map_err(err)?;
            if n == 0 { break }
            out.extend_from_slice(&b[..n as usize]);
            if out.len() > MAX { return Err("La respuesta es demasiado grande.".into()) }
        }
        Ok((code as u16, out))
    }
}
