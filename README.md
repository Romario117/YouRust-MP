# YouRust MP

Reproductor de música nativo de escritorio para **Windows 10/11** escrito **100% en Rust** con interfaz **Material Design 3 (Material You)**, compatible con **YouTube Music** sin navegador web y sin dependencias externas (`yt-dlp`, `ffmpeg` ni Electron).

<img width="1281" height="848" alt="image" src="https://github.com/user-attachments/assets/503716e9-2fb1-4878-86b2-b15cae8c7d3c" />


> **¿Solo quieres instalarlo y escuchar música?**  
> 👉 **[Descargar la última versión para Windows (`yourust-mp.exe` / `.zip`) desde Releases](../../releases/latest)**  
> *(No uses el botón verde «Code → Download ZIP», ese descarga el código fuente).*

---

## Características principales

- **Interfaz Material Design 3 (Material You):**
  - **Color dinámico:** extrae el color dominante de la carátula en reproducción y adapta suavemente toda la paleta tonal.
  - **Modo Oscuro / Claro** intercambiables al instante e iconos oficiales **Google Material Symbols Rounded** embebidos en el binario.
  - **Barra de reproducción flotante** con 4 estilos reactivos al audio real en vivo (**Onda Expressive**, **Barras de ecualizador**, **Cristal líquido y reflejos** y **Clásica**).
- **Audio nativo de alta estabilidad:**
  - Reproducción directa sobre **Windows WASAPI** (`rodio` + `Symphonia`) con precarga por bloques, *seek* instantáneo, cola virtualizada, *Shuffle*, repetición y control de volumen con rueda del ratón.
- **Letras sincronizadas + Karaoke estilo Apple Music (Beta):**
  - Letras sincronizadas en tiempo real desde **LRCLIB** (clic en cualquier verso para saltar) con respaldo automático en las letras nativas de YouTube Music.
  - Modo opcional **Letras Karaoke (Beta)** con barrido progresivo palabra por palabra, elevación suave, efecto de profundidad, scroll elástico, puntos en pausas instrumentales y soporte **Enhanced LRC** (`<mm:ss.xx>`).
- **Tu biblioteca personal de YouTube Music (1 clic):**
  - Conexión automática desde Chrome o Edge con la mini-extensión local incluida (`browser-extension/`) para cargar **todos** tus *Me gusta* (1,000+ canciones paginadas), *Playlists*, *Álbumes guardados* e *Historial*.
- **Modo Offline completo:**
  - Guarda canciones individuales, álbumes o playlists completas (`.m4a`, carátula HD y letra sincronizada) para reproducir sin internet.
- **Discord Rich Presence nativo:**
  - Muestra **«Escuchando YouTube Music»** en tu perfil de Discord con carátula HD, título, artista, barra de progreso en vivo y botón para abrir la canción.

---

## Manual de uso rápido

### 1. Descargar y abrir (para cualquier usuario)
1. Entra a la pestaña **[Releases](../../releases/latest)** a la derecha del repositorio y descarga `yourust-mp.exe` (o el `.zip` portable y descomprímelo).
2. Haz doble clic en `yourust-mp.exe`.
3. **Aviso de Windows SmartScreen (solo la primera vez):** como es un programa independiente sin firma comercial de pago, Windows puede mostrar la ventana azul *«Windows protegió su PC»*. Pulsa **«Más información» → «Ejecutar de todas formas»**.
4. ¡Listo! Ya puedes buscar canciones o explorar tendencias sin iniciar sesión.

### 2. Conectar tu biblioteca de YouTube Music (en 1 clic)
Para ver tus **Me gusta**, **Playlists**, **Álbumes guardados** e **Historial**:
1. En la app, abre **Ajustes** (icono de engrane abajo a la izquierda).
2. *(Solo la primera vez)* Pulsa **«Abrir carpeta extensión»**.
3. Abre `chrome://extensions` o `edge://extensions` en tu navegador, activa **Modo de desarrollador** (arriba a la derecha), pulsa **«Cargar descomprimida»** y selecciona la carpeta `browser-extension`.
   - *Consejo:* si entras a *Detalles* de la extensión y activas **Permitir en incógnito**, podrás iniciar sesión en una ventana de incógnito y cerrarla después para que Google no rote las cookies.
