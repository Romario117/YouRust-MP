use crate::models::AppPersistence;
use crate::ytm::YtmService;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::{Duration, Instant};
use tokio::runtime::Handle as TokioHandle;

pub const BRIDGE_PORTS: [u16; 5] = [41937, 41938, 41939, 41940, 41941];
pub const BRIDGE_TIMEOUT_SECS: u64 = 300;
const MAX_REQUEST_BYTES: usize = 128 * 1024;

// Embedded fallback copies of the browser extension so standalone executables can still extract it.
const EXT_MANIFEST: &str = include_str!("../browser-extension/manifest.json");
const EXT_POPUP_HTML: &str = include_str!("../browser-extension/popup.html");
const EXT_POPUP_CSS: &str = include_str!("../browser-extension/popup.css");
const EXT_POPUP_JS: &str = include_str!("../browser-extension/popup.js");
const EXT_ICON_16: &[u8] = include_bytes!("../browser-extension/icons/icon16.png");
const EXT_ICON_48: &[u8] = include_bytes!("../browser-extension/icons/icon48.png");
const EXT_ICON_128: &[u8] = include_bytes!("../browser-extension/icons/icon128.png");

#[derive(Debug, Clone)]
pub enum BridgeEvent {
    Validating,
    Connected,
    ValidationError(String),
    Stopped(Option<String>),
}

#[derive(Debug, Deserialize)]
struct CookiePayload {
    cookie: String,
    #[serde(default)]
    #[allow(dead_code)]
    source: String,
}

/// On-demand localhost-only (`127.0.0.1`) HTTP bridge for 1-click browser extension cookie sync.
/// Stays completely closed unless explicitly started by the user, and shuts down automatically
/// as soon as valid cookies arrive or the 5-minute window expires.
pub struct CookieBridge {
    active: Arc<AtomicBool>,
    port: Arc<AtomicU16>,
    started_at: Option<Instant>,
}

impl CookieBridge {
    pub fn new() -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            port: Arc::new(AtomicU16::new(0)),
            started_at: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn port(&self) -> Option<u16> {
        if !self.is_active() {
            return None;
        }
        let p = self.port.load(Ordering::Relaxed);
        if p == 0 { None } else { Some(p) }
    }

    pub fn remaining_secs(&self) -> u64 {
        if !self.is_active() {
            return 0;
        }
        let elapsed = self
            .started_at
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(BRIDGE_TIMEOUT_SECS);
        BRIDGE_TIMEOUT_SECS.saturating_sub(elapsed)
    }

    pub fn stop(&mut self) {
        self.active.store(false, Ordering::SeqCst);
        self.port.store(0, Ordering::SeqCst);
        self.started_at = None;
    }

    pub fn start<F>(
        &mut self,
        ytm: YtmService,
        rt: TokioHandle,
        on_event: F,
    ) -> Result<u16, String>
    where
        F: Fn(BridgeEvent) + Send + Sync + 'static,
    {
        self.stop();

        let (listener, bound_port) = bind_first_available_port()?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("No se pudo configurar el socket local: {e}"))?;

        let active = Arc::new(AtomicBool::new(true));
        let port = Arc::new(AtomicU16::new(bound_port));
        self.active = active.clone();
        self.port = port.clone();
        self.started_at = Some(Instant::now());

        let on_event = Arc::new(on_event);

        std::thread::Builder::new()
            .name("ytm-cookie-bridge".to_string())
            .spawn(move || {
                let start = Instant::now();
                let mut timed_out = false;

                while active.load(Ordering::SeqCst) {
                    if start.elapsed() >= Duration::from_secs(BRIDGE_TIMEOUT_SECS) {
                        timed_out = true;
                        break;
                    }

                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            let connected =
                                handle_connection(stream, bound_port, &ytm, &rt, &on_event);
                            if connected {
                                active.store(false, Ordering::SeqCst);
                                port.store(0, Ordering::SeqCst);
                                return;
                            }
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(45));
                        }
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(80));
                        }
                    }
                }

                active.store(false, Ordering::SeqCst);
                port.store(0, Ordering::SeqCst);
                if timed_out {
                    on_event(BridgeEvent::Stopped(Some(
                        "Tiempo de espera agotado (5 min). Pulsa de nuevo para reintentar."
                            .to_string(),
                    )));
                }
            })
            .map_err(|e| format!("No se pudo iniciar el hilo del puente local: {e}"))?;

        Ok(bound_port)
    }
}

