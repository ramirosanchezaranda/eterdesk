//! Tema, marco de ventana y piezas compartidas.
use eframe::egui::*;
use egui_phosphor::regular as ic;
use eterdesk::tema::{Rgb, Tema};

pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    pub card: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub accent: Color32,
    pub sel: Color32,
    pub dark: bool,
}

pub fn pal(ctx: &Context) -> Pal {
    pal_of(ctx.style().visuals.dark_mode)
}

fn pal_of(dark: bool) -> Pal {
    let c = Color32::from_rgb;
    let k = rgb(tema().second);
    if dark {
        let bg = c(24, 23, 23);
        Pal { bg, side: c(33, 32, 32), card: c(38, 37, 37), text: c(238, 238, 240), dim: c(158, 158, 165), line: c(56, 55, 54), hover: Color32::from_rgba_premultiplied(14, 14, 14, 14), accent: legible(k, c(38, 37, 37)), sel: bg.lerp_to_gamma(k, 0.36), dark }
    } else {
        let bg = c(251, 251, 248);
        Pal { bg, side: c(239, 240, 233), card: c(243, 243, 237), text: c(29, 29, 31), dim: c(105, 105, 112), line: c(221, 222, 213), hover: Color32::from_black_alpha(12), accent: legible(k, c(239, 240, 233)), sel: bg.lerp_to_gamma(k, 0.34), dark }
    }
}

static TEMA: std::sync::RwLock<Option<Tema>> = std::sync::RwLock::new(None);

pub fn tema() -> Tema {
    TEMA.read().unwrap().clone().unwrap_or_default()
}

pub fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn lum(c: Color32) -> f32 {
    let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// Negro o blanco, lo que mejor se lea encima de `c`.
pub fn on(c: Color32) -> Color32 {
    if lum(c) > 0.24 { Color32::from_rgb(24, 23, 23) } else { Color32::WHITE }
}

/// El color elegido, aclarado u oscurecido lo justo para leerse (contraste 4,5) sobre `bg`.
fn legible(c: Color32, bg: Color32) -> Color32 {
    let to = if lum(bg) > 0.4 { Color32::BLACK } else { Color32::WHITE };
    (0..=20).map(|i| c.lerp_to_gamma(to, i as f32 / 20.0)).find(|x| {
        let (a, b) = (lum(*x), lum(bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5
    }).unwrap_or(to)
}

/// Relee tema.json y lo aplica en vivo.
pub fn apply(ctx: &Context, t: Tema) {
    fonts(ctx, t.title_font);
    *TEMA.write().unwrap() = Some(t.clone());
    style(ctx);
    ctx.set_theme(match t.mode { 1 => ThemePreference::Light, 2 => ThemePreference::Dark, _ => ThemePreference::System });
}

/// Llamar en cada cuadro: si Ajustes cambió el tema, se actualiza solo.
pub fn follow(ctx: &Context, last: &mut Option<std::time::SystemTime>) {
    let m = std::fs::metadata(eterdesk::config::dir().join("tema.json")).and_then(|m| m.modified()).ok();
    if m != *last {
        *last = m;
        apply(ctx, Tema::load());
    }
}

pub fn setup(cc: &eframe::CreationContext) {
    apply(&cc.egui_ctx, Tema::load());
    round_corners(cc);
}

fn fonts(ctx: &Context, title: u8) {
    use eterdesk::font;
    let mut f = FontDefinitions::default();
    // Segoe UI queda de respaldo para los alfabetos que Inter Tight no trae
    let segoe = std::fs::read(std::env::var("WINDIR").unwrap_or("C:\\Windows".into()) + "\\Fonts\\segoeui.ttf").ok();
    if let Some(b) = segoe {
        f.font_data.insert("segoe".into(), std::sync::Arc::new(FontData::from_owned(b)));
        f.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    egui_phosphor::add_to_fonts(&mut f, egui_phosphor::Variant::Regular);
    let base = f.families[&FontFamily::Proportional].clone();
    let (t, c) = if title == 1 { (font::FORMOM, font::FORMOM) } else { (font::REGULAR, font::LIGHT) };
    for (name, data) in [("", font::REGULAR), ("medium", font::MEDIUM), ("bold", font::SEMIBOLD), ("title", t), ("clock", c), ("inter", font::REGULAR), ("formom", font::FORMOM)] {
        let key = format!("eter {name}");
        let mut d = FontData::from_static(data);
        // ZT Formom dibuja más chico a igual cuerpo
        if std::ptr::eq(data, font::FORMOM) { d = d.tweak(FontTweak { scale: 1.14, y_offset_factor: 0.02, ..Default::default() }) }
        f.font_data.insert(key.clone(), std::sync::Arc::new(d));
        let fam = if name.is_empty() { FontFamily::Proportional } else { FontFamily::Name(name.into()) };
        f.families.insert(fam, [vec![key], base.clone()].concat());
    }
    ctx.set_fonts(f);
}

fn style(ctx: &Context) {
    for th in [Theme::Dark, Theme::Light] {
        let p = pal_of(th == Theme::Dark);
        ctx.style_mut_of(th, |s| {
            use TextStyle::*;
            s.text_styles = [(Small, 11.5), (Body, 13.5), (Button, 13.5), (Heading, 19.0)].into_iter().map(|(t, z)| (t, FontId::proportional(z))).collect();
            s.text_styles.insert(Monospace, FontId::monospace(12.5));
            s.spacing.item_spacing = vec2(6.0, 4.0);
            s.spacing.button_padding = vec2(10.0, 5.0);
            s.spacing.scroll = style::ScrollStyle::floating();
            s.interaction.selectable_labels = false;
            s.animation_time = if tema().anim { 0.09 } else { 0.0 };
            let v = &mut s.visuals;
            v.window_corner_radius = 12.into();
            v.menu_corner_radius = 9.into();
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
                w.corner_radius = 7.into();
                w.expansion = 0.0;
            }
            v.panel_fill = p.bg;
            v.window_fill = p.card;
            v.window_stroke = Stroke::new(1.0_f32, p.line);
            v.extreme_bg_color = if p.dark { Color32::from_rgb(24, 24, 26) } else { Color32::WHITE };
            v.override_text_color = Some(p.text);
            v.selection.bg_fill = p.sel;
            v.selection.stroke = Stroke::new(1.0_f32, p.accent);
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
            v.widgets.inactive.weak_bg_fill = p.hover;
            v.widgets.inactive.bg_fill = p.hover;
            v.widgets.hovered.weak_bg_fill = if p.dark { Color32::from_rgba_premultiplied(26, 26, 26, 26) } else { Color32::from_black_alpha(20) };
            v.widgets.hovered.bg_stroke = Stroke::NONE;
            v.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.accent);
        });
    }
}


fn round_corners(cc: &eframe::CreationContext) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{Foundation::HWND, Graphics::Dwm::*};
    if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
        let v = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(HWND(h.hwnd.get() as _), DWMWA_WINDOW_CORNER_PREFERENCE, &v as *const _ as _, 4);
        }
    }
}

