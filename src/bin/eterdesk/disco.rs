//! Preguntas sobre el disco: cuántos archivos hay, cuáles son los más nuevos, cuánto pesan, dónde están.
//! El modelo solo traduce la pregunta a un pedido; los números y los nombres salen siempre de leer la carpeta.
use crate::apps::fold;
use crate::ia::{self, IaCfg};
use crate::rag::{Answer, Hit};
use crate::{ops, ui};
use serde::Deserialize;
use serde_json::{json, Value};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Pedido {
    /// contar, listar, tamano, buscar, espacio, contenido, ayuda
    pub accion: String,
    pub carpeta: String,
    pub nombre: String,
    pub tipo: String,
    /// nuevos, viejos, grandes, chicos, nombre
    pub orden: String,
    pub dias: u32,
    pub subcarpetas: bool,
    pub cantidad: usize,
}

const TIPOS: &[(&str, &str, &str, &[&str])] = &[
    ("imagen", "imagen", "imágenes", &["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "svg", "tif", "tiff", "ico", "avif", "raw"]),
    ("video", "video", "videos", &["mp4", "mkv", "avi", "mov", "webm", "wmv", "m4v", "flv", "mpg", "mpeg"]),
    ("audio", "audio", "audios", &["mp3", "wav", "flac", "ogg", "m4a", "aac", "wma", "opus", "mid"]),
    ("pdf", "PDF", "PDF", &["pdf"]),
    ("documento", "documento", "documentos", &["doc", "docx", "odt", "rtf", "txt", "md", "pdf", "ppt", "pptx"]),
    ("planilla", "planilla", "planillas", &["xls", "xlsx", "csv", "ods"]),
    ("comprimido", "comprimido", "comprimidos", &["zip", "rar", "7z", "tar", "gz", "iso"]),
    ("instalador", "instalador", "instaladores", &["exe", "msi", "msix", "appx", "appxbundle", "msixbundle"]),
    ("codigo", "archivo de código", "archivos de código", &["rs", "js", "ts", "tsx", "jsx", "py", "html", "css", "json", "java", "kt", "go", "c", "cpp", "h", "php", "sql", "sh"]),
];

/// Lo que el usuario puede llamar de otra forma. `fold` ya sacó acentos y mayúsculas.
const PALABRAS: &[(&str, &[&str])] = &[
    ("imagen", &["foto", "fotos", "imagen", "imagenes", "captura", "capturas"]),
    ("video", &["video", "videos", "pelicula", "peliculas"]),
    ("audio", &["audio", "audios", "cancion", "canciones", "mp3"]),
    ("pdf", &["pdf", "pdfs"]),
    ("documento", &["documento", "word"]),
    ("planilla", &["planilla", "planillas", "excel", "excels"]),
    ("comprimido", &["zip", "zips", "rar", "comprimido", "comprimidos"]),
    ("instalador", &["instalador", "instaladores", "exe", "exes", "ejecutable", "ejecutables"]),
    ("carpeta", &["carpeta", "carpetas"]),
];
const CARPETAS: &[(&str, &[&str])] = &[
    ("descargas", &["descargas", "descarga", "downloads", "download"]),
    ("documentos", &["documentos", "documents"]),
    ("escritorio", &["escritorio", "desktop"]),
    ("imagenes", &["pictures"]),
    ("videos", &[]),
    ("musica", &["musica", "music"]),
    ("disco", &["disco", "c"]),
];

fn conocida(n: &str) -> Option<PathBuf> {
    match n {
        "descargas" | "descarga" | "downloads" | "download" => dirs::download_dir(),
        "documentos" | "mis documentos" | "documents" => dirs::document_dir(),
        "escritorio" | "desktop" => dirs::desktop_dir(),
        "imagenes" | "mis imagenes" | "fotos" | "pictures" => dirs::picture_dir(),
        "videos" | "mis videos" => dirs::video_dir(),
        "musica" | "mi musica" | "music" => dirs::audio_dir(),
        "usuario" | "mi usuario" | "carpeta personal" | "home" => dirs::home_dir(),
        "disco" | "disco c" | "disco c:" | "el disco" | "c" | "c:" | "c:\\" | "c:/" => Some("C:\\".into()),
        _ => None,
    }
}

fn bajo(p: &Path) -> String { p.to_string_lossy().to_lowercase().replace('/', "\\").trim_end_matches('\\').to_string() }
/// `p` está adentro de alguna de las carpetas permitidas
pub fn permitida(p: &Path, raices: &[PathBuf]) -> bool {
    let x = bajo(p);
    !p.components().any(|c| c == Component::ParentDir) && raices.iter().any(|r| { let r = bajo(r); !r.is_empty() && (x == r || x.starts_with(&format!("{r}\\"))) })
}

/// Ocultos y de sistema quedan afuera, igual que en el Explorador; los enlaces no se siguen.
struct Ent { p: PathBuf, nombre: String, dir: bool, peso: u64, cuando: u64 }
fn leer(d: &Path) -> std::io::Result<Vec<Ent>> {
    Ok(std::fs::read_dir(d)?.flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        (m.file_attributes() & 6 == 0 && !m.is_symlink()).then(|| Ent { p: e.path(), nombre: e.file_name().to_string_lossy().into_owned(), dir: m.is_dir(), peso: if m.is_dir() { 0 } else { m.file_size() }, cuando: m.creation_time().max(m.last_write_time()) })
    }).collect())
}

