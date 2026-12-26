use crate::models::Track;
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscordStatus {
    Disabled,
    MissingClientId,
    WaitingForDiscord,
    Connected,
    Error(String),
}

impl DiscordStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Disabled => "Desactivado".to_string(),
            Self::MissingClientId => "Falta Application ID de Discord".to_string(),
            Self::WaitingForDiscord => "Esperando a Discord Desktop…".to_string(),
            Self::Connected => "Conectado a Discord".to_string(),
            Self::Error(e) => format!("Error: {e}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PresenceSnapshot {
    pub track: Track,
    pub is_playing: bool,
    pub position_secs: f32,
    pub duration_secs: f32,
}

enum RpcCommand {
    Configure {
        enabled: bool,
        client_id: String,
    },
    Update(Option<PresenceSnapshot>),
    Shutdown,
}

pub struct DiscordRpc {
    tx: mpsc::Sender<RpcCommand>,
    status: Arc<Mutex<DiscordStatus>>,
}

impl DiscordRpc {
    pub fn new(enabled: bool, client_id: String) -> Self {
        let initial_status = if !enabled {
            DiscordStatus::Disabled
        } else if client_id.trim().is_empty() {
            DiscordStatus::MissingClientId
        } else {
            DiscordStatus::WaitingForDiscord
        };

        let status = Arc::new(Mutex::new(initial_status));
        let (tx, rx) = mpsc::channel();

        let status_bg = Arc::clone(&status);
        let _ = std::thread::Builder::new()
            .name("ytm-discord-rpc".to_string())
            .spawn(move || {
                discord_worker_loop(rx, status_bg, enabled, client_id);
            });

        Self { tx, status }
    }

    pub fn configure(&self, enabled: bool, client_id: String) {
        let _ = self.tx.send(RpcCommand::Configure { enabled, client_id });
    }

    pub fn update_presence(&self, presence: Option<PresenceSnapshot>) {
        let _ = self.tx.send(RpcCommand::Update(presence));
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(RpcCommand::Shutdown);
    }

    pub fn status(&self) -> DiscordStatus {
        self.status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(DiscordStatus::Disabled)
    }
}

fn set_status(status: &Arc<Mutex<DiscordStatus>>, new_val: DiscordStatus) {
    if let Ok(mut guard) = status.lock() {
        *guard = new_val;
    }
}