pub fn bold(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(FontId::new(size, FontFamily::Name("bold".into())))
}

pub fn icon_btn(ui: &mut Ui, icon: &str, tip: &str, on: bool, enabled: bool) -> Response {
    let p = pal(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    if on || (enabled && resp.hovered()) {
        ui.painter().rect_filled(r, 7, p.hover);
    }
    let c = if !enabled { p.dim.gamma_multiply(0.45) } else if on { p.accent } else { p.text };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), c);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tip));
    resp.on_hover_text(tip)
}

/// Avance de una transición que empezó en `t`: 0 al principio, 1 al final. Con rebote pasa un 4 % y vuelve.
pub fn curva(t: std::time::Instant, demora: f32, dura: f32) -> f32 {
    let th = tema();
    if !th.anim { return 1.0 }
    let x = (t.elapsed().as_secs_f32() - demora) / dura;
    if x <= 0.0 { 0.0 } else if x >= 1.0 { 1.0 } else if th.elastica { 1.0 - (-7.0 * x).exp() * (6.0 * x).cos() } else { 1.0 - (1.0 - x).powi(4) }
}

/// Agranda una capa entera alrededor de un punto.
pub fn escalar(ctx: &Context, capa: LayerId, centro: Pos2, k: f32) {
    ctx.set_transform_layer(capa, emath::TSTransform::new(centro.to_vec2() * (1.0 - k), k));
}

/// Al cambiar `clave`, el contenido entra con un deslizamiento corto. Devuelve (corrimiento 1..0, opacidad).
pub fn entrada(ui: &Ui, id: &str, clave: u64) -> (f32, f32) {
    let id = Id::new(id);
    let now = std::time::Instant::now();
    let (k, t) = ui.data_mut(|d| { let v: &mut (u64, std::time::Instant) = d.get_temp_mut_or_insert_with(id, || (clave, now)); if v.0 != clave { *v = (clave, now) } *v });
    let _ = k;
    let v = curva(t, 0.0, 0.32);
    if t.elapsed().as_secs_f32() < 0.34 { ui.ctx().request_repaint() }
    (1.0 - v, (t.elapsed().as_secs_f32() / 0.16).min(1.0))
}

/// Ancho que ocupan los botones de ventana arriba a la derecha.
pub const CTRL_W: f32 = 78.0;