/// Recorre todo lo de adentro. false = se cortó por tiempo.
fn recorrer(d: &Path, hasta: Instant, mut f: impl FnMut(Ent)) -> bool {
    let mut st = vec![d.to_path_buf()];
    while let Some(d) = st.pop() {
        if Instant::now() > hasta { return false }
        for e in leer(&d).unwrap_or_default() { if e.dir { st.push(e.p.clone()) } f(e) }
    }
    true
}

/// La carpeta que nombró el usuario: conocida, una ruta, o una con ese nombre dentro de lo permitido.
fn ubicar(n: &str, raices: &[PathBuf]) -> Result<PathBuf, String> {
    let limpio = n.trim().trim_matches(['"', '\'', '.']).trim();
    let f = fold(limpio);
    let f = ["la carpeta de ", "carpeta de ", "la carpeta ", "carpeta ", "mis ", "mi "].iter().find_map(|x| f.strip_prefix(x)).unwrap_or(&f);
    let casa = dirs::home_dir().filter(|h| permitida(h, raices));
    let p = if f.is_empty() { casa.clone().or_else(|| raices.first().cloned()) }
        else if let Some(p) = conocida(f) { Some(p) }
        else if limpio.get(1..2) == Some(":") { Some(PathBuf::from(limpio)) }
        else { None };
    if let Some(p) = p {
        if !permitida(&p, raices) { return Err(format!("No tengo permiso para mirar {}. Agregala en Ajustes > IA y archivos.", p.display())) }
        return if p.is_dir() { Ok(p) } else { Err(format!("No encuentro la carpeta {}.", p.display())) };
    }
    // primero lo del usuario; de más cerca a más lejos
    let fin = Instant::now() + Duration::from_secs(4);
    for r in casa.iter().chain(raices) {
        let mut nivel = vec![r.clone()];
        for _ in 0..5 {
            let mut sig = vec![];
            for d in &nivel {
                if Instant::now() > fin { break }
                for e in leer(d).unwrap_or_default() {
                    if !e.dir { continue }
                    if fold(&e.nombre) == *f { return Ok(e.p) }
                    if !e.nombre.starts_with('.') && !["node_modules", "Windows"].contains(&e.nombre.as_str()) { sig.push(e.p) }
                }
            }
            nivel = sig;
        }
    }
    Err(format!("No encontré una carpeta que se llame «{limpio}»."))
}

