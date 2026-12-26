use crate::lyrics::fetch_lyrics;
use crate::models::{AppPersistence, LyricsData, Track};
use crate::ytm::YtmService;
use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DOWNLOAD_CHUNK_SIZE: u64 = 256 * 1024; // 256 KB per Range request

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OfflineStatus {
    NotSaved,
    Queued,
    Downloading(f32),
    Saved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineEntry {
    pub track: Track,
    pub audio_file: String,
    #[serde(default)]
    pub cover_file: Option<String>,
    #[serde(default)]
    pub lyrics_file: Option<String>,
    pub format_hint: String,
    pub codec_label: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub duration_secs: Option<f32>,
    #[serde(default)]
    pub downloaded_at_unix: u64,
}

/// Manages locally cached offline tracks (`audio`, HD `cover`, and synced `lyrics`) under
/// `%LOCALAPPDATA%\ytmusic-material\offline\`.
#[derive(Debug, Default)]
pub struct OfflineStore {
    entries: Vec<OfflineEntry>,
    tracks_cache: Vec<Track>,
    by_id: HashMap<String, usize>,
    cover_url_to_id: HashMap<String, String>,
}

impl OfflineStore {
    pub fn offline_dir() -> Option<PathBuf> {
        let dir = AppPersistence::data_dir()?.join("offline");
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }

    fn index_path() -> Option<PathBuf> {
        Some(Self::offline_dir()?.join("offline_index.json"))
    }

    pub fn load() -> Self {
        let Some(base) = Self::offline_dir() else {
            return Self::default();
        };
        let Some(idx_path) = Self::index_path() else {
            return Self::default();
        };
        let raw_entries: Vec<OfflineEntry> = std::fs::read_to_string(&idx_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        // Keep only entries whose audio file still exists on disk
        let valid: Vec<OfflineEntry> = raw_entries
            .into_iter()
            .filter(|e| base.join(&e.audio_file).is_file())
            .collect();

        let mut store = Self {
            entries: valid,
            tracks_cache: Vec::new(),
            by_id: HashMap::new(),
            cover_url_to_id: HashMap::new(),
        };
        store.rebuild_maps();
        store
    }

    fn rebuild_maps(&mut self) {
        self.by_id.clear();
        self.cover_url_to_id.clear();
        self.tracks_cache.clear();
        self.tracks_cache.reserve(self.entries.len());
        for (idx, e) in self.entries.iter().enumerate() {
            self.tracks_cache.push(e.track.clone());
            self.by_id.insert(e.track.id.clone(), idx);
            if !e.track.cover_url_hd.is_empty() {
                self.cover_url_to_id
                    .insert(e.track.cover_url_hd.clone(), e.track.id.clone());
            }
            if !e.track.cover_url_thumb.is_empty() {
                self.cover_url_to_id
                    .insert(e.track.cover_url_thumb.clone(), e.track.id.clone());
            }
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::index_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.entries) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn upsert(&mut self, entry: OfflineEntry) {
        if let Some(&idx) = self.by_id.get(&entry.track.id) {
            self.entries[idx] = entry;
        } else {
            self.entries.insert(0, entry);
        }
        self.rebuild_maps();
        self.save();
    }

    pub fn remove(&mut self, track_id: &str) -> Result<bool> {
        let Some(&idx) = self.by_id.get(track_id) else {
            return Ok(false);
        };
        let entry = self.entries.remove(idx);
        self.rebuild_maps();
        self.save();

        if let Some(base) = Self::offline_dir() {
            let track_dir = base.join(sanitize_track_id(&entry.track.id));
            if track_dir.is_dir() {
                let _ = std::fs::remove_dir_all(&track_dir);
            } else {
                let _ = std::fs::remove_file(base.join(&entry.audio_file));
            }
        }
        Ok(true)
    }

    pub fn is_saved(&self, track_id: &str) -> bool {
        self.by_id.contains_key(track_id)
    }

    pub fn get(&self, track_id: &str) -> Option<&OfflineEntry> {
        let &idx = self.by_id.get(track_id)?;
        self.entries.get(idx)
    }

    pub fn audio_path(&self, track_id: &str) -> Option<(PathBuf, OfflineEntry)> {
        let entry = self.get(track_id)?.clone();
        let path = Self::offline_dir()?.join(&entry.audio_file);
        if path.is_file() {
            Some((path, entry))
        } else {
            None
        }
    }

    pub fn cover_path_for_url(&self, url: &str) -> Option<PathBuf> {
        let track_id = self.cover_url_to_id.get(url)?;
        let entry = self.get(track_id)?;
        let rel = entry.cover_file.as_deref()?;
        let path = Self::offline_dir()?.join(rel);
        if path.is_file() { Some(path) } else { None }
    }

    pub fn read_lyrics(&self, track_id: &str) -> Option<LyricsData> {
        let entry = self.get(track_id)?;
        let rel = entry.lyrics_file.as_deref()?;
        let path = Self::offline_dir()?.join(rel);
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks_cache
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn total_size_bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.size_bytes).sum()
    }

    pub fn open_folder() -> Result<PathBuf, String> {
        let dir = Self::offline_dir()
            .ok_or_else(|| "No se pudo determinar la carpeta offline local.".to_string())?;
        #[cfg(windows)]
        {
            std::process::Command::new("explorer.exe")
                .arg(&dir)
                .spawn()
                .map_err(|e| format!("No se pudo abrir el Explorador de Windows: {e}"))?;
        }
        Ok(dir)
    }
}

/// Downloads a complete track offline: full ranged audio file (`.m4a`/`.webm`), HD cover image,
/// and synced/plain lyrics, reporting live progress (`0.0..=1.0`).
pub async fn download_track_offline<F>(
    track: Track,
    ytm: YtmService,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<OfflineEntry>
where
    F: Fn(f32) + Send + Sync + 'static,
{
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("Descarga cancelada"));
    }

    let base_dir = OfflineStore::offline_dir()
        .ok_or_else(|| anyhow!("No se pudo acceder a la carpeta local de almacenamiento"))?;
    let safe_id = sanitize_track_id(&track.id);
    let track_dir = base_dir.join(&safe_id);
    std::fs::create_dir_all(&track_dir)?;

    on_progress(0.02);

    // 1. Resolve full-track audio stream via YouTube Music InnerTube (VISIONOS + fallbacks)
    let stream = ytm.resolve_audio_stream(&track.id).await?;
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("Descarga cancelada"));
    }

    let ext = match stream.format_hint.as_str() {
        "webm" => "webm",
        "ogg" => "ogg",
        "mp3" => "mp3",
        _ => "m4a",
    };
    let final_audio_rel = format!("{safe_id}/audio.{ext}");
    let final_audio_path = base_dir.join(&final_audio_rel);
    let part_path = base_dir.join(format!("{safe_id}/audio.{ext}.part"));

    // 2. Download full audio via 256 KB Range requests (required by googlevideo.com)
    let http = reqwest::Client::builder()
        .pool_max_idle_per_host(4)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let (first_bytes, detected_total) =
        fetch_range_with_retry(&http, &stream.url, 0, DOWNLOAD_CHUNK_SIZE - 1, &cancel).await?;
    if first_bytes.is_empty() {
        return Err(anyhow!("El flujo de audio descargado está vacío"));
    }

    let total_len = detected_total
        .or(stream.content_length)
        .unwrap_or(first_bytes.len() as u64)
        .max(first_bytes.len() as u64);

    let mut file = File::create(&part_path)?;
    file.write_all(&first_bytes)?;
    let mut downloaded = first_bytes.len() as u64;
    on_progress(((downloaded as f32 / total_len as f32) * 0.90).clamp(0.05, 0.90));

    while downloaded < total_len {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err(anyhow!("Descarga cancelada"));
        }
        let end = (downloaded + DOWNLOAD_CHUNK_SIZE - 1).min(total_len - 1);
        let (chunk, _) = fetch_range_with_retry(&http, &stream.url, downloaded, end, &cancel)
            .await
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&part_path);
            })?;
        if chunk.is_empty() {
            break;
        }
        file.write_all(&chunk)?;
        downloaded += chunk.len() as u64;
        on_progress(((downloaded as f32 / total_len as f32) * 0.90).clamp(0.05, 0.90));
    }

    file.flush()?;
    drop(file);

    if downloaded < total_len.saturating_sub(1024) && detected_total.is_some() {
        let _ = std::fs::remove_file(&part_path);
        return Err(anyhow!(
            "Descarga incompleta ({downloaded} de {total_len} bytes)"
        ));
    }

    let _ = std::fs::remove_file(&final_audio_path);
    std::fs::rename(&part_path, &final_audio_path)?;

    // 3. Download HD cover artwork & synced/plain lyrics in parallel (best-effort)
    on_progress(0.94);
    let cover_url = if !track.cover_url_hd.is_empty() {
        track.cover_url_hd.clone()
    } else {
        track.cover_url_thumb.clone()
    };
    let ytm_cover = ytm.clone();
    let ytm_lyrics = ytm.clone();
    let track_lyrics = track.clone();

    let (cover_res, lyrics_data) = tokio::join!(
        async move {
            if cover_url.is_empty() {
                None
            } else {
                ytm_cover.fetch_image_bytes(&cover_url).await.ok()
            }
        },
        async move { fetch_lyrics(&ytm_lyrics, &track_lyrics).await }
    );

    let cover_file = if let Some(bytes) = cover_res {
        let rel = format!("{safe_id}/cover.bin");
        if std::fs::write(base_dir.join(&rel), &bytes).is_ok() {
            Some(rel)
        } else {
            None
        }
    } else {
        None
    };

    let lyrics_file = if !lyrics_data.is_empty() || lyrics_data.instrumental {
        let rel = format!("{safe_id}/lyrics.json");
        if let Ok(json) = serde_json::to_string(&lyrics_data) {
            if std::fs::write(base_dir.join(&rel), json).is_ok() {
                Some(rel)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    on_progress(1.0);

    Ok(OfflineEntry {
        track,
        audio_file: final_audio_rel,
        cover_file,
        lyrics_file,
        format_hint: stream.format_hint,
        codec_label: stream.codec_label,
        size_bytes: downloaded,
        duration_secs: stream.duration_secs,
        downloaded_at_unix: now_unix,
    })
}

async fn fetch_range_with_retry(
    http: &reqwest::Client,
    url: &str,
    start: u64,
    end: u64,
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Option<u64>)> {
    let mut last_err = None;
    for attempt in 0..3 {
        if cancel.load(Ordering::Relaxed) {
            return Err(anyhow!("Descarga cancelada"));
        }
        match fetch_range_once(http, url, start, end).await {
            Ok((bytes, total)) if !bytes.is_empty() => return Ok((bytes, total)),
            Ok(_) => last_err = Some(anyhow!("Bloque de audio vacío")),
            Err(e) => last_err = Some(e),
        }
        tokio::time::sleep(Duration::from_millis(180 * (attempt + 1))).await;
    }
    Err(last_err.unwrap_or_else(|| anyhow!("Error descargando bloque HTTP")))
}

async fn fetch_range_once(
    http: &reqwest::Client,
    url: &str,
    start: u64,
    end: u64,
) -> Result<(Vec<u8>, Option<u64>)> {
    let range_hdr = format!("bytes={start}-{end}");
    let resp = http
        .get(url)
        .header("Range", &range_hdr)
        .timeout(Duration::from_secs(15))
        .send()
        .await?;

    if resp.status().is_success() {
        let total = parse_content_range_total(resp.headers().get("content-range"));
        let bytes = resp.bytes().await?.to_vec();
        return Ok((bytes, total));
    }

    let ranged_url = format!("{url}&range={start}-{end}");
    let resp2 = http
        .get(&ranged_url)
        .timeout(Duration::from_secs(15))
        .send()
        .await?;
    if !resp2.status().is_success() {
        return Err(anyhow!(
            "Servidor de audio respondió HTTP {}",
            resp2.status()
        ));
    }
    let total = parse_content_range_total(resp2.headers().get("content-range"));
    let bytes = resp2.bytes().await?.to_vec();
    Ok((bytes, total))
}

fn parse_content_range_total(hdr: Option<&reqwest::header::HeaderValue>) -> Option<u64> {
    let s = hdr?.to_str().ok()?;
    let (_, total_str) = s.split_once('/')?;
    total_str.trim().parse::<u64>().ok()
}

pub fn sanitize_track_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "track".to_string()
    } else {
        cleaned
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_track_ids_and_formats_sizes() {
        assert_eq!(sanitize_track_id("dQw4w9WgXcQ"), "dQw4w9WgXcQ");
        assert_eq!(sanitize_track_id("ab/cd:ef?1"), "ab_cd_ef_1");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(4 * 1024 * 1024 + 512 * 1024), "4.5 MB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn offline_entry_serializes_roundtrip() {
        let entry = OfflineEntry {
            track: Track {
                id: "abc123".into(),
                title: "Cloud Connected".into(),
                artist: "In Flames".into(),
                album: Some("Reroute to Remain".into()),
                album_id: None,
                duration_secs: Some(221),
                cover_url_hd: "https://example.com/hd.jpg".into(),
                cover_url_thumb: "https://example.com/sm.jpg".into(),
            },
            audio_file: "abc123/audio.m4a".into(),
            cover_file: Some("abc123/cover.bin".into()),
            lyrics_file: Some("abc123/lyrics.json".into()),
            format_hint: "mp4".into(),
            codec_label: "AAC · 131 kbps".into(),
            size_bytes: 3_620_000,
            duration_secs: Some(221.4),
            downloaded_at_unix: 1_766_700_000,
        };
        let json = serde_json::to_string(&entry).unwrap();
        let back: OfflineEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(back.track.id, "abc123");
        assert_eq!(back.size_bytes, 3_620_000);
        assert_eq!(back.lyrics_file.as_deref(), Some("abc123/lyrics.json"));
    }
}