4. En la app pulsa **«Conectar con extensión (1 clic)»**.
5. En tu navegador (con sesión iniciada en `music.youtube.com`), haz clic en el icono **YouRust MP** → **«Conectar sesión en 1 clic»**. La app validará tu cuenta y cargará toda tu biblioteca automáticamente.

*(También existe un **Método manual** desplegable en Ajustes para pegar el encabezado `Cookie:` o cargar un archivo `cookies.txt`).*

### 3. Escuchar música sin internet (Modo Offline)
- **Canción individual:** pulsa el icono de **descarga** (`↓`) en cualquier canción (Explorar, Búsqueda, Biblioteca, Cola o en la pantalla *En reproducción*). Verás un anillo de progreso circular hasta quedar marcada con el pin **Offline**.
- **Álbum o playlist completa:** abre el álbum o playlist y pulsa **«Descargar álbum offline»** / **«Descargar offline»**.
- **Reproducir sin conexión:** entra a **Biblioteca → Offline**. Si abres la app sin internet y tienes canciones descargadas, se abrirá esa pestaña automáticamente; tanto las portadas HD como los colores dinámicos y las letras sincronizadas funcionan sin Wi-Fi.
- **Eliminar una descarga:** haz clic de nuevo en el icono **Offline** de esa canción.

### 4. Personalizar la experiencia (Ajustes)
- **Estilo de la línea de tiempo:** elige entre *Onda Expressive*, *Barras de ecualizador*, *Cristal líquido* o *Clásica* con vista previa animada en vivo.
- **Letras Karaoke (Beta):** activa la animación palabra por palabra estilo Apple Music en **Funciones experimentales**.
- **Discord Rich Presence:** activa o desactiva tu estado en vivo con un clic (solo requiere tener Discord de escritorio abierto).
- **Tema y color dinámico:** usa los iconos de paleta y sol/luna al pie de la barra izquierda.
- **Versión y licencias:** pulsa **`v0.1.2 · Acerca de y Licencias`** arriba a la derecha en Ajustes.

### 5. Atajos de teclado

| Atajo | Acción |
| --- | --- |
| `Espacio` | Reproducir / Pausar |
| `←` / `→` | Retroceder / Avanzar 5 segundos |
| `Ctrl + ←` / `Ctrl + →` | Canción anterior / Siguiente |
| `↑` / `↓` | Subir / Bajar volumen |
| `M` | Silenciar / Activar sonido |
| `Ctrl + F` | Enfocar barra de búsqueda |
| `Esc` | Cerrar diálogos abiertos |

---

## Cómo se hizo (Decisiones técnicas)

El objetivo del proyecto fue construir un reproductor **rápido, autocontenido y ligero** sin envolver un navegador Chromium/Electron ni invocar procesos externos:

1. **100% Rust nativo (Edition 2024) + `egui/eframe`:**
   - La interfaz se dibuja directamente por GPU con `eframe 0.38`, combinando un motor de temas tonal **Material You** (extracción HSL del color dominante de la carátula con transiciones interpoladas) y las fuentes estáticas **Google Material Symbols Rounded** (*Outlined* y *Filled*, subconjunto de apenas ~27 KB embebido con `include_bytes!`).
   - Las listas largas (1,000+ canciones) usan **virtualización (`ScrollArea::show_rows`)** con carga perezosa (*lazy*) de portadas y caché limitada a 300 texturas para mantener el consumo de RAM bajo y 60 FPS constantes.
2. **Streaming directo de YouTube Music sin `yt-dlp` ni `ffmpeg`:**
   - Los servidores de `googlevideo.com` rechazan descargas HTTP sin rango (`403 Forbidden`) y limitan algunos clientes anónimos (`IOS`/`ANDROID`) a 1 MB.
   - La solución fue resolver los flujos mediante el cliente InnerTube **`VISIONOS`** (con `visitorData` obtenido de `/sw.js_data`), verificar lectura al inicio y al 75% del archivo, y alimentar a `rodio` + `Symphonia` mediante un `ChunkedHttpSource` propio (`Read + Seek`) que descarga bloques de **256 KB** usando `Range: bytes=start-end` con precarga secuencial en segundo plano y *seek* instantáneo bajo demanda.
3. **Visualizador reactivo al audio real (sin coste de CPU):**
   - `AnalyzerSource` envuelve el `rodio::Source` decodificado (tanto online como archivos offline) e intercepta las muestras PCM `f32` con un filtro paso bajo de 1 polo para separar graves, agudos, RMS y un anillo de 32 bandas de energía, animando a 60 FPS la onda, las barras de ecualizador y la malla GPU de cristal líquido.