fn miles(n: usize) -> String {
    let s = n.to_string();
    s.chars().enumerate().flat_map(|(i, c)| ((i > 0 && (s.len() - i) % 3 == 0).then_some('.')).into_iter().chain([c])).collect()
}
fn cuantos(n: usize, uno: &str, varios: &str) -> String { format!("{} {}", miles(n), if n == 1 { uno } else { varios }) }
fn ext(n: &str) -> String { Path::new(n).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }

struct Filtro { dir: bool, exts: Option<Vec<String>>, uno: String, varios: String, palabras: Vec<String>, desde: u64, hoy: Option<String> }
impl Filtro {
    fn new(p: &Pedido) -> Filtro {
        let t = fold(p.tipo.trim().trim_start_matches(['.', '*']));
        let (mut dir, mut exts, mut uno, mut varios) = (false, None, "archivo".to_string(), "archivos".to_string());
        if ["carpeta", "carpetas"].contains(&t.as_str()) { dir = true; uno = "carpeta".into(); varios = "carpetas".into() }
        else if let Some(x) = TIPOS.iter().find(|x| t == x.0 || t == fold(x.2)) { exts = Some(x.3.iter().map(|s| s.to_string()).collect()); uno = x.1.into(); varios = x.2.into() }
        else if !t.is_empty() && !["archivo", "archivos", "todo", "todos", "cualquiera"].contains(&t.as_str()) && t.chars().all(|c| c.is_ascii_alphanumeric()) { uno = format!("archivo .{t}"); varios = format!("archivos .{t}"); exts = Some(vec![t]) }
        let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) + 11_644_473_600;
        Filtro {
            dir, exts, uno, varios,
            palabras: fold(&p.nombre).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect(),
            desde: if p.dias > 1 { ahora.saturating_sub(p.dias as u64 * 86_400) * 10_000_000 } else { 0 },
            hoy: (p.dias == 1).then(|| ops::date(ahora * 10_000_000)[..10].to_string()),
        }
    }
    fn simple(&self) -> bool { !self.dir && self.exts.is_none() && self.palabras.is_empty() && self.desde == 0 && self.hoy.is_none() }
    fn va(&self, e: &Ent) -> bool {
        e.dir == self.dir && self.exts.as_ref().is_none_or(|x| x.contains(&ext(&e.nombre))) && e.cuando >= self.desde
            && self.hoy.as_ref().is_none_or(|h| ops::date(e.cuando).starts_with(h.as_str()))
            && { let n = fold(&e.nombre); self.palabras.iter().all(|w| n.contains(w.as_str())) }
    }
    fn detalle(&self, dias: u32) -> String {
        let a = if self.palabras.is_empty() { String::new() } else { format!(" con «{}» en el nombre", self.palabras.join(" ")) };
        a + &match dias { 0 => String::new(), 1 => " de hoy".into(), d => format!(" de los últimos {d} días") }
    }
}

fn hit(e: &Ent) -> Hit {
    let d = e.p.parent().map(corta).unwrap_or_default();
    Hit { path: e.p.clone(), text: if e.dir { format!("Carpeta · {} · {d}", ops::date(e.cuando)) } else { format!("{} · {} · {d}", ui::size(e.peso), ops::date(e.cuando)) } }
}
fn corta(p: &Path) -> String { dirs::home_dir().and_then(|h| p.strip_prefix(h).ok().filter(|r| !r.as_os_str().is_empty()).map(|r| r.display().to_string())).unwrap_or_else(|| p.display().to_string()) }
fn nombre(p: &Path) -> String {
    for (n, t) in [("descargas", "Descargas"), ("documentos", "Documentos"), ("escritorio", "el Escritorio"), ("imagenes", "Imágenes"), ("videos", "Videos"), ("musica", "Música"), ("usuario", "tu carpeta de usuario"), ("disco", "el disco C:")] {
        if conocida(n).is_some_and(|c| bajo(&c) == bajo(p)) { return t.into() }
    }
    corta(p)
}
fn ordenar(v: &mut [Ent], o: &str) {
    match o { "viejos" => v.sort_by_key(|e| e.cuando), "grandes" => v.sort_by_key(|e| std::cmp::Reverse(e.peso)), "chicos" => v.sort_by_key(|e| e.peso), "nombre" => v.sort_by_key(|e| fold(&e.nombre)), _ => v.sort_by_key(|e| std::cmp::Reverse(e.cuando)) }
}