fn bind_first_available_port() -> Result<(TcpListener, u16), String> {
    let mut last_err = String::new();
    for port in BRIDGE_PORTS {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => return Ok((l, port)),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!(
        "No se pudo abrir ningún puerto local ({:?}): {last_err}",
        BRIDGE_PORTS
    ))
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_http_request(stream: &mut TcpStream) -> Option<ParsedHttpRequest> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_header_end(&buf) {
                    header_end = pos;
                    break;
                }
                if buf.len() > MAX_REQUEST_BYTES {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }

    let header_str = std::str::from_utf8(&buf[..header_end]).ok()?;
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let raw_path = parts.next()?;
    let path = raw_path.split('?').next().unwrap_or(raw_path).to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    if content_len > MAX_REQUEST_BYTES {
        return None;
    }

    let body_start = header_end + 4;
    let mut body = buf[body_start..].to_vec();
    while body.len() < content_len {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                body.extend_from_slice(&chunk[..n]);
                if body.len() > MAX_REQUEST_BYTES {
                    return None;
                }
            }
            Err(_) => break,
        }
    }
    body.truncate(content_len);

    Some(ParsedHttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn is_allowed_extension_origin(origin: Option<&str>) -> bool {
    match origin {
        None => true,
        Some(o) => {
            let lower = o.to_ascii_lowercase();
            lower.starts_with("chrome-extension://")
                || lower.starts_with("edge-extension://")
                || lower.starts_with("extension://")
                || lower.starts_with("moz-extension://")
        }
    }
}

fn has_youtube_auth_markers(cookie: &str) -> bool {
    const MARKERS: [&str; 6] = [
        "SAPISID=",
        "__Secure-3PAPISID=",
        "__Secure-1PAPISID=",
        "SID=",
        "__Secure-3PSID=",
        "LOGIN_INFO=",
    ];
    MARKERS.iter().any(|m| cookie.contains(m))
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    origin: Option<&str>,
    json_body: Option<&str>,
) {
    let cors = match origin {
        Some(o) if is_allowed_extension_origin(Some(o)) => format!(
            "Access-Control-Allow-Origin: {o}\r\n\
             Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
             Access-Control-Allow-Headers: Content-Type, X-YTM-Bridge\r\n\
             Access-Control-Max-Age: 600\r\n"
        ),
        _ => String::new(),
    };

    let response = if let Some(body) = json_body {
        format!(
            "HTTP/1.1 {status}\r\n\
             Content-Type: application/json; charset=utf-8\r\n\
             Content-Length: {}\r\n\
             {cors}\
             Cache-Control: no-store\r\n\
             Connection: close\r\n\
             \r\n\
             {body}",
            body.len()
        )
    } else {
        format!(
            "HTTP/1.1 {status}\r\n\
             Content-Length: 0\r\n\
             {cors}\
             Connection: close\r\n\
             \r\n"
        )
    };

    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Handles a single local HTTP request. Returns `true` when valid YouTube cookies were accepted.
fn handle_connection<F>(
    mut stream: TcpStream,
    port: u16,
    ytm: &YtmService,
    rt: &TokioHandle,
    on_event: &Arc<F>,
) -> bool
where
    F: Fn(BridgeEvent) + Send + Sync + 'static,
{
    let Some(req) = read_http_request(&mut stream) else {
        return false;
    };

    let origin = req.headers.get("origin").map(String::as_str);

    // Handle CORS preflight strictly for browser extensions only
    if req.method == "OPTIONS" {
        if origin.is_some() && is_allowed_extension_origin(origin) {
            write_http_response(&mut stream, "204 No Content", origin, None);
        } else {
            write_http_response(
                &mut stream,
                "403 Forbidden",
                None,
                Some(r#"{"ok":false,"error":"Origen no permitido"}"#),
            );
        }
        return false;
    }

    // Reject requests from arbitrary websites or missing custom extension header
    let bridge_hdr = req.headers.get("x-ytm-bridge").map(String::as_str);
    if !is_allowed_extension_origin(origin) || bridge_hdr != Some("1") {
        write_http_response(
            &mut stream,
            "403 Forbidden",
            None,
            Some(r#"{"ok":false,"error":"Solo se aceptan solicitudes de la extensión oficial."}"#),
        );
        return false;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/status") => {
            let body = format!(
                r#"{{"ok":true,"app":"ytmusic-material","ready":true,"port":{port}}}"#
            );
            write_http_response(&mut stream, "200 OK", origin, Some(&body));
            false
        }
        ("POST", "/cookies") => {
            let parsed: Result<CookiePayload, _> = serde_json::from_slice(&req.body);
            let Ok(payload) = parsed else {
                write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    origin,
                    Some(r#"{"ok":false,"error":"Formato JSON inválido."}"#),
                );
                return false;
            };

            let cookie_str = payload.cookie.trim().to_string();
            if cookie_str.is_empty() || !has_youtube_auth_markers(&cookie_str) {
                write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    origin,
                    Some(
                        r#"{"ok":false,"error":"No se detectó una sesión iniciada en music.youtube.com. Inicia sesión primero y vuelve a pulsar el botón."}"#,
                    ),
                );
                return false;
            }

            on_event(BridgeEvent::Validating);
            match rt.block_on(ytm.login_with_cookies(cookie_str)) {
                Ok(()) => {
                    write_http_response(
                        &mut stream,
                        "200 OK",
                        origin,
                        Some(
                            r#"{"ok":true,"message":"Sesión conectada correctamente en YouTube Music Desktop."}"#,
                        ),
                    );
                    on_event(BridgeEvent::Connected);
                    true
                }
                Err(e) => {
                    let msg = e.to_string();
                    let body = serde_json::json!({
                        "ok": false,
                        "error": msg,
                    })
                    .to_string();
                    write_http_response(&mut stream, "400 Bad Request", origin, Some(&body));
                    on_event(BridgeEvent::ValidationError(msg));
                    false
                }
            }
        }
        _ => {
            write_http_response(
                &mut stream,
                "404 Not Found",
                origin,
                Some(r#"{"ok":false,"error":"Ruta no encontrada"}"#),
            );
            false
        }
    }
}

/// Resolves the `browser-extension` folder on disk, falling back to materializing the embedded
/// extension files inside `%LOCALAPPDATA%\ytmusic-material\browser-extension` if the executable
/// was moved standalone.
pub fn resolve_or_extract_extension_dir() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("browser-extension"));
            if let Some(target_dir) = dir.parent() {
                if let Some(repo_root) = target_dir.parent() {
                    candidates.push(repo_root.join("browser-extension"));
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("browser-extension"));
    }

    for cand in candidates {
        if cand.join("manifest.json").is_file() {
            return Ok(cand);
        }
    }

    let base = AppPersistence::data_dir()
        .ok_or_else(|| "No se pudo determinar la carpeta de datos local.".to_string())?;
    let ext_dir = base.join("browser-extension");
    let icons_dir = ext_dir.join("icons");
    std::fs::create_dir_all(&icons_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de la extensión: {e}"))?;

    std::fs::write(ext_dir.join("manifest.json"), EXT_MANIFEST)
        .map_err(|e| format!("No se pudo escribir manifest.json: {e}"))?;
    std::fs::write(ext_dir.join("popup.html"), EXT_POPUP_HTML)
        .map_err(|e| format!("No se pudo escribir popup.html: {e}"))?;
    std::fs::write(ext_dir.join("popup.css"), EXT_POPUP_CSS)
        .map_err(|e| format!("No se pudo escribir popup.css: {e}"))?;
    std::fs::write(ext_dir.join("popup.js"), EXT_POPUP_JS)
        .map_err(|e| format!("No se pudo escribir popup.js: {e}"))?;
    std::fs::write(icons_dir.join("icon16.png"), EXT_ICON_16)
        .map_err(|e| format!("No se pudo escribir icon16.png: {e}"))?;
    std::fs::write(icons_dir.join("icon48.png"), EXT_ICON_48)
        .map_err(|e| format!("No se pudo escribir icon48.png: {e}"))?;
    std::fs::write(icons_dir.join("icon128.png"), EXT_ICON_128)
        .map_err(|e| format!("No se pudo escribir icon128.png: {e}"))?;

    Ok(ext_dir)
}

/// Opens the browser extension directory directly in Windows Explorer.
pub fn open_extension_folder() -> Result<PathBuf, String> {
    let dir = resolve_or_extract_extension_dir()?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("No se pudo abrir el Explorador de Windows: {e}"))?;
    }
    Ok(dir)
}