fn discord_worker_loop(
    rx: mpsc::Receiver<RpcCommand>,
    status: Arc<Mutex<DiscordStatus>>,
    mut enabled: bool,
    mut client_id: String,
) {
    let mut pipe: Option<File> = None;
    let mut latest_presence: Option<PresenceSnapshot> = None;
    let mut dirty = false;
    let mut last_connect_attempt = Instant::now() - Duration::from_secs(10);
    let mut nonce_counter: u64 = 1;

    loop {
        match rx.recv_timeout(Duration::from_millis(400)) {
            Ok(RpcCommand::Configure {
                enabled: new_enabled,
                client_id: new_id,
            }) => {
                let id_trimmed = new_id.trim().to_string();
                let changed = enabled != new_enabled || client_id != id_trimmed;
                enabled = new_enabled;
                client_id = id_trimmed;

                if changed {
                    if let Some(mut p) = pipe.take() {
                        let _ = clear_activity(&mut p, &mut nonce_counter);
                        let _ = write_frame(&mut p, OP_CLOSE, &json!({}));
                    }
                    if !enabled {
                        set_status(&status, DiscordStatus::Disabled);
                    } else if client_id.is_empty() {
                        set_status(&status, DiscordStatus::MissingClientId);
                    } else {
                        set_status(&status, DiscordStatus::WaitingForDiscord);
                        last_connect_attempt = Instant::now() - Duration::from_secs(10);
                        dirty = true;
                    }
                }
            }
            Ok(RpcCommand::Update(pres)) => {
                latest_presence = pres;
                dirty = true;
            }
            Ok(RpcCommand::Shutdown) => {
                if let Some(mut p) = pipe.take() {
                    let _ = clear_activity(&mut p, &mut nonce_counter);
                    let _ = write_frame(&mut p, OP_CLOSE, &json!({}));
                }
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if !enabled {
            continue;
        }
        if client_id.is_empty() {
            set_status(&status, DiscordStatus::MissingClientId);
            continue;
        }

        // Reconnect automatically if Discord Desktop opens or restarts
        if pipe.is_none() && last_connect_attempt.elapsed() >= Duration::from_secs(5) {
            last_connect_attempt = Instant::now();
            match connect_and_handshake(&client_id) {
                Ok(conn) => {
                    pipe = Some(conn);
                    set_status(&status, DiscordStatus::Connected);
                    dirty = true;
                }
                Err(ConnectErr::NotRunning) => {
                    set_status(&status, DiscordStatus::WaitingForDiscord);
                }
                Err(ConnectErr::Rejected(msg)) => {
                    set_status(&status, DiscordStatus::Error(msg));
                }
            }
        }

        if dirty {
            if let Some(p) = pipe.as_mut() {
                let res = match &latest_presence {
                    Some(snap) => send_activity(p, snap, &mut nonce_counter),
                    None => clear_activity(p, &mut nonce_counter),
                };
                match res {
                    Ok(()) => {
                        dirty = false;
                    }
                    Err(_) => {
                        // Pipe broke (Discord closed/restarted) — drop and auto-reconnect
                        pipe = None;
                        set_status(&status, DiscordStatus::WaitingForDiscord);
                    }
                }
            }
        }
    }
}

enum ConnectErr {
    NotRunning,
    Rejected(String),
}

fn connect_and_handshake(client_id: &str) -> Result<File, ConnectErr> {
    let mut opened = None;
    for idx in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{idx}");
        if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
            opened = Some(file);
            break;
        }
    }

    let mut file = opened.ok_or(ConnectErr::NotRunning)?;
    let handshake = json!({
        "v": 1,
        "client_id": client_id,
    });
    write_frame(&mut file, OP_HANDSHAKE, &handshake).map_err(|_| ConnectErr::NotRunning)?;

    let (op, resp) = read_frame(&mut file).map_err(|_| ConnectErr::NotRunning)?;
    if op == OP_CLOSE {
        let msg = resp
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("Application ID rechazado por Discord")
            .to_string();
        return Err(ConnectErr::Rejected(msg));
    }
    if resp.get("evt").and_then(|e| e.as_str()) == Some("ERROR") {
        let msg = resp
            .pointer("/data/message")
            .and_then(|m| m.as_str())
            .unwrap_or("Error de autenticación RPC")
            .to_string();
        return Err(ConnectErr::Rejected(msg));
    }

    Ok(file)
}

fn send_activity(
    pipe: &mut File,
    snap: &PresenceSnapshot,
    nonce_counter: &mut u64,
) -> std::io::Result<()> {
    let payload = build_activity_payload(snap, std::process::id(), *nonce_counter);
    *nonce_counter += 1;
    write_frame(pipe, OP_FRAME, &payload)?;
    let _ = read_frame(pipe)?;
    Ok(())
}

fn clear_activity(pipe: &mut File, nonce_counter: &mut u64) -> std::io::Result<()> {
    let payload = json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": std::process::id(),
            "activity": Value::Null
        },
        "nonce": format!("ytm-clear-{}", *nonce_counter)
    });
    *nonce_counter += 1;
    write_frame(pipe, OP_FRAME, &payload)?;
    let _ = read_frame(pipe)?;
    Ok(())
}