/// None = no es una pregunta sobre el disco (o no hubo suerte por nombre): sigue la búsqueda por contenido.
pub fn hacer(p: &Pedido, raices: &[PathBuf]) -> Option<Answer> {
    let dice = |t: String, hits: Vec<Hit>| Some(Answer { text: Some(t), hits });
    if p.accion == "ayuda" { return dice("Puedo contar, listar y buscar tus archivos («¿cuántos PDF hay en Descargas?», «los 5 más pesados de Videos», «¿cuánto ocupa Documentos?») y también responder por lo que dicen adentro («¿cuándo vence el contrato?»).".into(), vec![]) }
    if !["contar", "listar", "tamano", "tamaño", "buscar", "espacio"].contains(&p.accion.as_str()) { return None }
    if p.accion == "espacio" {
        let t: Vec<String> = ops::drives().iter().map(|d| format!("{} {} libres de {}.", d.root.display().to_string().trim_end_matches('\\'), ui::size(d.free), ui::size(d.total))).collect();
        return dice(t.join("\n"), vec![]);
    }
    if raices.is_empty() { return dice("Todavía no me diste acceso a ninguna carpeta. Se eligen en Ajustes > IA y archivos.".into(), vec![]) }
    let d = match ubicar(&p.carpeta, raices) { Ok(d) => d, Err(e) => return dice(e, vec![]) };
    let donde = nombre(&d);
    let fin = Instant::now() + Duration::from_secs(15);
    let f = Filtro::new(p);
    let arriba = match leer(&d) { Ok(v) => v, Err(e) => return dice(format!("Windows no me dejó abrir {donde}: {e}"), vec![]) };
    let ella = |t: String| Hit { path: d.clone(), text: t };
    let corte = "\nEs parcial: hay tanto adentro que corté a los 15 segundos.";
    // sin carpeta nombrada, la pregunta es por todo
    let hondo = p.subcarpetas || p.carpeta.trim().is_empty() || p.accion == "buscar";
    match p.accion.as_str() {
        "contar" => {
            let n = arriba.iter().filter(|e| f.va(e)).count();
            let (mut total, mut peso, mut tipos) = (0, 0, vec![0usize; TIPOS.len()]);
            let todo = recorrer(&d, fin, |e| if f.va(&e) { total += 1; peso += e.peso });
            let det = f.detalle(p.dias);
            let mut t = if hondo { format!("En {donde} hay {}{det}, contando las subcarpetas.", cuantos(total, &f.uno, &f.varios)) }
                else if f.simple() { format!("En {donde} hay {} y {}.", cuantos(n, "archivo", "archivos"), cuantos(arriba.iter().filter(|e| e.dir).count(), "carpeta", "carpetas")) }
                else { format!("En {donde} hay {}{det}.", cuantos(n, &f.uno, &f.varios)) };
            if !hondo && total > n { t += &format!("\nSi sumo lo que está dentro de las carpetas, son {}.", miles(total)) }
            if f.simple() && !hondo && n > 0 {
                for e in arriba.iter().filter(|e| !e.dir) { let x = ext(&e.nombre); if let Some(i) = TIPOS.iter().position(|t| t.3.contains(&x.as_str())) { tipos[i] += 1 } }
                let mut v: Vec<(usize, usize)> = tipos.into_iter().enumerate().filter(|x| x.1 > 0).collect();
                v.sort_by_key(|x| std::cmp::Reverse(x.1));
                if v.len() > 1 { t += &format!("\nLos que más hay: {}.", v.iter().take(4).map(|(i, n)| cuantos(*n, TIPOS[*i].1, TIPOS[*i].2)).collect::<Vec<_>>().join(", ")) }
            }
            if !todo { t += corte }
            let mut v: Vec<Ent> = if f.simple() { vec![] } else { arriba.into_iter().filter(|e| f.va(e)).collect() };
            ordenar(&mut v, &p.orden);
            let mut h = vec![ella(if f.dir { "Abrir la carpeta".into() } else { format!("Abrir la carpeta · {}", ui::size(peso)) })];
            h.extend(v.iter().take(5).map(hit));
            dice(t, h)
        }
        "tamano" | "tamaño" => {
            let (mut n, mut peso, mut v) = (0, 0, vec![]);
            let todo = recorrer(&d, fin, |e| if !e.dir && (f.dir || f.va(&e)) { n += 1; peso += e.peso; if e.peso > 1 << 20 { v.push(e) } });
            ordenar(&mut v, "grandes");
            let mut h = vec![ella("Abrir la carpeta".into())];
            h.extend(v.iter().take(5).map(hit));
            dice(format!("{} {} con {} adentro.{}{}", if f.simple() { mayus(&donde) + " ocupa" } else { format!("Los {}{} de {donde} ocupan", f.varios, f.detalle(p.dias)) }, ui::size(peso), cuantos(n, "archivo", "archivos"), if h.len() > 1 { "\nAbajo están los más pesados." } else { "" }, if todo { "" } else { corte }), h)
        }
        _ => {
            if p.accion == "buscar" && f.palabras.is_empty() { return None }
            let (mut v, mut todo) = (vec![], true);
            if hondo { todo = recorrer(&d, fin, |e| if f.va(&e) { v.push(e) }) }
            else { v = arriba.into_iter().filter(|e| f.va(e) || (f.simple() && e.dir && p.orden.is_empty())).collect() }
            let n = v.len();
            if n == 0 {
                // puede ser algo que está escrito adentro de un archivo
                if p.accion == "buscar" && p.carpeta.trim().is_empty() { return None }
                return dice(format!("No hay {}{} en {donde}.{}", f.varios, f.detalle(p.dias), if todo { "" } else { corte }), vec![ella("Abrir la carpeta".into())]);
            }
            ordenar(&mut v, &p.orden);
            let c = if p.cantidad == 0 { 10 } else { p.cantidad.min(30) };
            let cual = match p.orden.as_str() { "viejos" => "más viejos", "grandes" => "más pesados", "chicos" => "más livianos", "nombre" => "primeros por nombre", _ => "más nuevos" };
            let que = if f.simple() && p.orden.is_empty() && !hondo { cuantos(n, "elemento", "elementos") } else { cuantos(n, &f.uno, &f.varios) };
            let mut t = format!("En {donde} encontré {que}{}.", f.detalle(p.dias));
            if n > c { t += &format!(" Acá van los {c} {cual}:") }
            if !todo { t += corte }
            dice(t, v.iter().take(c).map(hit).collect())
        }
    }
}
fn mayus(s: &str) -> String { let mut c = s.chars(); c.next().map(|a| a.to_uppercase().chain(c).collect()).unwrap_or_default() }