/// Minimizar, maximizar y cerrar, en ese orden y arriba a la derecha.
pub fn controls(ui: &mut Ui, win: Rect) {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let focused = ctx.input(|i| i.focused);
    let maxi = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let area = Rect::from_min_size(pos2(win.right() - 78.0, win.top() + 8.0), vec2(66.0, 30.0));
    let over = ui.rect_contains_pointer(area);
    let set = [
        ("Minimizar", Color32::from_rgb(243, 183, 49), ic::MINUS, ViewportCommand::Minimized(true)),
        (if maxi { "Restaurar" } else { "Maximizar" }, Color32::from_rgb(48, 191, 92), if maxi { ic::CORNERS_IN } else { ic::CORNERS_OUT }, ViewportCommand::Maximized(!maxi)),
        ("Cerrar", Color32::from_rgb(240, 90, 82), ic::X, ViewportCommand::Close),
    ];
    for (k, (name, col, glyph, cmd)) in set.into_iter().enumerate() {
        let c = area.left_center() + vec2(11.0 + k as f32 * 22.0, 0.0);
        let r = ui.interact(Rect::from_center_size(c, vec2(22.0, 30.0)), Id::new(("ctrl", k)), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
        ui.painter().circle_filled(c, 7.0, if focused || over { col } else { p.line });
        if over { ui.painter().text(c, Align2::CENTER_CENTER, glyph, FontId::proportional(10.0), Color32::from_black_alpha(170)); }
        if r.on_hover_text(name).clicked() { ctx.send_viewport_cmd(cmd) }
    }
}

/// Zona para mover la ventana (llamar antes de dibujar los botones que van encima).
pub fn drag_zone(ui: &mut Ui, rect: Rect) {
    let r = ui.interact(rect, ui.id().with("drag-window"), Sense::click_and_drag());
    if r.double_clicked() {
        let m = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!m));
    } else if r.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Redimensionar desde los bordes (la ventana no tiene marco de Windows).
pub fn resize_edges(ctx: &Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let r = ctx.screen_rect();
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let b = 5.0;
    let (l, ri, t, bo) = (p.x < r.left() + b, p.x > r.right() - b, p.y < r.top() + b, p.y > r.bottom() - b);
    use viewport::ResizeDirection as D;
    let d = match (l, ri, t, bo) {
        (true, _, true, _) => D::NorthWest,
        (_, true, true, _) => D::NorthEast,
        (true, _, _, true) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        (true, ..) => D::West,
        (_, true, ..) => D::East,
        (_, _, true, _) => D::North,
        (_, _, _, true) => D::South,
        _ => return,
    };
    ctx.set_cursor_icon(match d {
        D::North | D::South => CursorIcon::ResizeVertical,
        D::East | D::West => CursorIcon::ResizeHorizontal,
        D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) && !ctx.is_using_pointer() {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
    }
}

pub fn size(b: u64) -> String {
    let mut v = b as f64;
    for u in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1000.0 || u == "TB" {
            return if u == "B" || v >= 100.0 { format!("{v:.0} {u}") } else { format!("{v:.1} {u}").replace('.', ",") };
        }
        v /= 1024.0;
    }
    unreachable!()
}

pub fn bar(ui: &mut Ui, frac: f32, w: f32, col: Color32) {
    let p = pal(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(w, 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3, p.line);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(w * frac.clamp(0.0, 1.0), 6.0)), 3, col);
}

pub fn elide(ui: &Ui, s: &str, font: FontId, color: Color32, width: f32, rows: usize, center: bool) -> std::sync::Arc<Galley> {
    let mut j = text::LayoutJob::simple(s.to_owned(), font, color, width);
    j.wrap.max_rows = rows;
    j.wrap.break_anywhere = rows == 1 || !s.contains(' ');
    if center {
        j.halign = Align::Center;
    }
    ui.fonts(|f| f.layout_job(j))
}

pub fn toggle(ui: &mut Ui, r: Rect, on: &mut bool, label: &str) -> bool {
    let p = pal(ui.ctx());
    let resp = ui.interact(r, ui.id().with(label), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, label));
    let c = resp.clicked();
    if c { *on ^= true }
    let t = ui.ctx().animate_bool(resp.id, *on);
    ui.painter().rect_filled(r, 10, p.line.lerp_to_gamma(Color32::from_rgb(48, 180, 96), t));
    ui.painter().circle_filled(pos2(lerp(r.left() + 10.0..=r.right() - 10.0, t), r.center().y), 8.0, Color32::WHITE);
    if resp.has_focus() { ui.painter().rect_stroke(r.expand(3.0), 12, Stroke::new(2.0_f32, p.accent), StrokeKind::Middle); }
    c
}