/// Builds the Discord IPC `SET_ACTIVITY` JSON payload (`type: 2` = Listening, HTTPS cover art,
/// live Unix-second progress bar timestamps when playing, and YouTube Music deep-link button).
pub fn build_activity_payload(snap: &PresenceSnapshot, pid: u32, nonce: u64) -> Value {
    let details = clamp_discord_field(&snap.track.title);
    let state_raw = if snap.is_playing {
        snap.track.artist.clone()
    } else {
        format!("{} · En pausa", snap.track.artist)
    };
    let state = clamp_discord_field(&state_raw);

    let large_text = clamp_discord_field(
        snap.track
            .album
            .as_deref()
            .filter(|a| !a.is_empty())
            .unwrap_or(&snap.track.title),
    );

    let mut activity = json!({
        "type": 2,
        "status_display_type": 2,
        "details": details,
        "state": state,
        "assets": {
            "large_image": snap.track.cover_url_hd,
            "large_text": large_text,
        },
        "buttons": [
            {
                "label": "Escuchar en YouTube Music",
                "url": format!("https://music.youtube.com/watch?v={}", snap.track.id)
            }
        ]
    });

    if snap.is_playing && snap.duration_secs > 1.0 {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let pos = snap.position_secs.max(0.0).floor() as u64;
        let dur = snap.duration_secs.max(1.0).floor() as u64;
        let start = now_secs.saturating_sub(pos);
        let end = start.saturating_add(dur);
        activity["timestamps"] = json!({
            "start": start,
            "end": end,
        });
    }

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": activity
        },
        "nonce": format!("ytm-{nonce}")
    })
}

/// Discord IPC enforces string lengths between 2 and 128 bytes for `details`, `state`, and tooltips.
pub fn clamp_discord_field(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "YouTube Music".to_string();
    }
    if trimmed.len() == 1 {
        return format!("{trimmed} ");
    }
    if trimmed.len() <= 120 {
        return trimmed.to_string();
    }
    let mut out = String::new();
    for ch in trimmed.chars() {
        if out.len() + ch.len_utf8() > 116 {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn write_frame(pipe: &mut File, opcode: u32, payload: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(payload)?;
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
    pipe.write_all(&header)?;
    pipe.write_all(&body)?;
    pipe.flush()
}

fn read_frame(pipe: &mut File) -> std::io::Result<(u32, Value)> {
    let mut header = [0u8; 8];
    pipe.read_exact(&mut header)?;
    let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 256 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Discord IPC frame too large",
        ));
    }
    let mut buf = vec![0u8; len];
    pipe.read_exact(&mut buf)?;
    let val = serde_json::from_slice(&buf).unwrap_or(Value::Null);
    Ok((op, val))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_short_and_long_discord_fields() {
        assert_eq!(clamp_discord_field(""), "YouTube Music");
        assert_eq!(clamp_discord_field("X"), "X ");
        let long = "á".repeat(100);
        let clamped = clamp_discord_field(&long);
        assert!(clamped.len() <= 120);
        assert!(clamped.ends_with('…'));
    }

    #[test]
    fn builds_listening_payload_with_timestamps_and_artwork() {
        let track = Track {
            id: "khnokW3Mw24".into(),
            title: "Instant Crush".into(),
            artist: "Daft Punk".into(),
            album: Some("Random Access Memories".into()),
            album_id: None,
            duration_secs: Some(338),
            cover_url_hd: "https://example.com/cover.jpg".into(),
            cover_url_thumb: "https://example.com/cover.jpg".into(),
        };
        let snap = PresenceSnapshot {
            track,
            is_playing: true,
            position_secs: 60.0,
            duration_secs: 338.0,
        };
        let payload = build_activity_payload(&snap, 999, 1);
        assert_eq!(payload.pointer("/args/activity/type").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(
            payload.pointer("/args/activity/assets/large_image").and_then(|v| v.as_str()),
            Some("https://example.com/cover.jpg")
        );
        let start = payload.pointer("/args/activity/timestamps/start").and_then(|v| v.as_u64()).unwrap();
        let end = payload.pointer("/args/activity/timestamps/end").and_then(|v| v.as_u64()).unwrap();
        assert_eq!(end - start, 338);
    }
}