/// Las preguntas más comunes, sin modelo. true = se entendió todo; false = quedaron palabras sueltas (en `nombre`).
pub fn entender(q: &str) -> Option<(Pedido, bool)> {
    let f = fold(q);
    // el punto separa oraciones, pero ".zip" y "notas.txt" tienen que sobrevivir como palabras
    let w: Vec<&str> = f.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let hay = |l: &[&str]| w.iter().any(|x| l.contains(x));
    let en = |l: &[&str]| l.iter().any(|x| f.contains(x));
    let archivo = hay(&["archivo", "archivos", "cosas", "elementos", "items"]);
    let tipo = PALABRAS.iter().find(|(t, l)| hay(l) && *t != "carpeta").map(|x| x.0);
    let mut p = Pedido { carpeta: CARPETAS.iter().find(|(_, l)| hay(l)).map(|x| x.0.to_string()).unwrap_or_default(), ..Default::default() };
    if p.carpeta.is_empty() { for c in ["imagenes", "videos", "fotos"] { if f.contains(&format!("en {c}")) || f.contains(&format!("en mis {c}")) || f.contains(&format!("carpeta {c}")) || f.contains(&format!("carpeta de {c}")) { p.carpeta = c.into() } } }
    let propia = ["imagenes", "videos", "fotos"].contains(&p.carpeta.as_str());
    // "cuántas carpetas" cuenta carpetas; "la carpeta descargas" solo la nombra
    let carpetas = hay(&["carpetas"]);
    p.tipo = if propia && !en(&[&format!("cuantos {}", p.carpeta), &format!("cuantas {}", p.carpeta)]) && w.iter().filter(|x| PALABRAS[..2].iter().any(|y| y.1.contains(x))).count() < 2 { "" } else if let Some(t) = tipo { t } else if carpetas && !archivo { "carpeta" } else { "" }.into();
    p.orden = if hay(&["pesado", "pesados", "pesada", "pesadas", "grande", "grandes"]) { "grandes" } else if hay(&["viejo", "viejos", "vieja", "viejas", "antiguo", "antiguos"]) { "viejos" } else if hay(&["ultimo", "ultimos", "ultima", "ultimas", "reciente", "recientes", "nuevo", "nuevos", "nuevas"]) { "nuevos" } else { "" }.into();
    p.dias = if hay(&["hoy"]) { 1 } else if hay(&["semana"]) { 7 } else if hay(&["mes"]) { 30 } else { 0 };
    p.subcarpetas = hay(&["subcarpetas", "adentro"]);
    p.cantidad = w.iter().find_map(|x| x.parse().ok()).unwrap_or(0);
    let objeto = archivo || !p.tipo.is_empty() || !p.carpeta.is_empty();
    p.accion = if en(&["espacio libre", "espacio disponible", "espacio queda", "espacio me queda", "espacio tengo", "espacio hay"]) { "espacio" }
        else if hay(&["pesa", "pesan", "ocupa", "ocupan"]) && objeto { "tamano" }
        else if hay(&["cuantos", "cuantas", "cantidad"]) && objeto { "contar" }
        else if objeto && (en(&["que hay", "que tengo", "que archivos"]) || !p.orden.is_empty() || hay(&["lista", "listame", "listar", "mostrame", "mostra", "decime", "cuales"])) { "listar" }
        else if (archivo || carpetas || hay(&["carpeta"])) && hay(&["busca", "buscame", "buscar", "encontra", "encontrar", "donde"]) { "buscar" }
        else { return None }.into();
    const SOBRA: &[&str] = &["me", "que", "hay", "en", "la", "el", "los", "las", "de", "del", "mi", "mis", "un", "una", "tengo", "decime", "decir", "podes", "puedes", "podrias", "cuantos", "cuantas", "cantidad", "cuanto", "cuales", "cual", "son", "es", "esta", "estan", "este", "y", "a", "al", "por", "favor", "hola", "lista", "listame", "listar", "mostrame", "mostra", "mas", "archivo", "archivos", "cosas", "elementos", "items", "dentro", "adentro", "subcarpetas", "pesa", "pesan", "ocupa", "ocupan", "espacio", "libre", "disponible", "queda", "hoy", "semana", "mes", "ultimo", "ultimos", "ultima", "ultimas", "reciente", "recientes", "nuevo", "nuevos", "nuevas", "viejo", "viejos", "vieja", "viejas", "antiguo", "antiguos", "pesado", "pesados", "pesada", "pesadas", "grande", "grandes", "busca", "buscame", "buscar", "encontra", "encontrar", "donde", "total", "guardados", "guardadas", "actualmente", "ahora", "pc", "compu", "computadora", "quiero", "saber", "con", "incluyendo", "contando", "carpeta", "carpetas", "todo", "todos", "todas", "tiene", "tienen", "digas", "diga"];
    let suelto: Vec<&str> = w.into_iter().filter(|x| !SOBRA.contains(x) && x.parse::<u32>().is_err() && *x != p.carpeta && !PALABRAS.iter().any(|y| y.1.contains(x) && y.0 == p.tipo) && !CARPETAS.iter().any(|y| y.0 == p.carpeta && y.1.contains(x))).collect();
    p.nombre = suelto.join(" ");
    let claro = suelto.is_empty() && p.accion != "buscar";
    Some((p, claro))
}

