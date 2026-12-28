use std::{env, fs, path::Path, process::Command};

// Ícono, versión y manifest de cada exe, con el windres de mingw.
fn main() {
    println!("cargo:rerun-if-changed=res");
    let out = env::var("OUT_DIR").unwrap();
    for (bin, desc) in [("dock", "eterDesk Dock"), ("eterdesk", "eterDesk Archivos")] {
        let rc = format!(
            "#pragma code_page(65001)\n1 ICON \"res/eterdesk.ico\"\n1 24 \"res/app.manifest\"\n1 VERSIONINFO\nFILEVERSION 0,5,0,0\nPRODUCTVERSION 0,5,0,0\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"0c0a04b0\"\nBEGIN\nVALUE \"FileDescription\", \"{desc}\"\nVALUE \"ProductName\", \"eterDesk\"\nVALUE \"CompanyName\", \"eterCore\"\nVALUE \"FileVersion\", \"0.5.0\"\nVALUE \"ProductVersion\", \"0.5.0\"\nEND\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x0c0a, 1200\nEND\nEND\n"
        );
        let (src, obj) = (Path::new(&out).join(format!("{bin}.rc")), Path::new(&out).join(format!("{bin}.o")));
        fs::write(&src, rc).unwrap();
        let windres = env::var("WINDRES").unwrap_or("x86_64-w64-mingw32-windres".into());
        assert!(Command::new(windres).arg(&src).arg("-O").arg("coff").arg("-o").arg(&obj).status().expect("windres").success());
        println!("cargo:rustc-link-arg-bin={bin}={}", obj.display());
    }
}
