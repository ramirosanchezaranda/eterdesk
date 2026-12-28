//! Widgets del Inicio. Un widget es una descripción (bloques), nunca código: la IA puede armar
//! cualquiera, y lo peor que puede salir mal es que quede feo.
use crate::ia::{self, IaCfg};
use crate::ui::{self, elide};
use crate::{apps, http};
use eframe::egui::*;
use egui_phosphor::regular as ic;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Block {
    /// texto | numero | dato | barra | grafico | lista | tareas | contador | faltan | temporizador | boton
    pub tipo: String,
    pub etiqueta: String,
    pub valor: String,
    pub lista: String,
    pub items: Vec<String>,
    pub minutos: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Spec {
    pub titulo: String,
    /// chico | ancho | grande
    pub tamano: String,
    /// vidrio | negro | claro | salvia | acento | resplandor
    pub color: String,
    pub fuente: String,
    pub cada_minutos: f64,
    pub bloques: Vec<Block>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Widget {
    pub id: u64,
    #[serde(flatten)]
    pub spec: Spec,
    pub hechas: Vec<bool>,
    pub cuenta: i64,
    /// segundos desde 1970 en que termina el temporizador
    pub fin: u64,
}

pub enum Act { Open(String), Save }

pub fn schema() -> Value {
    let s = json!({"type": "string"});
    let e = |v: &[&str]| json!({"type": "string", "enum": v});
    json!({"type": "object", "additionalProperties": false,
        "required": ["titulo", "tamano", "color", "fuente", "cada_minutos", "bloques"],
        "properties": {"titulo": s, "tamano": e(&["chico", "ancho", "grande"]), "color": e(&["vidrio", "negro", "claro", "salvia", "acento", "resplandor"]), "fuente": s, "cada_minutos": {"type": "number"},
            "bloques": {"type": "array", "items": {"type": "object", "additionalProperties": false,
                "required": ["tipo", "etiqueta", "valor", "lista", "items", "minutos"],
                "properties": {"tipo": e(&["texto", "numero", "dato", "barra", "grafico", "lista", "tareas", "contador", "faltan", "temporizador", "boton"]),
                    "etiqueta": s, "valor": s, "lista": s, "items": {"type": "array", "items": s}, "minutos": {"type": "number"}}}}}})
}

const SYS: &str = r#"Diseñás widgets para la pantalla de inicio de una PC. Devolvés solo JSON con este formato:
titulo: 1 a 3 palabras. tamano: chico (cuadrado), ancho (apaisado bajo) o grande (cuadrado doble). color: vidrio, negro, claro, salvia, acento o resplandor.
bloques: de 1 a 6, de arriba hacia abajo. Campos que no uses: "" o [] o 0.
- texto: valor. - numero: valor grande y etiqueta chica debajo. - dato: etiqueta a la izquierda, valor a la derecha.
- barra: etiqueta, y valor de 0 a 100. - grafico: lista = ruta a un array de números.
- lista: lista = ruta a un array, valor = plantilla de cada fila (usa {campo}).
- tareas: items = pendientes para tildar. - contador: etiqueta, suma y resta con botones, minutos = meta (0 si no hay).
- faltan: valor = fecha AAAA-MM-DD o AAAA-MM-DDTHH:MM, etiqueta = qué pasa ese día. - temporizador: minutos.
- boton: etiqueta, y valor = nombre de una app instalada o una dirección https.
Los valores son plantillas. Datos de la PC: {hora} {fecha} {cpu} {ram} {ram_gb} {disco_libre} {bateria}.
Datos de internet: poné en fuente UNA dirección https que devuelva JSON sin clave, y usá su ruta entre llaves: {current.temperature_2m} {0.venta}. Con |0 o |1 se eligen los decimales: {venta|0}. Si no hace falta internet, fuente = "".
APIs que funcionan (usá estas y no inventes otras):
- Dólar argentino: https://dolarapi.com/v1/dolares/blue (también oficial, bolsa, contadoconliqui, tarjeta, cripto) → compra, venta. Todas juntas: https://dolarapi.com/v1/dolares → array con nombre, compra, venta.
- Clima: https://api.open-meteo.com/v1/forecast?latitude=LAT&longitude=LON&current=temperature_2m,relative_humidity_2m,wind_speed_10m,precipitation&hourly=temperature_2m&daily=temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=3 → current.temperature_2m, daily.temperature_2m_max.0, hourly.temperature_2m (array). Poné las coordenadas de la ciudad pedida.
- Monedas: https://open.er-api.com/v6/latest/USD → rates.EUR. - Cripto: https://api.coingecko.com/api/v3/simple/price?ids=bitcoin,ethereum&vs_currencies=usd → bitcoin.usd.
- Repositorio: https://api.github.com/repos/DUEÑO/REPO → stargazers_count, open_issues_count.
Si piden algo que no se puede con esto, hacé lo más útil que sí se pueda. Textos en español rioplatense, cortos."#;

pub fn create(c: &IaCfg, ask: &str, from: Option<&Spec>, today: &str) -> Result<Spec, String> {
    let u = match from {
        Some(s) => format!("Hoy es {today}. Este es un widget que ya existe:\n{}\n\nCambialo así: {ask}", serde_json::to_string(s).unwrap_or_default()),
        None => format!("Hoy es {today}. Widget pedido: {ask}"),
    };
    let sc = schema();
    let t = ia::chat(c, SYS, &u, Some(&sc))?;
    parse(&t)
}

pub fn parse(t: &str) -> Result<Spec, String> {
    // por si el modelo lo envuelve en ```json
    let j = t.find('{').zip(t.rfind('}')).filter(|(a, b)| a < b).map(|(a, b)| &t[a..=b]).ok_or("El modelo no devolvió un widget. Probá describirlo de otra forma.")?;
    let mut s: Spec = serde_json::from_str(j).map_err(|_| "El modelo devolvió un widget mal armado. Probá de nuevo o con un modelo más grande.")?;
    s.bloques.truncate(6);
    s.bloques.retain(|b| !b.tipo.is_empty());
    s.fuente = s.fuente.trim().into();
    if !s.fuente.is_empty() && !safe(&s.fuente) { return Err("El widget quería leer una dirección no permitida. Probá pedirlo de otra forma.".into()) }
    if s.bloques.is_empty() { return Err("El widget salió vacío. Describilo con más detalle.".into()) }
    for b in &mut s.bloques { b.items.truncate(12) }
    Ok(s)
}

/// Solo https a un nombre público: un widget no puede leer la red de tu casa.
pub fn safe(u: &str) -> bool {
    let Some(r) = u.strip_prefix("https://") else { return false };
    let h = r.split(['/', '?', '#']).next().unwrap_or("");
    !h.contains(['@', ':', '[']) && h.contains('.') && h.rsplit('.').next().is_some_and(|t| t.len() > 1 && t.chars().all(|c| c.is_ascii_alphabetic())) && ![".local", ".lan", ".internal", ".home"].iter().any(|x| h.to_lowercase().ends_with(x))
}

pub fn host(u: &str) -> &str {
    u.trim_start_matches("https://").split(['/', '?']).next().unwrap_or("")
}

pub fn fetch(u: &str) -> Result<Value, String> {
    if !safe(u) { return Err("Dirección no permitida.".into()) }
    let (code, b) = http::send("GET", u, &[("accept", "application/json")], &[], 12)?;
    if code != 200 { return Err(format!("{} respondió {code}.", host(u))) }
    serde_json::from_slice(&b).map_err(|_| format!("{} no devolvió datos legibles.", host(u)))
}

fn walk<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').filter(|p| !p.is_empty()).try_fold(v, |v, p| p.parse::<usize>().ok().and_then(|i| v.get(i)).or_else(|| v.get(p)))
}

pub fn num(n: f64, dec: Option<usize>) -> String {
    let d = dec.unwrap_or(if n.fract().abs() < 1e-9 { 0 } else if n.abs() >= 100.0 { 0 } else if n.abs() < 1.0 { 3 } else { 1 });
    let s = format!("{:.*}", d, n.abs());
    let (i, f) = s.split_once('.').map_or((s.as_str(), ""), |x| x);
    let mut o = String::new();
    for (k, c) in i.chars().enumerate() { if k > 0 && (i.len() - k) % 3 == 0 { o.push('.') } o.push(c) }
    format!("{}{o}{}{f}", if n < 0.0 { "-" } else { "" }, if f.is_empty() { "" } else { "," })
}

/// Reemplaza {ruta|decimales}. Lo que no existe queda como "—".
pub fn fill(t: &str, sys: &dyn Fn(&str) -> Option<String>, data: Option<&Value>) -> String {
    let (mut o, mut r) = (String::new(), t);
    while let Some((a, b)) = r.split_once('{') {
        o += a;
        let Some((k, rest)) = b.split_once('}') else { o.push('{'); r = b; continue };
        let (p, d) = k.split_once('|').map_or((k, None), |(p, d)| (p, d.trim().parse().ok().map(|n: usize| n.min(6))));
        o += &sys(p.trim()).or_else(|| data.and_then(|v| walk(v, p.trim())).and_then(|v| match v {
            Value::Number(n) => n.as_f64().map(|n| num(n, d)),
            Value::String(s) => Some(match s.parse::<f64>() { Ok(n) if d.is_some() => num(n, d), _ => s.chars().take(200).collect() }),
            Value::Bool(b) => Some(if *b { "sí" } else { "no" }.into()),
            _ => None,
        })).unwrap_or("—".into());
        r = rest;
    }
    o + r
}

pub fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

/// Días y horas que faltan, en hora local.
fn left(v: &str) -> Option<(i64, i64)> {
    use windows::Win32::{Foundation::*, System::{SystemInformation::GetLocalTime, Time::SystemTimeToFileTime}};
    let (d, h) = v.trim().split_once(['T', ' ']).unwrap_or((v.trim(), "00:00"));
    let p: Vec<u16> = d.split('-').filter_map(|x| x.parse().ok()).collect();
    let q: Vec<u16> = h.split(':').filter_map(|x| x.parse().ok()).collect();
    if p.len() != 3 { return None }
    let f = |s: &SYSTEMTIME| -> Option<i64> { let mut f = FILETIME::default(); unsafe { SystemTimeToFileTime(s, &mut f).ok()? }; Some((((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) / 10_000_000) as i64) };
    let t = f(&SYSTEMTIME { wYear: p[0], wMonth: p[1], wDay: p[2], wHour: *q.first().unwrap_or(&0), wMinute: *q.get(1).unwrap_or(&0), ..Default::default() })?;
    let mut n = unsafe { GetLocalTime() };
    if v.trim().len() <= 10 { (n.wHour, n.wMinute, n.wSecond, n.wMilliseconds) = (0, 0, 0, 0) } // sin hora: contar días enteros
    let s = t - f(&n)?;
    Some((s.div_euclid(86400), s.rem_euclid(86400) / 3600))
}

/// Columnas y alto, en cuadros. El modelo elige el tamaño, pero nada queda cortado: si el contenido no entra, crece.
pub fn units(s: &Spec) -> (usize, f32) {
    let (cols, base) = match s.tamano.as_str() { "ancho" => (2, 0.62), "grande" => (2, 1.25), _ => (1, 1.0f32) };
    let lines = |t: &str| (t.chars().count() as f32 / if cols == 2 { 52.0 } else { 22.0 }).ceil().clamp(1.0, 8.0);
    let l = |b: &Block| if b.etiqueta.is_empty() { 0.0 } else { 19.0 };
    let need: f32 = s.bloques.iter().map(|b| match b.tipo.as_str() {
        "numero" => 52.0 + l(b), "dato" => 23.0, "barra" => 36.0, "grafico" => 70.0 + l(b), "lista" => 110.0,
        "tareas" => b.items.len().min(8) as f32 * 25.0 + 26.0, "contador" => 54.0 + l(b), "calendario" => 160.0, "faltan" => 66.0 + 18.0 * lines(&b.etiqueta).min(2.0) + 6.0,
        "temporizador" => 98.0, "boton" => 40.0, _ => 19.0 * lines(&b.valor) + 7.0,
    }).sum();
    (cols, base.max((need + 49.0) / 224.0).min(2.6))
}

pub struct Env<'a> {
    pub sys: &'a dyn Fn(&str) -> Option<String>,
    pub data: Option<&'a Result<Value, String>>,
    pub hot: Color32,
    pub s: f32,
}

/// (fondo, texto). None = vidrio o resplandor, que los pinta el Inicio.
pub fn colors(c: &str, hot: Color32) -> (Option<Color32>, Color32) {
    match c {
        "negro" => (Some(Color32::from_rgb(24, 23, 23)), Color32::WHITE),
        "claro" => (Some(Color32::from_rgb(248, 250, 237)), Color32::from_rgb(24, 23, 23)),
        "salvia" => (Some(Color32::from_rgb(197, 201, 184)), Color32::from_rgb(24, 23, 23)),
        "acento" => (Some(hot), ui::on(hot)),
        _ => (None, Color32::WHITE),
    }
}

pub fn draw(ui: &mut Ui, r: Rect, w: &mut Widget, e: &Env, live: bool) -> Vec<Act> {
    let mut acts = vec![];
    let s = e.s;
    let fg = colors(&w.spec.color, e.hot).1;
    let dim = fg.gamma_multiply(0.74);
    let p = ui.painter().with_clip_rect(r);
    let font = |z: f32, f: &str| FontId::new(z * s, if f.is_empty() { FontFamily::Proportional } else { FontFamily::Name(f.into()) });
    let i = 18.0 * s;
    let (x0, x1) = (r.left() + i, r.right() - i);
    let ww = x1 - x0;
    let data = e.data.and_then(|d| d.as_ref().ok());
    let g = elide(ui, &w.spec.titulo, font(13.0, ""), dim, ww, 1, false);
    p.galley(pos2(x0, r.top() + i - 3.0 * s), g, dim);
    let mut y = r.top() + i + if w.spec.titulo.is_empty() { 0.0 } else { 19.0 * s };
    let bottom = r.bottom() - 14.0 * s;
    if !w.spec.fuente.is_empty() && data.is_none() {
        let t = match e.data { Some(Err(m)) => m.clone(), _ => "Cargando…".into() };
        let g = elide(ui, &t, font(13.0, ""), fg, ww, 4, false);
        p.galley(pos2(x0, y + 4.0 * s), g, fg);
        return acts;
    }
    let click = |ui: &mut Ui, c: Rect, k: (usize, usize), name: &str| {
        let q = ui.interact(c.intersect(r), Id::new(("w", w.id, k, live)), Sense::click());
        q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
        q
    };
    let n = w.spec.bloques.len();
    let blocks = w.spec.bloques.clone();
    for (bi, b) in blocks.iter().enumerate() {
        if y > bottom - 12.0 * s { break }
        let val = fill(&b.valor, e.sys, data);
        let lab = fill(&b.etiqueta, e.sys, data);
        let room = bottom - y;
        match b.tipo.as_str() {
            "numero" => {
                // el número más grande que entre a lo ancho y a lo alto
                let mut z = if n == 1 { 64.0f32 } else { 44.0 }.min(room / s * 0.62).max(18.0);
                let mut g = elide(ui, &val, font(z, "title"), fg, f32::INFINITY, 1, false);
                if g.size().x > ww { z *= ww / g.size().x; g = elide(ui, &val, font(z, "title"), fg, ww + 2.0, 1, false) }
                p.galley(pos2(x0 - 1.0 * s, y - 3.0 * s), g.clone(), fg);
                y += g.size().y - 2.0 * s;
                if !lab.is_empty() { let g = elide(ui, &lab, font(12.5, ""), dim, ww, 1, false); p.galley(pos2(x0, y), g, dim); y += 19.0 * s }
            }
            "dato" => {
                let v = elide(ui, &val, font(14.0, "medium"), fg, ww * 0.6, 1, false);
                let l = elide(ui, &lab, font(13.0, ""), dim, ww - v.size().x - 8.0 * s, 1, false);
                p.galley(pos2(x0, y), l, dim);
                p.galley(pos2(x1 - v.size().x, y - 0.5 * s), v, fg);
                y += 23.0 * s;
            }
            "barra" => {
                let f = val.trim_end_matches('%').trim().replace('.', "").replace(',', ".").parse::<f32>().unwrap_or(0.0).clamp(0.0, 100.0) / 100.0;
                let v = elide(ui, &format!("{:.0} %", f * 100.0), font(13.0, "medium"), fg, ww, 1, false);
                let l = elide(ui, &lab, font(13.0, ""), dim, ww - v.size().x - 8.0 * s, 1, false);
                p.galley(pos2(x0, y), l, dim);
                p.galley(pos2(x1 - v.size().x, y), v, fg);
                let q = Rect::from_min_size(pos2(x0, y + 20.0 * s), vec2(ww, 7.0 * s));
                p.rect_filled(q, (3.5 * s) as u8, fg.gamma_multiply(0.2));
                p.rect_filled(Rect::from_min_size(q.min, vec2(ww * f, q.height())), (3.5 * s) as u8, if w.spec.color == "acento" || fg != Color32::WHITE { fg } else { e.hot });
                y += 36.0 * s;
            }
            "grafico" => {
                let v: Vec<f32> = data.and_then(|d| walk(d, &b.lista)).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_f64().map(|x| x as f32)).take(400).collect()).unwrap_or_default();
                if !lab.is_empty() { let g = elide(ui, &lab, font(12.5, ""), dim, ww, 1, false); p.galley(pos2(x0, y), g, dim); y += 19.0 * s }
                let h = (bottom - y).min(74.0 * s).max(16.0);
                if v.len() > 1 {
                    let (a, z) = v.iter().fold((f32::MAX, f32::MIN), |(a, z), v| (a.min(*v), z.max(*v)));
                    let k = (z - a).max(1e-6);
                    let m = (v.len() - 1) as f32;
                    let pts: Vec<Pos2> = v.iter().enumerate().map(|(i, v)| pos2(x0 + ww * i as f32 / m, y + 2.0 + (h - 4.0) * (1.0 - (v - a) / k))).collect();
                    p.add(Shape::line(pts, Stroke::new(2.2 * s, if fg == Color32::WHITE { e.hot } else { fg })));
                }
                y += h + 8.0 * s;
            }
            "lista" => {
                let a = data.and_then(|d| if b.lista.is_empty() { Some(d) } else { walk(d, &b.lista) }).and_then(Value::as_array).cloned().unwrap_or_default();
                for it in a.iter().take(12) {
                    if y + 18.0 * s > bottom { break }
                    let t = fill(&b.valor, e.sys, Some(it));
                    let g = elide(ui, &t, font(13.5, ""), fg, ww, 1, false);
                    p.galley(pos2(x0, y), g, fg);
                    y += 22.0 * s;
                }
                if a.is_empty() { txt(&p, pos2(x0, y), "Sin datos.", font(13.0, ""), dim); y += 20.0 * s }
            }
            "tareas" => {
                w.hechas.resize(w.hechas.len().max(b.items.len()), false);
                let mut del = None;
                for (k, t) in b.items.iter().enumerate() {
                    if y + 20.0 * s > bottom - if live { 26.0 * s } else { 0.0 } { txt(&p, pos2(x0, y), &format!("y {} más", b.items.len() - k), font(12.5, ""), dim); y += 18.0 * s; break }
                    let c = Rect::from_min_size(pos2(x0 - 4.0 * s, y - 2.0 * s), vec2(ww + 8.0 * s, 24.0 * s));
                    let q = click(ui, c, (bi, k), t);
                    let on = w.hechas[k];
                    let m = pos2(x0 + 8.0 * s, c.center().y);
                    if on { p.circle_filled(m, 7.5 * s, if fg == Color32::WHITE { e.hot } else { fg }); txt_c(&p, m, ic::CHECK, font(10.0, ""), if fg == Color32::WHITE { ui::on(e.hot) } else { ui::on(fg) }); } else { p.circle_stroke(m, 7.0 * s, Stroke::new(1.5_f32, dim)); }
                    let g = elide(ui, t, font(14.0, ""), if on { dim } else { fg }, ww - 42.0 * s, 1, false);
                    let at = pos2(x0 + 24.0 * s, c.center().y - g.size().y / 2.0);
                    if on { p.hline(at.x..=at.x + g.size().x, c.center().y + 1.0, Stroke::new(1.2_f32, dim)); }
                    p.galley(at, g, fg);
                    if q.hovered() && live {
                        let x = Rect::from_center_size(pos2(x1 - 6.0 * s, c.center().y), Vec2::splat(20.0 * s));
                        txt_c(&p, x.center(), ic::X, font(12.0, ""), dim);
                        if q.clicked() && q.interact_pointer_pos().is_some_and(|m| x.contains(m)) { del = Some(k); continue }
                    }
                    if q.clicked() && live { w.hechas[k] ^= true; acts.push(Act::Save) }
                    y += 25.0 * s;
                }
                if let Some(k) = del { w.spec.bloques[bi].items.remove(k); w.hechas.remove(k); acts.push(Act::Save) }
                if !live { txt(&p, pos2(x0, y), "Agregar…", font(14.0, ""), dim); }
                if live && y + 22.0 * s < bottom + 8.0 * s && b.items.len() < 40 {
                    let id = Id::new(("nueva", w.id, bi));
                    let mut t: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
                    let q = ui.put(Rect::from_min_size(pos2(x0 - 2.0, y - 1.0), vec2(ww, 24.0 * s)), TextEdit::singleline(&mut t).id(id.with("e")).font(font(14.0, "")).text_color(fg).hint_text(RichText::new("Agregar…").color(dim)).frame(false).char_limit(80));
                    if q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !t.trim().is_empty() {
                        w.spec.bloques[bi].items.push(t.trim().into());
                        w.hechas.resize(w.spec.bloques[bi].items.len(), false);
                        t.clear();
                        q.request_focus();
                        acts.push(Act::Save);
                    }
                    ui.data_mut(|d| d.insert_temp(id, t));
                    y += 24.0 * s;
                }
            }
            "contador" => {
                let g = p.text(pos2(x0, y - 4.0 * s), Align2::LEFT_TOP, w.cuenta, font(46.0f32.min(room / s * 0.6), "title"), fg);
                if b.minutos > 0.0 { txt(&p, pos2(g.right() + 5.0 * s, g.bottom() - 24.0 * s), &format!("de {:.0}", b.minutos), font(13.0, ""), dim); }
                for (k, (icon, d)) in [(ic::MINUS, -1), (ic::PLUS, 1)].into_iter().enumerate() {
                    let c = pos2(x1 - 15.0 * s - (1 - k) as f32 * 37.0 * s, g.center().y);
                    let q = click(ui, Rect::from_center_size(c, Vec2::splat(33.0 * s)), (bi, 100 + k), if d > 0 { "Sumar" } else { "Restar" });
                    p.circle_filled(c, 15.5 * s, fg.gamma_multiply(if q.hovered() { 0.32 } else { 0.18 }));
                    txt_c(&p, c, icon, font(14.0, ""), fg);
                    if q.clicked() && live { w.cuenta = (w.cuenta + d).max(0); acts.push(Act::Save) }
                }
                y = g.bottom();
                if !lab.is_empty() { let g = elide(ui, &lab, font(12.5, ""), dim, ww, 1, false); p.galley(pos2(x0, y), g, dim); y += 19.0 * s }
            }
            "faltan" => {
                let (a, u) = match left(&b.valor) {
                    Some((0, h)) if b.valor.len() > 10 => (h.to_string(), if h == 1 { "hora" } else { "horas" }),
                    Some((0, _)) => ("Hoy".into(), ""),
                    Some((d, _)) if d < 0 => ("Ya pasó".into(), ""),
                    Some((d, _)) => (d.to_string(), if d == 1 { "día" } else { "días" }),
                    None => ("—".into(), "fecha inválida"),
                };
                let g = p.text(pos2(x0, y - 4.0 * s), Align2::LEFT_TOP, a, font(56.0f32.min(room / s * 0.62), "title"), fg);
                txt(&p, pos2(g.right() + 6.0 * s, g.bottom() - 27.0 * s), u, font(15.0, ""), dim);
                y = g.bottom();
                let g = elide(ui, &lab, font(13.5, ""), fg, ww, 2, false);
                p.galley(pos2(x0, y), g.clone(), fg);
                y += g.size().y + 6.0 * s;
            }
            "temporizador" => {
                let run = w.fin > now();
                let t = if run { w.fin - now() } else { (b.minutos.clamp(0.0, 1440.0) * 60.0) as u64 };
                let g = p.text(pos2(x0, y - 4.0 * s), Align2::LEFT_TOP, if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{:02}:{:02}", t / 60, t % 60) }, font(46.0f32.min(room / s * 0.6), "title"), fg);
                y = g.bottom() + 5.0 * s;
                let c = Rect::from_min_size(pos2(x0, y), vec2(104.0, 31.0) * s);
                let q = click(ui, c, (bi, 200), if run { "Parar" } else { "Empezar" });
                p.rect_filled(c, (15.0 * s) as u8, fg.gamma_multiply(if q.hovered() { 0.32 } else { 0.18 }));
                txt_c(&p, c.center(), &format!("{}  {}", if run { ic::STOP } else { ic::PLAY }, if run { "Parar" } else { "Empezar" }), font(13.5, "medium"), fg);
                if q.clicked() && live { w.fin = if run { 0 } else { now() + t }; acts.push(Act::Save) }
                y = c.bottom() + 8.0 * s;
            }
            "calendario" => {
                let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                let (first, days) = crate::inicio::month(t.wYear as i32, t.wMonth as i32);
                let (cw, ch) = (ww / 7.0, ((bottom - y) / 7.0).min(26.0 * s));
                let at = |c: i32, r: i32| pos2(x0 + (c as f32 + 0.5) * cw, y + (r as f32 + 0.5) * ch);
                for (k, l) in ["L", "M", "M", "J", "V", "S", "D"].iter().enumerate() { txt_c(&p, at(k as i32, 0), l, font(11.0, ""), dim) }
                for d in 1..=days {
                    let k = first + d - 1;
                    let (q, today) = (at(k % 7, 1 + k / 7), d == t.wDay as i32);
                    if today { p.circle_filled(q, (ch * 0.54).min(cw * 0.5), e.hot); }
                    txt_c(&p, q, &d.to_string(), font(12.0, "medium"), if today { ui::on(e.hot) } else if k % 7 > 4 { dim } else { fg });
                }
                y += ch * 7.0;
            }
            "boton" => {
                let c = Rect::from_min_size(pos2(x0, y), vec2(ww, 33.0 * s));
                let q = click(ui, c, (bi, 300), &lab);
                p.rect_filled(c, (16.0 * s) as u8, fg.gamma_multiply(if q.hovered() { 0.32 } else { 0.18 }));
                let g = elide(ui, &lab, font(13.5, "medium"), fg, ww - 20.0 * s, 1, false);
                p.galley(c.center() - g.size() / 2.0, g, fg);
                if q.clicked() && live { acts.push(Act::Open(b.valor.clone())) }
                y = c.bottom() + 7.0 * s;
            }
            _ => {
                let g = elide(ui, &val, font(if n == 1 { 19.0 } else { 15.0 }, ""), fg, ww, ((room / (20.0 * s)) as usize).clamp(1, 12), false);
                p.galley(pos2(x0, y), g.clone(), fg);
                y += g.size().y + 7.0 * s;
            }
        }
    }
    acts
}