const SYS: &str = r#"Traducís la pregunta de un usuario sobre su PC con Windows a un pedido en JSON. No respondas la pregunta.
accion:
- contar: cuántos archivos o carpetas hay.
- listar: qué hay, cuáles son los últimos, los más pesados, etc.
- tamano: cuánto pesa u ocupa una carpeta.
- buscar: dónde está un archivo o carpeta, por su nombre.
- espacio: espacio libre del disco.
- contenido: todo lo que haya que leer adentro de los archivos (un dato, una fecha, un resumen, un tema). Ante la duda, contenido.
- ayuda: saludos o qué podés hacer.
carpeta: descargas, documentos, escritorio, imagenes, videos, musica, disco, o el nombre o ruta que dijo. Vacío si no nombró ninguna.
nombre: palabras que tiene que tener el nombre del archivo. Vacío si no pidió ninguna.
tipo: archivo, carpeta, imagen, video, audio, pdf, documento, planilla, comprimido, instalador, codigo, o una extensión sin punto. Vacío si no aclaró.
orden: nuevos, viejos, grandes, chicos, nombre, o vacío.
dias: 1 si dijo hoy, 7 esta semana, 30 este mes; 0 si no dijo.
subcarpetas: true solo si pidió incluir lo de adentro de las carpetas.
cantidad: cuántos resultados pidió; 0 si no dijo."#;