/// Opens a URL in the user's default browser without flashing a console window.
pub fn open_external_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("No se pudo abrir el navegador: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_allowed_extension_origins() {
        assert!(is_allowed_extension_origin(None));
        assert!(is_allowed_extension_origin(Some(
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop"
        )));
        assert!(is_allowed_extension_origin(Some(
            "moz-extension://1234-5678"
        )));
        assert!(!is_allowed_extension_origin(Some("https://evil.example.com")));
        assert!(!is_allowed_extension_origin(Some("http://localhost:3000")));
    }

    #[test]
    fn detects_youtube_auth_cookie_markers() {
        assert!(has_youtube_auth_markers("PREF=f1=500; __Secure-3PAPISID=abc/def; HSID=123"));
        assert!(has_youtube_auth_markers("SAPISID=xyz/123; SID=abc"));
        assert!(!has_youtube_auth_markers("PREF=tz=America.Mexico_City; SOCS=CAESEwgDEgk"));
    }

    #[test]
    fn bridge_status_and_cors_security_roundtrip() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let ytm = YtmService::new();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let handle = rt.handle().clone();
        let on_event = Arc::new(|_: BridgeEvent| {});

        // Spawn server handling 3 requests: valid status, forbidden web origin, invalid cookie body
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let (stream, _) = listener.accept().unwrap();
                handle_connection(stream, port, &ytm, &handle, &on_event);
            }
        });

        // 1. Valid extension GET /status
        let mut s1 = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s1.write_all(
            b"GET /status HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\nX-YTM-Bridge: 1\r\n\r\n",
        )
        .unwrap();
        let mut r1 = String::new();
        s1.read_to_string(&mut r1).unwrap();
        assert!(r1.starts_with("HTTP/1.1 200 OK"));
        assert!(r1.contains(r#""app":"ytmusic-material""#));
        assert!(r1.contains("Access-Control-Allow-Origin: chrome-extension://"));

        // 2. Website origin must be rejected with 403 Forbidden
        let mut s2 = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s2.write_all(
            b"GET /status HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://malicious.site\r\nX-YTM-Bridge: 1\r\n\r\n",
        )
        .unwrap();
        let mut r2 = String::new();
        s2.read_to_string(&mut r2).unwrap();
        assert!(r2.starts_with("HTTP/1.1 403 Forbidden"));
        assert!(!r2.contains("Access-Control-Allow-Origin"));

        // 3. POST /cookies without YouTube auth markers returns 400
        let body = r#"{"cookie":"PREF=f1=500"}"#;
        let req3 = format!(
            "POST /cookies HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\nX-YTM-Bridge: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let mut s3 = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s3.write_all(req3.as_bytes()).unwrap();
        let mut r3 = String::new();
        s3.read_to_string(&mut r3).unwrap();
        assert!(r3.starts_with("HTTP/1.1 400 Bad Request"));
        assert!(r3.contains(r#""ok":false"#));

        server.join().unwrap();
    }
}