fn txt(p: &Painter, at: Pos2, t: &str, f: FontId, c: Color32) { p.text(at, Align2::LEFT_TOP, t, f, c); }
fn txt_c(p: &Painter, at: Pos2, t: &str, f: FontId, c: Color32) { p.text(at, Align2::CENTER_CENTER, t, f, c); }

/// Qué abrir con un botón: solo https o una app instalada, buscada por nombre.
pub fn target(v: &str, all: &std::collections::HashMap<String, apps::App>) -> Option<String> {
    if v.starts_with("https://") { return safe(v).then(|| v.into()) }
    let k = apps::fold(v.trim());
    if k.is_empty() { return None }
    all.values().find(|a| a.key == k).or_else(|| all.values().filter(|a| a.key.contains(&k)).min_by_key(|a| a.key.len())).map(|a| a.id.clone())
}

/// Versiones de las tarjetas del Inicio para llevar al escritorio.
pub fn reloj() -> Spec { Spec { tamano: "ancho".into(), color: "resplandor".into(), bloques: vec![b("numero", "{fecha_larga}", "{hora}")], ..Default::default() } }
pub fn equipo() -> Spec { Spec { titulo: "Equipo".into(), tamano: "chico".into(), color: "salvia".into(), bloques: vec![b("numero", "procesador", "{cpu} %"), b("barra", "Memoria", "{ram}"), b("dato", "Disco libre", "{disco_libre}")], ..Default::default() } }
pub fn calendario() -> Spec { Spec { titulo: "Calendario".into(), tamano: "chico".into(), color: "vidrio".into(), bloques: vec![b("calendario", "", "")], ..Default::default() } }