fn esquema() -> Value {
    let t = json!({"type": "string"});
    json!({"type": "object", "additionalProperties": false, "required": ["accion", "carpeta", "nombre", "tipo", "orden", "dias", "subcarpetas", "cantidad"], "properties": {
        "accion": {"type": "string", "enum": ["contar", "listar", "tamano", "buscar", "espacio", "contenido", "ayuda"]},
        "carpeta": t, "nombre": t, "tipo": t, "orden": {"type": "string", "enum": ["", "nuevos", "viejos", "grandes", "chicos", "nombre"]},
        "dias": {"type": "integer"}, "subcarpetas": {"type": "boolean"}, "cantidad": {"type": "integer"}}})
}

fn planear(c: &IaCfg, q: &str) -> Result<Pedido, String> {
    let t = ia::chat(c, SYS, q, Some(&esquema()))?;
    let j = t.find('{').zip(t.rfind('}')).filter(|(a, b)| a < b).map(|(a, b)| &t[a..=b]).ok_or("sin JSON")?;
    serde_json::from_str(j).map_err(|e| e.to_string())
}

pub fn responder(c: &IaCfg, q: &str) -> Option<Answer> {
    let regla = entender(q);
    if let Some((p, true)) = &regla { return hacer(p, &c.folders) }
    if c.on() {
        // si el modelo falla acá, abajo se intenta por contenido y ahí se muestra el error
        if let Ok(p) = planear(c, q) { return hacer(&p, &c.folders) }
    }
    // sin modelo, lo que sobró es el nombre de una carpeta o parte del de un archivo
    let (mut p, _) = regla?;
    if p.carpeta.is_empty() && p.accion != "buscar" && ubicar(&p.nombre, &c.folders).is_ok() { p.carpeta = std::mem::take(&mut p.nombre) }
    hacer(&p, &c.folders)
}