4. **TLS nativo de Windows (`native-tls` / Schannel):**
   - Se evitó `rustls`/`aws-lc-sys` para compilar de forma 100% limpia en Windows con MSVC sin requerir CMake, NASM ni Clang.
5. **Discord Rich Presence sin librerías externas:**
   - Implementación directa del protocolo binario IPC de Discord sobre **Windows Named Pipes** (`\\.\pipe\discord-ipc-0..9`) con cabeceras Little-Endian `[opcode: u32][len: u32][json]`, actividad `type: 2` (*Listening*), carátula por URL HTTPS, barra de progreso sincronizada y reconexión automática.
6. **Puente local seguro para la extensión de navegador:**
   - En lugar de leer bases de datos cifradas de Chrome/Edge (bloqueadas por *App-Bound Encryption* y propensas a falsos positivos de antivirus), la app abre un servidor temporal solo en `127.0.0.1:41937..41941` únicamente cuando el usuario lo solicita, exige origen de extensión (`chrome-extension://` / `moz-extension://`) + cabecera personalizada `X-YTM-Bridge: 1`, valida las cookies en vivo y cierra el puerto de inmediato.
   - Los archivos de la extensión también van embebidos en el `.exe` para que el binario siga siendo portable incluso movido fuera del repositorio.

---

## Cómo está por dentro (Arquitectura)

### Diagrama de arquitectura

```mermaid
flowchart LR
    UI["UI Material Design 3\nsrc/ui/* (eframe/egui)"]
    RT["Tokio Runtime\n(tareas asíncronas)"]
    YTM["YtmService\nsrc/ytm.rs (InnerTube / rustypipe)"]
    LYR["Motor de Letras\nsrc/lyrics.rs (LRCLIB + YTM)"]
    OFF["Almacén Offline\nsrc/offline.rs (m4a + cover + json)"]
    AUD["Motor de Audio WASAPI\nsrc/audio.rs (ChunkedHttp + Analyzer + rodio)"]
    DSC["Discord IPC\nsrc/discord.rs (Named Pipe)"]
    BRG["Puente Local 127.0.0.1\nsrc/bridge.rs"]
    EXT["Extensión Chrome/Edge\nbrowser-extension/"]

    UI -->|"comandos / eventos mpsc"| RT
    RT --> YTM
    RT --> LYR
    RT --> OFF
    YTM -->|"flujo AAC/MP4"| AUD
    OFF -->|"archivo local"| AUD
    AUD -->|"snapshot + 32 bandas PCM"| UI
    UI -->|"estado reproducción"| DSC
    EXT -->|"POST /cookies"| BRG
    BRG -->|"valida sesión"| YTM
```

### Estructura de archivos del proyecto

