//! Conexión con el modelo: Ollama en la PC, Claude, o cualquier API compatible con OpenAI.
use crate::http;
use eterdesk::config;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug, Default)]
pub enum Prov { #[default] Apagada, Ollama, Claude, Compatible }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct IaCfg {
    pub prov: Prov,
    pub url: String,
    pub model: String,
    /// Clave cifrada con DPAPI: solo se abre con tu usuario de Windows en esta PC
    pub key: String,
    pub folders: Vec<PathBuf>,
}

pub const OLLAMA: &str = "http://127.0.0.1:11434";

impl IaCfg {
    pub fn load() -> IaCfg { config::load("ia.json") }
    pub fn save(&self) { config::save("ia.json", self) }
    pub fn on(&self) -> bool { self.prov != Prov::Apagada }
    pub fn local(&self) -> bool { self.prov == Prov::Ollama && (self.base().contains("127.0.0.1") || self.base().contains("localhost")) }
    pub fn base(&self) -> String {
        let u = self.url.trim().trim_end_matches('/');
        match self.prov { Prov::Ollama if u.is_empty() => OLLAMA.into(), Prov::Claude => "https://api.anthropic.com".into(), _ => u.into() }
    }
    pub fn set_key(&mut self, k: &str) -> Result<(), String> {
        self.key = if k.trim().is_empty() { String::new() } else { hex(&protect(k.trim().as_bytes(), true)?) };
        Ok(())
    }
    fn secret(&self) -> Result<String, String> {
        if self.key.is_empty() { return Ok(String::new()) }
        let b = unhex(&self.key).ok_or("La clave guardada está dañada. Cargala de nuevo en Ajustes > IA y archivos.")?;
        String::from_utf8(protect(&b, false).map_err(|_| "La clave se guardó con otro usuario o en otra PC. Cargala de nuevo en Ajustes > IA y archivos.")?).map_err(|e| e.to_string())
    }
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() { return None }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn protect(b: &[u8], seal: bool) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::*;
    let i = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as _ };
    let mut o = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if seal { CryptProtectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o) } else { CryptUnprotectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o) }.map_err(|e| e.message())?;
        let v = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(o.pbData as _)));
        Ok(v)
    }
}

fn post(url: &str, headers: &[(&str, &str)], body: &Value, secs: i32) -> Result<Value, String> {
    let mut h = vec![("content-type", "application/json")];
    h.extend(headers);
    let (code, b) = http::send("POST", url, &h, &serde_json::to_vec(body).unwrap_or_default(), secs)?;
    parse(code, &b)
}

fn parse(code: u16, b: &[u8]) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(b).unwrap_or(Value::Null);
    if (200..300).contains(&code) { return Ok(v) }
    let m = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or("").chars().take(220).collect::<String>();
    Err(match code {
        401 | 403 => "La clave no es válida o no tiene permiso.".into(),
        404 => format!("El modelo o la dirección no existe. {m}"),
        429 => "Llegaste al límite de uso de la API. Probá en un rato.".into(),
        500.. => format!("El servicio falló ({code}). {m}"),
        _ => format!("Error {code}. {m}"),
    })
}