#[cfg(test)]
mod t {
    use super::*;
    fn r(q: &str) -> (String, String, String, bool) { let (p, c) = entender(q).unwrap_or_default(); (p.accion, p.carpeta, p.tipo, c) }
    fn e(a: &str, b: &str, c: &str, d: bool) -> (String, String, String, bool) { (a.into(), b.into(), c.into(), d) }
    #[test]
    fn entiende() {
        assert_eq!(r("decime cuantos archivos hay en descargas"), e("contar", "descargas", "", true));
        assert_eq!(r("¿Cuántos archivos tengo en la carpeta Descargas?"), e("contar", "descargas", "", true));
        assert_eq!(r("cuántos pdf hay en documentos"), e("contar", "documentos", "pdf", true));
        assert_eq!(r("cuántas carpetas hay en el escritorio"), e("contar", "escritorio", "carpeta", true));
        assert_eq!(r("cuántas fotos hay en imágenes"), e("contar", "imagenes", "imagen", true));
        assert_eq!(r("cuántos archivos hay en imágenes"), e("contar", "imagenes", "", true));
        assert_eq!(r("los 5 archivos más pesados de descargas"), e("listar", "descargas", "", true));
        assert_eq!(r("cuánto ocupa documentos"), e("tamano", "documentos", "", true));
        assert_eq!(r("cuánto espacio libre me queda en el disco"), e("espacio", "disco", "", true));
        assert_eq!(r("cuántos archivos de eterCore hay en descargas").3, false);
        for q in ["¿cuándo vence el alquiler?", "cuántas cuotas pagué del auto", "resumime el contrato"] { assert!(entender(q).is_none(), "{q}") }
    }
    #[test]
    fn permisos() {
        let r = [PathBuf::from("C:\\Users\\ana\\Documents")];
        assert!(permitida(Path::new("c:\\users\\ANA\\documents\\x"), &r) && permitida(Path::new("C:\\Users\\ana\\Documents"), &r));
        assert!(!permitida(Path::new("C:\\Users\\ana\\Documents2"), &r) && !permitida(Path::new("C:\\Users\\ana\\Documents\\..\\Desktop"), &r));
        assert!(permitida(Path::new("C:\\Users"), &["C:\\".into()]));
    }
    #[test]
    fn cuenta_de_verdad() {
        let d = std::env::temp_dir().join("eterdesk-disco");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Facturas/2026")).unwrap();
        for n in ["a.pdf", "b.PDF", "foto.jpg", "Facturas/c.pdf", "Facturas/2026/d.pdf"] { std::fs::write(d.join(n), "hola").unwrap() }
        let rs = [d.clone()];
        let go = |p: Pedido| hacer(&p, &rs).unwrap();
        let c = d.display().to_string();
        let a = go(Pedido { accion: "contar".into(), carpeta: c.clone(), ..Default::default() });
        let t = a.text.unwrap();
        assert!(t.contains("3 archivos y 1 carpeta.") && t.contains("son 5"), "{t}");
        let t = go(Pedido { accion: "contar".into(), carpeta: c.clone(), tipo: "pdf".into(), ..Default::default() }).text.unwrap();
        assert!(t.contains("2 PDF") && t.contains("son 4"), "{t}");
        let t = go(Pedido { accion: "contar".into(), carpeta: "facturas".into(), subcarpetas: true, ..Default::default() }).text.unwrap();
        assert!(t.contains("2 archivos"), "{t}");
        assert_eq!(go(Pedido { accion: "listar".into(), carpeta: c.clone(), dias: 1, ..Default::default() }).hits.len(), 3);
        assert_eq!(go(Pedido { accion: "buscar".into(), carpeta: c.clone(), nombre: "foto".into(), ..Default::default() }).hits.len(), 1);
        assert!(go(Pedido { accion: "contar".into(), carpeta: "C:\\windows".into(), ..Default::default() }).text.unwrap().contains("permiso"));
        assert_eq!(miles(1234567), "1.234.567");
        let _ = std::fs::remove_dir_all(&d);
    }
}