fn b(tipo: &str, etiqueta: &str, valor: &str) -> Block { Block { tipo: tipo.into(), etiqueta: etiqueta.into(), valor: valor.into(), ..Default::default() } }

/// Listos para usar, sin IA.
pub fn gallery() -> Vec<Spec> {
    let s = |t: &str, z: &str, c: &str, f: &str, m: f64, b: Vec<Block>| Spec { titulo: t.into(), tamano: z.into(), color: c.into(), fuente: f.into(), cada_minutos: m, bloques: b };
    vec![
        s("Pendientes", "chico", "claro", "", 0.0, vec![Block { items: vec![], ..b("tareas", "", "") }]),
        s("Dólar blue", "chico", "negro", "https://dolarapi.com/v1/dolares/blue", 10.0, vec![b("numero", "Venta", "${venta|0}"), b("dato", "Compra", "${compra|0}")]),
        s("Buenos Aires", "ancho", "resplandor", "https://api.open-meteo.com/v1/forecast?latitude=-34.61&longitude=-58.38&current=temperature_2m,relative_humidity_2m&hourly=temperature_2m&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1", 30.0,
            vec![b("numero", "Máx. {daily.temperature_2m_max.0|0}°   Mín. {daily.temperature_2m_min.0|0}°   Humedad {current.relative_humidity_2m} %", "{current.temperature_2m|0}°"), Block { lista: "hourly.temperature_2m".into(), ..b("grafico", "", "") }]),
        s("Foco", "chico", "acento", "", 0.0, vec![Block { minutos: 25.0, ..b("temporizador", "", "") }]),
        s("Agua", "chico", "vidrio", "", 0.0, vec![Block { minutos: 8.0, ..b("contador", "vasos hoy", "") }]),
        s("Disco y memoria", "chico", "salvia", "", 0.0, vec![b("dato", "Libre en disco", "{disco_libre}"), b("dato", "Memoria", "{ram_gb}"), b("barra", "Memoria usada", "{ram}")]),
    ]
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn plantillas() {
        let d = json!({"venta": 1450.5, "a": [{"n": "Blue"}], "s": "12.5"});
        let f = |t: &str| fill(t, &|k| (k == "cpu").then(|| "7".into()), Some(&d));
        assert_eq!(f("${venta|0} {a.0.n} {cpu}% {nada} {s|1}"), "$1.451 Blue 7% — 12,5".replace("1.451", &num(1450.5, Some(0))));
        assert_eq!(num(1234567.891, Some(2)), "1.234.567,89");
        assert_eq!(num(-3.0, None), "-3");
        assert_eq!(f("sin cierre {"), "sin cierre {");
    }
    #[test]
    fn direcciones() {
        for u in ["https://dolarapi.com/v1", "https://api.open-meteo.com/x?y=1"] { assert!(safe(u), "{u}") }
        for u in ["http://a.com", "https://192.168.0.1/x", "https://localhost/x", "https://a.com:8080/", "https://yo@a.com/", "https://router.local/", "file:///c:/", "https://[::1]/"] { assert!(!safe(u), "{u}") }
    }
    #[test]
    fn galeria_valida() {
        for s in gallery() { assert_eq!(parse(&serde_json::to_string(&s).unwrap()).unwrap(), s) }
        assert!(parse("no hay json").is_err());
        assert!(parse(r#"```json
{"titulo":"x","bloques":[{"tipo":"texto","valor":"hola"}]}
```"#).is_ok());
    }
    #[test]
    fn cuenta_regresiva() { assert!(left("2099-01-01").unwrap().0 > 20000 && left("nada").is_none() && left("2020-01-01").unwrap().0 < 0) }
}
