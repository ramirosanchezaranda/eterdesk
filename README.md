<div align="center">

<img src="res/logo.png" width="96" alt="Logo de eterDesk">

# eterDesk

**Un escritorio nuevo para Windows, escrito en Rust.**
Dock, inicio, explorador de archivos, widgets y panel de control, con un solo diseño.

[Ver la página](https://eterdesk.vercel.app) · [English](README.en.md)

![Escritorio con eterDesk: widgets y dock](docs/escritorio.png)

</div>

## Qué hace

![El dock agranda los íconos al pasar el mouse](docs/dock.gif)

- **Dock** que reemplaza la barra de tareas: apps abiertas, avisos, sonido, red y batería.
- **Inicio** a pantalla completa, con carpetas, búsqueda y manejo por teclado.
- **Widgets** que se arrastran del Inicio al escritorio. También se pueden pedir con palabras a un modelo de IA.
- **Preguntas a tus archivos:** cuenta, lista y mide carpetas leyendo el disco («¿cuántos PDF hay en Descargas?»), y para lo que dicen adentro usa búsqueda local (RAG) citando de qué archivo salió.
- **Notificaciones propias:** los carteles de las apps se dibujan con el estilo de eterDesk. También avisa cuando un programa espera permiso de administrador.
- **Explorador de archivos** propio, con papelera, conflictos y arrastre.
- **Recursos:** procesos, programas de inicio, limpieza y modo Eco para las apps en segundo plano.
- **Ajustes:** temas, colores, tipografía y cambios sobre Windows, siempre con copia para deshacer.

| Inicio | Widget creado con IA |
|---|---|
| ![Inicio](docs/inicio.png) | ![Panel para crear un widget](docs/widget-ia.png) |

| Archivos | Ajustes |
|---|---|
| ![Explorador de archivos](docs/archivos.png) | ![Temas](docs/ajustes.png) |

| Sonido y red | Notificaciones |
|---|---|
| ![Panel de sonido y red](docs/controles.png) | ![Notificaciones](docs/notificaciones.png) |

Los íconos están dibujados por código, sin archivos de imagen:

![Íconos propios](docs/iconos.png)

## Decisiones técnicas

| Problema | Cómo se resolvió |
|---|---|
| Si el dock se cierra mal, el usuario se queda sin barra de tareas | Un proceso guardián espera al dock y devuelve la barra de Windows si muere |
| Widgets con IA sin ejecutar código ajeno | El modelo completa un esquema JSON con bloques conocidos. La app lo valida y lo dibuja; nunca corre código generado |
| Widgets en el escritorio sin tapar los íconos | Una sola ventana, siempre al fondo, recortada con la forma de los widgets: fuera de ellos los clics siguen de largo |
| Íconos de tamaños y formas distintas | Se mide el dibujo real, se le saca el marco o el fondo que agrega Windows y se lo lleva a una misma placa |
| Efecto vidrio sin pedirle desenfoque al sistema | Malla con coordenadas desplazadas en los bordes sobre una copia desenfocada del fondo |
| Buscar en archivos personales | Índice local, solo en las carpetas elegidas. BM25, más vectores si hay un modelo de embeddings en Ollama |
| Claves de API | Cifradas con DPAPI, atadas al usuario de Windows |

**Tecnologías:** Rust · Win32 · GDI+ · egui/OpenGL · tiny-skia · WinRT · WinHTTP · NSIS

## Compilar

Con Rust y MSYS2 (mingw-w64) en Windows:

```
rustup target add x86_64-pc-windows-gnu
cargo build --release
cargo test
makensis instalador.nsi     # genera dist/eterDesk-Setup.exe
```

Si `windres` no aparece: `set WINDRES=windres`.

## Estado

Proyecto personal en desarrollo, versión 0.5.2, para Windows 10 y 11 de 64 bits.

- Las pruebas automáticas y las capturas se hicieron en Wine. Las capturas usan datos de ejemplo y el dock se compuso con su propia transparencia, que Wine no muestra.
- El ejecutable no está firmado y Microsoft Defender lo marcó como `Wacatac.C!ml`, una detección automática. Hasta aclararlo con Microsoft no se publica un instalador: hay que compilarlo desde el código.

## Estructura

```
src/bin/dock.rs             dock, lista de ventanas y guardián
src/bin/eterdesk/           inicio, archivos, recursos, ajustes, widgets, IA
src/icono.rs, dibujo.rs     adaptación de íconos e íconos propios
src/sonido.rs, red.rs, avisos.rs
web/                        página de presentación
```

## Autoría

Idea, dirección de producto y diseño: **Ramiro Sánchez Aranda** · [rasadesign.studio](https://rasadesign.studio) · [eterCore](https://etercore.vercel.app) · [LinkedIn](https://linkedin.com/in/ramirosanchezaranda)
Código desarrollado junto a Claude, de Anthropic.

Tipografías: Inter Tight (SIL OFL) y ZT Formom, de Zelow Type. Sus licencias están en `res/fonts`.
