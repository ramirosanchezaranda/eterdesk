<div align="center">

<img src="res/logo.png" width="96" alt="eterDesk logo">

# eterDesk

**A new desktop for Windows, written in Rust.**
Dock, start screen, file explorer, widgets and control panel, sharing one design.

[See the page](https://eterdesk.vercel.app/en) · [Español](README.md)

![Desktop running eterDesk, with widgets and dock](docs/escritorio.png)

</div>

## What it does

![The dock magnifies icons on hover](docs/dock.gif)

- **Dock** that replaces the taskbar: open apps, alerts, sound, network and battery.
- **Start screen** with folders, search and full keyboard control.
- **Widgets** you drag from Start onto the desktop. You can also describe one to an AI model.
- **Ask your files:** counts, lists and measures folders by reading the disk, and uses local retrieval (RAG) with sources for what files say.
- **Its own notification banners** for your apps, drawn in eterDesk style. It also tells you when a program is waiting for administrator permission.
- **File explorer** with recycle bin, conflict handling and drag and drop.
- **Resources:** processes, startup apps, cleanup and an Eco mode for background apps.
- **Settings:** themes, colors, type and Windows tweaks, always backed up so they can be undone.

| Start | Widget made with AI |
|---|---|
| ![Start screen](docs/inicio.png) | ![Widget creation panel](docs/widget-ia.png) |

| Files | Settings |
|---|---|
| ![File explorer](docs/archivos.png) | ![Themes](docs/ajustes.png) |

The icons are drawn in code, with no image files:

![Icon set](docs/iconos.png)

## Technical decisions

| Problem | Approach |
|---|---|
| If the dock crashes, the user loses the taskbar | A guardian process waits on the dock and restores the Windows taskbar if it dies |
| AI widgets without running untrusted code | The model fills a JSON schema of known blocks. The app validates and draws it; generated code never runs |
| Desktop widgets that don't block icons | One window kept at the bottom and clipped to the widgets' shape, so clicks elsewhere pass through |
| Icons of every size and shape | Measure the real artwork, strip the frame or background Windows adds, and fit it to one plate |
| Glass without system blur | A mesh with shifted edge coordinates over a blurred copy of the wallpaper |
| Searching personal files | Local index, only in folders the user picks. BM25, plus vectors when Ollama has an embedding model |
| API keys | Encrypted with DPAPI, tied to the Windows user |

**Stack:** Rust · Win32 · GDI+ · egui/OpenGL · tiny-skia · WinRT · WinHTTP · NSIS

## Build

With Rust and MSYS2 (mingw-w64) on Windows:

```
rustup target add x86_64-pc-windows-gnu
cargo build --release
cargo test
makensis instalador.nsi     # creates dist/eterDesk-Setup.exe
```

## Status

Personal project in progress, version 0.5.2, for 64-bit Windows 10 and 11.

- Automated tests and screenshots were made on Wine. Screenshots use sample data, and the dock was composited with its own transparency, which Wine does not show.
- The executable is unsigned and Microsoft Defender flagged it as `Wacatac.C!ml`, an automated detection. No installer is published until that is cleared with Microsoft; build it from source.

## Credits

Concept, product direction and design: **Ramiro Sánchez Aranda** · [rasadesign.studio](https://rasadesign.studio) · [eterCore](https://etercore.vercel.app) · [LinkedIn](https://linkedin.com/in/ramirosanchezaranda)
Code developed together with Claude, by Anthropic.

Typefaces: Inter Tight (SIL OFL) and ZT Formom by Zelow Type. Licences are in `res/fonts`.
