"""Genera index.html y en/index.html. Uso: python3 web/generar.py"""
import pathlib
R = pathlib.Path(__file__).parent
T = {
 "es": dict(lang="es", b="", other="/en", ol="English", title="eterDesk: un escritorio nuevo para Windows", desc="Dock, inicio, archivos, widgets y panel de control para Windows, en Rust.",
  h1="Un escritorio nuevo para Windows", sub="Dock, inicio, archivos, widgets y panel de control. Un solo diseño, escrito en Rust.", code="Ver el código",
  s=[("inicio","Todo a la vista en el Inicio","Apps en carpetas, búsqueda al escribir y widgets a un costado. Se maneja entero con el teclado.","inicio","Inicio de eterDesk"),
     ("widgets","Pedí un widget con tus palabras","Un modelo de IA lo arma y ves cómo queda antes de agregarlo. Después lo arrastrás al escritorio. El modelo solo completa una estructura que la app valida: nunca ejecuta código.","widget-ia","Panel para crear un widget"),
     ("archivos","Archivos sin vueltas","Explorador propio, con vista previa, papelera y aviso antes de reemplazar. También podés hacerle preguntas a tus carpetas: responde y dice de qué archivo salió.","archivos","Explorador de archivos"),
     ("ajustes","Tuyo hasta el último detalle","Temas, colores, tipografía e íconos. Lo que cambia en Windows guarda antes el valor original, para volver atrás.","ajustes","Ajustes de eterDesk")],
  ch="Sonido, red y avisos desde el dock", cp="Volumen general y por programa, salida de audio, red, Bluetooth y notificaciones, sin abrir la barra de Windows.",
  ih="24 íconos dibujados por código", ip="Se generan al vuelo y toman el color de acento del usuario. Los de las demás apps se adaptan a la misma forma.",
  th="Cómo está hecho", t=[("Si el dock falla, la barra vuelve","Un segundo proceso lo vigila y devuelve la barra de Windows si se cierra mal."),("Los widgets no tapan el escritorio","Una sola ventana, siempre al fondo y recortada con su forma. Fuera de ellos, los clics siguen de largo."),("El índice queda en tu PC","Solo cubre las carpetas que elegís. Con Ollama las respuestas también son locales; con una API externa se le envían los fragmentos que encontró."),("Vidrio propio","Refracción calculada sobre el fondo de pantalla, sin pedirle desenfoque al sistema.")],
  st="Proyecto personal en desarrollo, versión 0.5. El ejecutable todavía no está firmado y Microsoft Defender lo marca, así que por ahora se compila desde el código. Las capturas usan datos de ejemplo.",
  by="Idea, producto y diseño: Ramiro Sánchez Aranda. Código desarrollado junto a Claude.",
  nav=["Arriba","Inicio","Widgets","Archivos","Ajustes","Sonido y red","Íconos","Cómo está hecho"], menu="Secciones", ca="Panel de sonido y red", na="Notificaciones"),
 "en": dict(lang="en", b="", other="/", ol="Español", title="eterDesk: a new desktop for Windows", desc="Dock, start screen, files, widgets and control panel for Windows, in Rust.",
  h1="A new desktop for Windows", sub="Dock, start screen, files, widgets and control panel. One design, written in Rust.", code="View the code",
  s=[("inicio","Everything in sight on Start","Apps in folders, search as you type and widgets on the side. All of it works from the keyboard.","inicio","eterDesk start screen"),
     ("widgets","Ask for a widget in your own words","An AI model builds it and you preview it before adding it. Then drag it onto the desktop. The model only fills a structure the app validates: it never runs code.","widget-ia","Widget creation panel"),
     ("archivos","Files, made simple","A file explorer with previews, recycle bin and a warning before replacing. You can also ask your folders a question: it answers and names the source file.","archivos","File explorer"),
     ("ajustes","Yours down to the last detail","Themes, colors, type and icons. Any change to Windows saves the original value first, so you can go back.","ajustes","eterDesk settings")],
  ch="Sound, network and alerts from the dock", cp="Overall and per-app volume, audio output, network, Bluetooth and notifications, without opening the Windows taskbar.",
  ih="24 icons drawn in code", ip="Generated on the fly in the user's accent color. Icons from other apps are fitted to the same shape.",
  th="How it's built", t=[("If the dock fails, the taskbar returns","A second process watches it and restores the Windows taskbar after a crash."),("Widgets don't block the desktop","One window, kept at the bottom and clipped to their shape. Everywhere else, clicks pass through."),("The index stays on your PC","It covers only the folders you pick. With Ollama, answers are local too; with an external API, the matching fragments are sent to it."),("Its own glass","Refraction computed over the wallpaper, without asking the system for blur.")],
  st="Personal project in progress, version 0.5. The executable is not signed yet and Microsoft Defender flags it, so for now it is built from source. The interface is in Spanish and screenshots use sample data.",
  by="Concept, product and design: Ramiro Sánchez Aranda. Code developed together with Claude.",
  nav=["Top","Start","Widgets","Files","Settings","Sound and network","Icons","How it's built"], menu="Sections", ca="Sound and network panel", na="Notifications"),
}
GH = "https://github.com/ramirosanchezaranda/eterdesk"
SIZE = {"inicio": (1440, 900), "widget-ia": (1440, 900), "archivos": (1060, 670), "ajustes": (900, 680)}
ICONS = "inicio archivos recursos papelera ajustes notas calculadora terminal correo calendario fotos musica camara reloj pintura tienda grabadora recorte escudo video mapa clima ayuda papelerallena".split()
def page(d):
    secs = "".join(f'<section id="{i}"><div class="tx"><h2>{h}</h2><p>{p}</p></div><img class="{"win" if m in ("archivos","ajustes") else "scr"}" src="/img/{m}.webp" width="{SIZE[m][0]}" height="{SIZE[m][1]}" alt="{a}" loading="lazy"></section>' for i, h, p, m, a in d["s"])
    dock = "".join(f'<a href="#{i}" aria-label="{n}"><span>{n}</span><img src="/iconos/{k}.webp" width="160" height="160" alt=""></a>' for i, k, n in zip(["top", "inicio", "widgets", "archivos", "ajustes", "controles", "iconos", "tecnica"], ["reloj", "inicio", "calendario", "archivos", "ajustes", "musica", "pintura", "terminal"], d["nav"]))
    return f'''<!doctype html>
<html lang="{d["lang"]}">
<head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{d["title"]}</title><meta name="description" content="{d["desc"]}">
<meta property="og:title" content="{d["title"]}"><meta property="og:description" content="{d["desc"]}"><meta property="og:image" content="https://eterdesk.vercel.app/img/og.jpg"><meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="/img/logo.png"><link rel="preload" href="/ZTFormom.woff2" as="font" type="font/woff2" crossorigin>
<link rel="alternate" hreflang="es" href="https://eterdesk.vercel.app/"><link rel="alternate" hreflang="en" href="https://eterdesk.vercel.app/en">
<link rel="stylesheet" href="/estilo.css">
</head>
<body id="top">
<header class="hero">
<nav><b>eterDesk</b><a href="{d["other"]}" hreflang="{"en" if d["lang"]=="es" else "es"}">{d["ol"]}</a></nav>
<div class="t"><h1>{d["h1"]}</h1><p>{d["sub"]}</p><a class="btn" href="{GH}">{d["code"]}</a></div>
<div class="reloj" aria-hidden="true"><time id="h">11:13</time><small id="f"></small></div>
</header>
<main>
{secs}
<section id="controles"><div class="tx"><h2>{d["ch"]}</h2><p>{d["cp"]}</p></div><div class="par"><img class="win" src="/img/controles.webp" width="376" height="550" alt="{d["ca"]}" loading="lazy"><img class="win" src="/img/notificaciones.webp" width="376" height="550" alt="{d["na"]}" loading="lazy"></div></section>
<section id="iconos"><div class="tx"><h2>{d["ih"]}</h2><p>{d["ip"]}</p></div><div class="ics">{"".join(f'<img src="/iconos/{k}.webp" width="160" height="160" alt="" loading="lazy">' for k in ICONS)}</div></section>
<section id="tecnica"><div class="tx"><h2>{d["th"]}</h2></div><dl>{"".join(f"<div><dt>{a}</dt><dd>{b}</dd></div>" for a, b in d["t"])}</dl><p class="st">{d["st"]}</p></section>
</main>
<footer><p>{d["by"]}</p><p><a href="{GH}">GitHub</a><a href="https://rasadesign.studio">rasadesign.studio</a><a href="https://etercore.vercel.app">eterCore</a><a href="https://linkedin.com/in/ramirosanchezaranda">LinkedIn</a></p></footer>
<nav class="dock" aria-label="{d["menu"]}">{dock}</nav>
<script src="/dock.js" defer></script>
</body>
</html>
'''
(R / "index.html").write_text(page(T["es"])); (R / "en").mkdir(exist_ok=True); (R / "en/index.html").write_text(page(T["en"]))