| Ruta | Responsabilidad |
| --- | --- |
| [`src/main.rs`](src/main.rs) | Punto de entrada GUI en Windows (`windows_subsystem = "windows"`), runtime Tokio e icono procedural de ventana. |
| [`src/models.rs`](src/models.rs) | Modelos de dominio (`Track`, `AlbumDetail`, `PlaylistDetail`, `LyricsData`, `TimelineStyle`) y persistencia `AppPersistence`. |
| [`src/ytm.rs`](src/ytm.rs) | Cliente YouTube Music InnerTube (`rustypipe` + `VISIONOS`), paginación progresiva completa (5,000+ pistas), cookies y escalado de portadas a 800×800 px. |
| [`src/audio.rs`](src/audio.rs) | `ChunkedHttpSource` (HTTP `Range`), reproducción de archivos locales, `AnalyzerSource` (análisis PCM en vivo) e hilo dedicado WASAPI (`rodio`). |
| [`src/offline.rs`](src/offline.rs) | Gestor de descargas offline (`.m4a` por rangos + carátula HD + letras), índice autocurativo y apertura de carpeta local. |
| [`src/lyrics.rs`](src/lyrics.rs) | Limpieza de títulos de YouTube, parser LRC estándar y Enhanced LRC por palabra, consulta a LRCLIB y respaldo nativo de YTM. |
| [`src/discord.rs`](src/discord.rs) | Cliente nativo Discord IPC por Named Pipes con actividad *Listening* y timestamps Unix. |
| [`src/bridge.rs`](src/bridge.rs) | Servidor HTTP temporal en `127.0.0.1` con validación CORS de extensión y extracción embebida de `browser-extension/`. |
| [`src/theme.rs`](src/theme.rs) | Paletas tonales Material Design 3 (oscuro/claro), extracción de color dominante de carátulas y registro de fuentes Windows + Material Symbols. |
| [`src/icons.rs`](src/icons.rs) | Renderizador centrado ópticamente de los 34 glifos oficiales Google Material Symbols Rounded. |
| [`src/ui/mod.rs`](src/ui/mod.rs) | Estado principal `YtmApp`, barra superior, riel lateral, barra inferior flotante, atajos y orquestación de eventos/descargas. |
| [`src/ui/widgets.rs`](src/ui/widgets.rs) | Widgets Material 3 reutilizables, los 4 estilos de línea de tiempo (incl. malla GPU *Cristal líquido*) y filas de canción con anillo de descarga. |
| [`src/ui/now_playing.rs`](src/ui/now_playing.rs) | Vista principal *En reproducción* (carátula HD con halo ambiental, metadatos, calidad de audio, controles y letra lado a lado). |
| [`src/ui/lyrics_panel.rs`](src/ui/lyrics_panel.rs) | Lienzo de letras clásicas, motor **Karaoke Beta** (recorte subpíxel por palabra, elevación, profundidad y scroll elástico) y panel lateral de cola. |
| [`src/ui/explore.rs`](src/ui/explore.rs) | Vistas de Explorar, Búsqueda, Detalle de Álbum, Biblioteca (incl. pestaña **Offline**), Detalle de Playlist y Cola virtualizada. |
| [`src/ui/settings.rs`](src/ui/settings.rs) | Pantalla *Cuenta y Conexiones*, selector de estilos de línea de tiempo, interruptor Karaoke Beta y diálogo modal *Acerca de y Licencias*. |
| [`assets/fonts/`](assets/fonts/) | Fuentes estáticas oficiales `MaterialSymbolsRounded-Regular.ttf` y `MaterialSymbolsRounded-Filled.ttf`. |
| [`browser-extension/`](browser-extension/) | Extensión Manifest V3 para Chrome y Edge (`manifest.json`, `popup.*` e iconos). |

### Dónde se guardan los datos locales (Windows)
Todos los datos del usuario viven aislados en su propio equipo (nunca dentro del `.exe`):
```text
%LOCALAPPDATA%\ytmusic-material\
├── library.json              # Favoritos locales, recientes, tema, volumen, estilo de línea de tiempo y opción Karaoke Beta
├── rustypipe_cache.json      # Sesión/cookies de YouTube Music guardadas localmente
├── offline\
│   ├── offline_index.json    # Índice de pistas guardadas sin conexión
│   └── <track_id>\           # audio.m4a + cover.bin + lyrics.json
└── browser-extension\        # Extracción automática de respaldo si ejecutas el .exe standalone
```

---

## Compilar desde código fuente

Requisitos en Windows:
- **Rust** (`rustup` con toolchain `x86_64-pc-windows-msvc`).
- **Visual Studio Build Tools (C++ / Windows SDK)** para el enlazador `link.exe`.

```powershell
# Ejecutar pruebas unitarias (15 tests: puente HTTP, Discord, letras LRC/Enhanced, offline, persistencia e iconos)
cargo test

# Compilar ejecutable optimizado (sin ventana de consola)
cargo build --release

# Ejecutar
.\target\release\yourust-mp.exe
```

---

## Licencias y avisos

Este proyecto utiliza bibliotecas de código abierto (detalladas también dentro de la app en **Ajustes → Acerca de y Licencias**), incluyendo:
- **rustypipe** (`GPL-3.0`), **Symphonia** (`MPL-2.0`), **Google Material Symbols Rounded** (`Apache-2.0`), **eframe / egui**, **rodio**, **reqwest**, **tokio**, **image**, **serde**, **rquickjs**, **directories**, **rand**, **anyhow**, **urlencoding** (`MIT` / `Apache-2.0`) y **LRCLIB** (`MIT`).

*Aviso:* YouTube Music y Discord son marcas registradas de Google LLC y Discord Inc. Esta aplicación es un proyecto independiente sin afiliación oficial.
