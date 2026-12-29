#![windows_subsystem = "windows"]
mod ajustes;
mod apps;
mod centro;
mod disco;
mod escritorio;
mod host;
mod http;
mod ia;
mod rag;
mod files;
mod glass;
mod icons;
mod inicio;
mod ops;
mod recursos;
mod ui;
mod widgets;
mod win;

use eframe::egui;

enum App {
    Files(Box<files::Files>),
    Recursos(Box<recursos::Recursos>),
    Escritorio(Box<escritorio::Escritorio>),
    Centro(Box<centro::Centro>),
    Inicio(Box<inicio::Inicio>),
    Ajustes(Box<ajustes::Ajustes>),
}

/// Fecha de tema.json ya aplicada
struct Shell(App, Option<std::time::SystemTime>);

impl eframe::App for Shell {
    // Tab en el Inicio salta entre grupos; si le llega a egui, le da el foco a un control suelto
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        if let App::Inicio(i) = &mut self.0 {
            i.queue(raw);
            raw.events.retain(|e| match e {
                egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } => { i.tab(modifiers.shift); false }
                _ => true,
            });
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let App::Ajustes(a) = &mut self.0 { a.flush() }
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !matches!(self.0, App::Inicio(_) | App::Ajustes(_) | App::Escritorio(_)) { ui::follow(ctx, &mut self.1) }
        match &mut self.0 {
            App::Files(f) => f.show(ctx),
            App::Recursos(r) => r.show(ctx),
            App::Inicio(i) => return i.show(ctx),
            App::Escritorio(e) => return e.show(ctx),
            App::Centro(c) => return c.show(ctx),
            App::Ajustes(a) => a.show(ctx),
        }
        ui::resize_edges(ctx);
    }
}

fn main() {
    eterdesk::log_panics("eterdesk");
    let args: Vec<String> = std::env::args().skip(1).collect();
    // modo ayudante con permisos de administrador: --inicio-maquina <Run|Run32|StartupFolder> <0|1> <nombre>
    if let [a, kind, on, name @ ..] = &args[..] {
        if a == "--inicio-maquina" && matches!(kind.as_str(), "Run" | "Run32" | "StartupFolder") {
            let r = eterdesk::startup::set_enabled(true, kind, &name.join(" "), on == "1");
            std::process::exit(r.is_err() as i32);
        }
    }
    if args.first().is_some_and(|a| a == "--deshacer-windows") {
        std::process::exit(win::restore().is_err() as i32);
    }
    let rec = args.first().is_some_and(|a| a == "--recursos");
    let ini = args.first().is_some_and(|a| a == "--inicio");
    if ini {
        unsafe {
            use windows::Win32::{Foundation::*, System::Threading::CreateMutexW};
            let m = CreateMutexW(None, false, windows::core::w!("Local\\eterDesk.Inicio.unico"));
            if m.is_err() || GetLastError() == ERROR_ALREADY_EXISTS { return }
        }
    }
    let (esc, cen) = (args.first().is_some_and(|a| a == "--escritorio"), args.first().is_some_and(|a| a == "--centro"));
    if esc {
        unsafe {
            use windows::Win32::{Foundation::*, System::Threading::CreateMutexW};
            let m = CreateMutexW(None, false, windows::core::w!("Local\\eterDesk.Escritorio.unico"));
            if m.is_err() || GetLastError() == ERROR_ALREADY_EXISTS { return }
        }
    }
    let aju = args.first().is_some_and(|a| a == "--ajustes");
    let start = args.first().filter(|_| !rec && !ini && !aju && !esc && !cen).map(std::path::PathBuf::from).filter(|p| p.is_dir());
    let opts = eframe::NativeOptions {
        viewport: if ini { inicio::options() } else if esc { inicio::options().with_title("eterDesk Escritorio") } else if cen { centro::options(&args) } else { egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_inner_size(if aju { [900.0, 700.0] } else if rec { [820.0, 640.0] } else { [1060.0, 680.0] })
            .with_min_inner_size([760.0, 440.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../../../res/icon.png")).unwrap_or_default())
            .with_title(if aju { "Ajustes" } else if rec { "Recursos" } else { "Archivos" }) },
        centered: !ini && !esc && !cen,
        ..Default::default()
    };
    let r = eframe::run_native("eterDesk", opts, Box::new(move |cc| {
        ui::setup(cc);
        eterdesk::shell::com_init();
        Ok(Box::new(Shell(if ini {
            App::Inicio(Box::new(inicio::Inicio::new(cc)))
        } else if esc {
            App::Escritorio(Box::new(escritorio::Escritorio::new(cc)))
        } else if cen {
            App::Centro(Box::new(centro::Centro::new(&cc.egui_ctx, args.get(1).is_some_and(|a| a == "avisos"))))
        } else if aju {
            App::Ajustes(Box::new(ajustes::Ajustes::new(&cc.egui_ctx, args.get(1).is_some_and(|a| a == "ia"))))
        } else if rec {
            App::Recursos(Box::new(recursos::Recursos::new(&cc.egui_ctx)))
        } else {
            App::Files(Box::new(files::Files::new(&cc.egui_ctx, start)))
        }, None)))
    }));
    if let Err(e) = r {
        eterdesk::shell::message("eterDesk", &format!("No se pudo iniciar la parte gráfica (OpenGL).\nActualizá el controlador de video.\n\n{e}"), Default::default());
    }
}