/// Modelos instalados en Ollama.
pub fn models(c: &IaCfg) -> Result<Vec<String>, String> {
    let (code, b) = http::send("GET", &format!("{}/api/tags", c.base()), &[], &[], 8)?;
    let v = parse(code, &b)?;
    Ok(v["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str().map(String::from)).collect())
}

pub fn is_embed(m: &str) -> bool {
    ["embed", "bge", "minilm", "e5-", "gte-"].iter().any(|k| m.contains(k))
}

pub fn chat(c: &IaCfg, system: &str, user: &str, schema: Option<&Value>) -> Result<String, String> {
    let text = match c.prov {
        Prov::Apagada => return Err("La IA está apagada. Elegí un modelo en Ajustes > IA y archivos.".into()),
        Prov::Ollama => {
            let model = if c.model.is_empty() {
                models(c)?.into_iter().find(|m| !is_embed(m)).ok_or("Ollama no tiene ningún modelo instalado. Por ejemplo: ollama pull qwen3")?
            } else { c.model.clone() };
            let mut b = json!({"model": model, "stream": false, "options": {"num_ctx": 8192, "temperature": 0.2}, "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}]});
            if let Some(s) = schema { b["format"] = s.clone() }
            // la primera vez tiene que cargar el modelo en memoria
            post(&format!("{}/api/chat", c.base()), &[], &b, 240)?["message"]["content"].as_str().map(String::from)
        }
        Prov::Claude => {
            let k = c.secret()?;
            if k.is_empty() { return Err("Falta la clave de la API. Cargala en Ajustes > IA y archivos.".into()) }
            let mut b = json!({"model": if c.model.is_empty() { "claude-haiku-5-5" } else { &c.model }, "max_tokens": 3000, "system": system, "messages": [{"role": "user", "content": user}]});
            if let Some(s) = schema { b["output_config"] = json!({"format": {"type": "json_schema", "schema": s}}) }
            let v = post(&format!("{}/v1/messages", c.base()), &[("x-api-key", &k), ("anthropic-version", "2026-10-21")], &b, 120)?;
            match v["stop_reason"].as_str() {
                Some("refusal") => return Err("El modelo no quiso responder ese pedido.".into()),
                Some("max_tokens") if schema.is_some() => return Err("La respuesta quedó cortada. Pedí algo más simple.".into()),
                _ => {}
            }
            v["content"].as_array().map(|a| a.iter().filter(|x| x["type"] == "text").filter_map(|x| x["text"].as_str()).collect::<String>())
        }
        Prov::Compatible => {
            if c.base().is_empty() || c.model.is_empty() { return Err("Faltan la dirección o el modelo en Ajustes > IA y archivos.".into()) }
            let k = format!("Bearer {}", c.secret()?);
            let h: Vec<(&str, &str)> = if c.key.is_empty() { vec![] } else { vec![("authorization", &k)] };
            let mut r = Err(String::new());
            // no todos los modelos aceptan un esquema (en Groq, varios dan error 400): se baja de a un escalón
            for paso in if schema.is_some() { 0..3 } else { 2..3 } {
                let sys = match schema { Some(s) if paso > 0 => format!("{system}\n\nRespondé únicamente con un objeto JSON que cumpla este esquema:\n{s}"), _ => system.to_string() };
                let mut b = json!({"model": c.model, "messages": [{"role": "system", "content": sys}, {"role": "user", "content": user}]});
                match (schema, paso) {
                    (Some(s), 0) => b["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "respuesta", "strict": true, "schema": s}}),
                    (Some(_), 1) => b["response_format"] = json!({"type": "json_object"}),
                    _ => {}
                }
                r = post(&format!("{}/chat/completions", c.base()), &h, &b, 180);
                if !matches!(&r, Err(e) if e.starts_with("Error 4")) { break }
            }
            r?["choices"][0]["message"]["content"].as_str().map(String::from)
        }
    };
    let t = text.unwrap_or_default();
    // algunos modelos locales dejan su razonamiento a la vista
    let t = t.rsplit("</think>").next().unwrap_or("").trim().to_string();
    if t.is_empty() { Err("El modelo devolvió una respuesta vacía.".into()) } else { Ok(t) }
}

pub fn embed(c: &IaCfg, model: &str, input: &[String]) -> Result<Vec<Vec<f32>>, String> {
    let v = post(&format!("{}/api/embed", c.base()), &[], &json!({"model": model, "input": input, "truncate": true}), 120)?;
    let e: Vec<Vec<f32>> = serde_json::from_value(v["embeddings"].clone()).map_err(|_| "El modelo de búsqueda respondió algo inesperado.")?;
    if e.len() != input.len() { return Err("El modelo de búsqueda devolvió menos resultados de los pedidos.".into()) }
    Ok(e)
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn clave_cifrada() {
        let mut c = IaCfg::default();
        c.set_key("sk-prueba-ñ").unwrap();
        assert!(!c.key.contains("prueba") && unhex(&c.key).is_some());
        assert_eq!(c.secret().unwrap(), "sk-prueba-ñ");
    }
}
