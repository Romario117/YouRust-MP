use crate::models::{
    AccountLibrary, AlbumDetail, AlbumSummary, AppPersistence, AudioStreamInfo, DiscoverFeed,
    PlaylistDetail, PlaylistSummary, SearchFilter, Track,
};
use anyhow::{Context, Result, anyhow};
use rustypipe::client::{ClientType, RustyPipe};
use rustypipe::model::{AlbumItem, AudioCodec, MusicPlaylistItem, Thumbnail, TrackItem};
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;
use tokio::sync::RwLock;

const VISIONOS_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";
const DESKTOP_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36";

#[derive(Clone)]
pub struct YtmService {
    rp: RustyPipe,
    http: reqwest::Client,
    visitor_data: Arc<RwLock<Option<String>>>,
}

impl YtmService {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(DESKTOP_UA)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let rp = if let Some(dir) = AppPersistence::data_dir() {
            RustyPipe::builder()
                .storage_dir(dir)
                .build()
                .unwrap_or_else(|_| RustyPipe::new())
        } else {
            RustyPipe::new()
        };

        Self {
            rp,
            http,
            visitor_data: Arc::new(RwLock::new(None)),
        }
    }

    /// Checks whether stored YouTube cookies exist and are still valid.
    pub async fn check_session(&self) -> Result<bool> {
        self.safe_rp(|rp| async move {
            match rp.user_auth_check_cookie().await {
                Ok(()) => Ok(true),
                Err(rustypipe::error::Error::Auth(_)) => Ok(false),
                Err(e) => Err(anyhow!("No se pudo verificar la sesión: {e}")),
            }
        })
        .await
    }

    /// Authenticates with YouTube Music using either a raw `Cookie:` header string
    /// or a Netscape `cookies.txt` file content.
    pub async fn login_with_cookies(&self, raw_input: String) -> Result<()> {
        let cleaned = raw_input.trim().to_string();
        if cleaned.is_empty() {
            return Err(anyhow!("Pega tus cookies de YouTube Music antes de conectar."));
        }

        self.safe_rp(move |rp| async move {
            let is_netscape = cleaned.starts_with("# Netscape")
                || cleaned.starts_with("# HTTP Cookie")
                || cleaned
                    .lines()
                    .any(|l| !l.trim().starts_with('#') && l.split('\t').count() >= 7);

            if is_netscape {
                rp.user_auth_set_cookie_txt(&cleaned)
                    .await
                    .map_err(|e| anyhow!("Error validando cookies.txt: {e}"))?;
            } else {
                // Strip optional "Cookie:" header prefix or wrapping quotes
                let header_val = cleaned
                    .strip_prefix("Cookie:")
                    .or_else(|| cleaned.strip_prefix("cookie:"))
                    .unwrap_or(&cleaned)
                    .trim()
                    .trim_matches('"')
                    .to_string();
                rp.user_auth_set_cookie(header_val)
                    .await
                    .map_err(|e| anyhow!("Cookies inválidas o sesión expirada: {e}"))?;
            }
            Ok(())
        })
        .await
    }

    /// Clears stored YouTube session cookies from local cache.
    pub async fn logout(&self) -> Result<()> {
        self.safe_rp(|rp| async move {
            match rp.user_auth_remove_cookie().await {
                Ok(()) | Err(rustypipe::error::Error::Auth(_)) => Ok(()),
                Err(e) => Err(anyhow!("Error al cerrar sesión: {e}")),
            }
        })
        .await
    }

    /// Progressively fetches the authenticated user's FULL YouTube Music library across all pages:
    /// Liked Songs (up to 5,000+), Playlists, Saved Albums, and Playback History.
    /// Calls `on_progress` after initial load and after every additional page so tracks appear immediately.
    pub async fn fetch_account_library_progressive<F>(&self, on_progress: F) -> Result<AccountLibrary>
    where
        F: Fn(AccountLibrary) + Send + Sync + 'static,
    {
        let on_progress = Arc::new(on_progress);
        self.safe_rp(move |rp| async move {
            let q_liked = rp.query();
            let q_saved = rp.query();
            let q_pl = rp.query();
            let q_alb = rp.query();
            let q_hist = rp.query();

            let (liked_res, saved_res, playlists_res, albums_res, history_res) = tokio::join!(
                q_liked.music_liked_tracks(),
                q_saved.music_saved_tracks(),
                q_pl.music_saved_playlists(),
                q_alb.music_saved_albums(),
                q_hist.music_history(),
            );

            if let (Err(e1), Err(_), Err(_), Err(_)) =
                (&liked_res, &playlists_res, &albums_res, &history_res)
            {
                return Err(anyhow!(
                    "No se pudo cargar tu biblioteca de YouTube Music (revisa si tu sesión expiró): {e1}"
                ));
            }

            let mut liked_pag = match liked_res {
                Ok(pl) if !pl.tracks.items.is_empty() => Some(pl.tracks),
                _ => saved_res.ok(),
            };
            let mut playlists_pag = playlists_res.ok();
            let mut albums_pag = albums_res.ok();
            let mut history_pag = history_res.ok();

            let build_snapshot = |lp: Option<&rustypipe::model::paginator::Paginator<TrackItem>>,
                                  pp: Option<&rustypipe::model::paginator::Paginator<MusicPlaylistItem>>,
                                  ap: Option<&rustypipe::model::paginator::Paginator<AlbumItem>>,
                                  hp: Option<&rustypipe::model::paginator::Paginator<rustypipe::model::HistoryItem<TrackItem>>>|
             -> AccountLibrary {
                AccountLibrary {
                    liked_tracks: lp
                        .map(|p| p.items.iter().cloned().map(track_from_item).collect())
                        .unwrap_or_default(),
                    playlists: pp
                        .map(|p| p.items.iter().cloned().map(playlist_from_item).collect())
                        .unwrap_or_default(),
                    saved_albums: ap
                        .map(|p| p.items.iter().cloned().map(album_from_item).collect())
                        .unwrap_or_default(),
                    history: hp
                        .map(|p| {
                            p.items
                                .iter()
                                .map(|h| track_from_item(h.item.clone()))
                                .collect()
                        })
                        .unwrap_or_default(),
                }
            };

            // Emit page 1 immediately so the UI is usable in <1 second
            on_progress(build_snapshot(
                liked_pag.as_ref(),
                playlists_pag.as_ref(),
                albums_pag.as_ref(),
                history_pag.as_ref(),
            ));

            let auth_q = rp.query().authenticated();

            // 1. Paginate ALL Liked Tracks (100 per page -> up to 5,000 tracks / 60 pages)
            if let Some(pag) = liked_pag.as_mut() {
                pag.authenticated = true;
                let mut seen_tokens = HashSet::new();
                for _ in 0..60 {
                    let Some(tok) = pag.ctoken.clone() else {
                        break;
                    };
                    if !seen_tokens.insert(tok) || pag.items.len() >= 5_000 {
                        break;
                    }
                    let prev_len = pag.items.len();
                    match pag.extend(&auth_q).await {
                        Ok(true) => {
                            if pag.items.len() == prev_len {
                                break;
                            }
                            on_progress(build_snapshot(
                                Some(&*pag),
                                playlists_pag.as_ref(),
                                albums_pag.as_ref(),
                                history_pag.as_ref(),
                            ));
                        }
                        Ok(false) | Err(_) => break,
                    }
                }
            }

            // 2. Paginate ALL Saved Playlists (up to 15 pages)
            if let Some(pag) = playlists_pag.as_mut() {
                pag.authenticated = true;
                let mut seen_tokens = HashSet::new();
                for _ in 0..15 {
                    let Some(tok) = pag.ctoken.clone() else {
                        break;
                    };
                    if !seen_tokens.insert(tok) {
                        break;
                    }
                    let prev_len = pag.items.len();
                    match pag.extend(&auth_q).await {
                        Ok(true) if pag.items.len() > prev_len => {
                            on_progress(build_snapshot(
                                liked_pag.as_ref(),
                                Some(&*pag),
                                albums_pag.as_ref(),
                                history_pag.as_ref(),
                            ));
                        }
                        _ => break,
                    }
                }
            }

            // 3. Paginate ALL Saved Albums (up to 15 pages)
            if let Some(pag) = albums_pag.as_mut() {
                pag.authenticated = true;
                let mut seen_tokens = HashSet::new();
                for _ in 0..15 {
                    let Some(tok) = pag.ctoken.clone() else {
                        break;
                    };
                    if !seen_tokens.insert(tok) {
                        break;
                    }
                    let prev_len = pag.items.len();
                    match pag.extend(&auth_q).await {
                        Ok(true) if pag.items.len() > prev_len => {
                            on_progress(build_snapshot(
                                liked_pag.as_ref(),
                                playlists_pag.as_ref(),
                                Some(&*pag),
                                history_pag.as_ref(),
                            ));
                        }
                        _ => break,
                    }
                }
            }

            // 4. Paginate History (up to 4 extra pages -> ~300+ recent tracks)
            if let Some(pag) = history_pag.as_mut() {
                let mut seen_tokens = HashSet::new();
                for _ in 0..4 {
                    let Some(tok) = pag.ctoken.clone() else {
                        break;
                    };
                    if !seen_tokens.insert(tok) || pag.items.len() >= 400 {
                        break;
                    }
                    match pag.next(&auth_q).await {
                        Ok(Some(mut next_p)) => {
                            if next_p.items.is_empty() {
                                break;
                            }
                            pag.items.append(&mut next_p.items);
                            pag.ctoken = next_p.ctoken;
                            if next_p.visitor_data.is_some() {
                                pag.visitor_data = next_p.visitor_data;
                            }
                        }
                        _ => break,
                    }
                }
            }

            Ok(build_snapshot(
                liked_pag.as_ref(),
                playlists_pag.as_ref(),
                albums_pag.as_ref(),
                history_pag.as_ref(),
            ))
        })
        .await
    }

    /// Progressively loads ALL tracks in a YouTube Music playlist (paginating past the 100-item page limit).
    pub async fn playlist_detail_progressive<F>(
        &self,
        playlist_id: String,
        authenticated: bool,
        on_progress: F,
    ) -> Result<PlaylistDetail>
    where
        F: Fn(PlaylistDetail) + Send + Sync + 'static,
    {
        let on_progress = Arc::new(on_progress);
        self.safe_rp(move |rp| async move {
            let query = if authenticated {
                rp.query().authenticated()
            } else {
                rp.query()
            };
            let mut pl = query
                .music_playlist(&playlist_id)
                .await
                .context("No se pudo cargar la playlist")?;

            let cover_hd = best_cover_url(&pl.thumbnail, 600);
            let author = pl
                .channel
                .as_ref()
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "YouTube Music".to_string());

            let summary = PlaylistSummary {
                id: pl.id,
                title: pl.name,
                author,
                track_count: pl.track_count,
                cover_url: cover_hd,
            };

            let make_detail = |items: &[TrackItem]| PlaylistDetail {
                summary: summary.clone(),
                tracks: items.iter().cloned().map(track_from_item).collect(),
            };

            on_progress(make_detail(&pl.tracks.items));

            pl.tracks.authenticated = authenticated;
            let mut seen_tokens = HashSet::new();
            for _ in 0..60 {
                let Some(tok) = pl.tracks.ctoken.clone() else {
                    break;
                };
                if !seen_tokens.insert(tok) || pl.tracks.items.len() >= 5_000 {
                    break;
                }
                let prev_len = pl.tracks.items.len();
                match pl.tracks.extend(&query).await {
                    Ok(true) if pl.tracks.items.len() > prev_len => {
                        on_progress(make_detail(&pl.tracks.items));
                    }
                    _ => break,
                }
            }

            Ok(make_detail(&pl.tracks.items))
        })
        .await
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    async fn get_visitor_data(&self) -> String {
        if let Some(cached) = self.visitor_data.read().await.clone() {
            if !cached.is_empty() {
                return cached;
            }
        }
        if let Ok(resp) = self
            .http
            .get("https://www.youtube.com/sw.js_data")
            .header("User-Agent", DESKTOP_UA)
            .timeout(std::time::Duration::from_secs(6))
            .send()
            .await
        {
            if let Ok(text) = resp.text().await {
                let stripped = text.trim_start_matches(")]}'").trim();
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(stripped) {
                    if let Some(vd) = v.pointer("/0/2/0/0/13").and_then(|s| s.as_str()) {
                        let vd_owned = vd.to_string();
                        *self.visitor_data.write().await = Some(vd_owned.clone());
                        return vd_owned;
                    }
                }
            }
        }
        String::new()
    }

    /// Runs a rustypipe call inside an isolated spawned task so any internal rustypipe panic
    /// (e.g., offline visitor_data unwrap) is caught cleanly as an Err instead of crashing the UI.
    async fn safe_rp<T, F, Fut>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(RustyPipe) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<T>> + Send + 'static,
    {
        let rp = self.rp.clone();
        match tokio::spawn(async move { f(rp).await }).await {
            Ok(res) => res,
            Err(join_err) => Err(anyhow!("Error de conexión con YouTube Music ({join_err})")),
        }
    }

    pub async fn search(
        &self,
        query: String,
        filter: SearchFilter,
    ) -> Result<(Vec<Track>, Vec<AlbumSummary>)> {
        self.safe_rp(move |rp| async move {
            match filter {
                SearchFilter::Songs => {
                    let res = rp
                        .query()
                        .music_search_tracks(&query)
                        .await
                        .context("No se pudieron buscar canciones en YouTube Music")?;
                    let tracks = res.items.items.into_iter().map(track_from_item).collect();
                    Ok((tracks, Vec::new()))
                }
                SearchFilter::Videos => {
                    let res = rp
                        .query()
                        .music_search_videos(&query)
                        .await
                        .context("No se pudieron buscar videos musicales")?;
                    let tracks = res.items.items.into_iter().map(track_from_item).collect();
                    Ok((tracks, Vec::new()))
                }
                SearchFilter::Albums => {
                    let res = rp
                        .query()
                        .music_search_albums(&query)
                        .await
                        .context("No se pudieron buscar álbumes")?;
                    let albums = res.items.items.into_iter().map(album_from_item).collect();
                    Ok((Vec::new(), albums))
                }
            }
        })
        .await
    }

    pub async fn discover_feed(&self) -> Result<DiscoverFeed> {
        self.safe_rp(|rp| async move {
            let q1 = rp.query();
            let q2 = rp.query();
            let (new_albums_res, new_videos_res) =
                tokio::join!(q1.music_new_albums(), q2.music_new_videos());

            let albums: Vec<AlbumSummary> = new_albums_res
                .unwrap_or_default()
                .into_iter()
                .take(12)
                .map(album_from_item)
                .collect();

            let mut tracks: Vec<Track> = new_videos_res
                .unwrap_or_default()
                .into_iter()
                .take(24)
                .map(track_from_item)
                .collect();

            if tracks.is_empty() {
                if let Ok(search) = rp.query().music_search_tracks("Top Hits 2026").await {
                    tracks = search
                        .items
                        .items
                        .into_iter()
                        .take(20)
                        .map(track_from_item)
                        .collect();
                }
            }

            Ok(DiscoverFeed { tracks, albums })
        })
        .await
    }

    pub async fn album_detail(&self, album_id: String) -> Result<AlbumDetail> {
        self.safe_rp(move |rp| async move {
            let album = rp
                .query()
                .music_album(&album_id)
                .await
                .context("No se pudo cargar el álbum")?;

            let cover_hd = best_cover_url(&album.cover, 800);
            let cover_thumb = best_cover_url(&album.cover, 240);
            let artist = join_artists(&album.artists);

            let summary = AlbumSummary {
                id: album.id.clone(),
                title: album.name.clone(),
                artist: artist.clone(),
                year: album.year,
                cover_url: cover_hd.clone(),
            };

            let tracks = album
                .tracks
                .into_iter()
                .map(|mut item| {
                    if item.cover.is_empty() && !cover_hd.is_empty() {
                        return Track {
                            id: item.id,
                            title: item.name,
                            artist: if item.artists.is_empty() {
                                artist.clone()
                            } else {
                                join_artists(&item.artists)
                            },
                            album: Some(album.name.clone()),
                            album_id: Some(album.id.clone()),
                            duration_secs: item.duration,
                            cover_url_hd: cover_hd.clone(),
                            cover_url_thumb: cover_thumb.clone(),
                        };
                    }
                    if item.artists.is_empty() {
                        item.artists = album.artists.clone();
                    }
                    let mut t = track_from_item(item);
                    if t.album.is_none() {
                        t.album = Some(album.name.clone());
                        t.album_id = Some(album.id.clone());
                    }
                    t
                })
                .collect();

            Ok(AlbumDetail { summary, tracks })
        })
        .await
    }

    pub async fn radio_tracks(&self, video_id: String) -> Result<Vec<Track>> {
        self.safe_rp(move |rp| async move {
            let radio = rp
                .query()
                .music_radio_track(&video_id)
                .await
                .context("No se pudo generar la radio de canciones similares")?;
            let tracks = radio
                .items
                .into_iter()
                .filter(|t| t.id != video_id)
                .take(25)
                .map(track_from_item)
                .collect();
            Ok(tracks)
        })
        .await
    }

    pub async fn fetch_ytm_lyrics(&self, video_id: &str) -> Result<Option<(String, String)>> {
        let vid = video_id.to_string();
        self.safe_rp(move |rp| async move {
            let details = rp.query().music_details(&vid).await?;
            let Some(lyrics_id) = details.lyrics_id else {
                return Ok(None);
            };
            let lyrics = rp.query().music_lyrics(&lyrics_id).await?;
            Ok(Some((lyrics.body, lyrics.footer)))
        })
        .await
    }

    /// Resolves a verified full-track HTTP-readable audio stream (preferring AAC inside MP4
    /// for native Symphonia/Rodio decoding and instant seeking across the full duration).
    pub async fn resolve_audio_stream(&self, video_id: &str) -> Result<AudioStreamInfo> {
        let mut errors = Vec::new();
        let visitor_data = self.get_visitor_data().await;

        // Priority 1: VISIONOS InnerTube client (full-file HTTP 206 AAC/MP4 without 1MB cap)
        for ver in ["0.1", "1.02"] {
            match self.resolve_via_visionos(video_id, ver, &visitor_data).await {
                Ok(info) => return Ok(info),
                Err(e) => errors.push(format!("VISIONOS {ver}: {e}")),
            }
        }

        // Priority 2: RustyPipe fallback clients (Ios, Android, Tv, Desktop)
        for client in [
            ClientType::Ios,
            ClientType::Android,
            ClientType::Tv,
            ClientType::Desktop,
        ] {
            match self.resolve_via_rustypipe(video_id, client).await {
                Ok(info) => return Ok(info),
                Err(e) => errors.push(format!("RustyPipe {client:?}: {e}")),
            }
        }

        Err(anyhow!(
            "No se pudo obtener el flujo de audio de YouTube Music.\n{}",
            errors.join("\n")
        ))
    }

    async fn resolve_via_visionos(
        &self,
        video_id: &str,
        client_version: &str,
        visitor_data: &str,
    ) -> Result<AudioStreamInfo> {
        let body = json!({
            "videoId": video_id,
            "context": {
                "client": {
                    "clientName": "VISIONOS",
                    "clientVersion": client_version,
                    "osName": "visionOS",
                    "osVersion": "2.0",
                    "deviceMake": "Apple",
                    "deviceModel": "RealityDevice17,1",
                    "hl": "es",
                    "gl": "US",
                    "visitorData": visitor_data
                }
            },
            "contentCheckOk": true,
            "racyCheckOk": true
        });

        let mut req = self
            .http
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("User-Agent", VISIONOS_UA)
            .header("X-YouTube-Client-Name", "101")
            .header("X-YouTube-Client-Version", client_version)
            .json(&body)
            .timeout(std::time::Duration::from_secs(10));

        if !visitor_data.is_empty() {
            req = req.header("X-Goog-Visitor-Id", visitor_data);
        }

        let resp = req.send().await?;
        let v: serde_json::Value = resp.json().await?;
        let formats = v
            .pointer("/streamingData/adaptiveFormats")
            .and_then(|f| f.as_array())
            .ok_or_else(|| anyhow!("Sin adaptiveFormats en respuesta VISIONOS"))?;

        let mut audio_candidates: Vec<(u64, String, Option<u64>, Option<f32>)> = formats
            .iter()
            .filter_map(|f| {
                let mime = f.get("mimeType")?.as_str()?;
                if !mime.starts_with("audio/mp4") {
                    return None;
                }
                let url = f.get("url")?.as_str()?.to_string();
                let bitrate = f.get("bitrate").and_then(|b| b.as_u64()).unwrap_or(128_000);
                let content_length = f
                    .get("contentLength")
                    .and_then(|c| c.as_str())
                    .and_then(|s| s.parse::<u64>().ok());
                let duration_secs = f
                    .get("approxDurationMs")
                    .and_then(|d| d.as_str())
                    .and_then(|s| s.parse::<f32>().ok())
                    .map(|ms| ms / 1000.0);
                Some((bitrate, url, content_length, duration_secs))
            })
            .collect();

        audio_candidates.sort_by(|a, b| b.0.cmp(&a.0));

        for (bitrate, url, content_length, duration_secs) in audio_candidates {
            if self.verify_full_stream_readable(&url, content_length).await {
                let kbps = ((bitrate / 1000) as u32).max(1);
                return Ok(AudioStreamInfo {
                    url,
                    content_length,
                    duration_secs,
                    format_hint: "mp4".to_string(),
                    codec_label: format!("AAC · {kbps} kbps"),
                });
            }
        }

        Err(anyhow!("Flujos VISIONOS no legibles completamente"))
    }

    async fn resolve_via_rustypipe(
        &self,
        video_id: &str,
        client_type: ClientType,
    ) -> Result<AudioStreamInfo> {
        let vid = video_id.to_string();
        let player = self
            .safe_rp(move |rp| async move {
                rp.query()
                    .player_from_clients(&vid, &[client_type])
                    .await
                    .map_err(|e| anyhow!("{e}"))
            })
            .await?;

        let mut candidates: Vec<_> = player
            .audio_streams
            .into_iter()
            .filter(|s| s.codec == AudioCodec::Mp4a && s.drm_track_type.is_none())
            .collect();
        candidates.sort_by(|a, b| b.bitrate.cmp(&a.bitrate));

        for stream in candidates {
            let clen = (stream.size > 0).then_some(stream.size);
            if self.verify_full_stream_readable(&stream.url, clen).await {
                let kbps = (stream.bitrate / 1000).max(1);
                return Ok(AudioStreamInfo {
                    url: stream.url,
                    content_length: clen,
                    duration_secs: stream
                        .duration_ms
                        .map(|ms| ms as f32 / 1000.0)
                        .or_else(|| {
                            (player.details.duration > 0)
                                .then_some(player.details.duration as f32)
                        }),
                    format_hint: "mp4".to_string(),
                    codec_label: format!("AAC · {kbps} kbps"),
                });
            }
        }

        Err(anyhow!("Sin flujo AAC/MP4 completo accesible"))
    }

    /// Verifies the stream responds with HTTP 200/206 both at the start AND past the 1 MB mark
    /// (when the file is > 1.5 MB), filtering out GVS 1MB-capped preview streams automatically.
    async fn verify_full_stream_readable(&self, url: &str, content_length: Option<u64>) -> bool {
        let start_ok = self
            .http
            .get(url)
            .header("Range", "bytes=0-1023")
            .timeout(std::time::Duration::from_secs(6))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success());

        if !start_ok {
            return false;
        }

        if let Some(len) = content_length {
            if len > 1_600_000 {
                let probe_offset = (len * 3 / 4).min(len - 2048);
                let tail_ok = self
                    .http
                    .get(url)
                    .header("Range", format!("bytes={probe_offset}-{}", probe_offset + 1023))
                    .timeout(std::time::Duration::from_secs(6))
                    .send()
                    .await
                    .is_ok_and(|r| r.status().is_success());
                return tail_ok;
            }
        }

        true
    }

    pub async fn fetch_image_bytes(&self, url: &str) -> Result<Vec<u8>> {
        let resp = self
            .http
            .get(url)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Error al descargar carátula: {}", resp.status()));
        }
        Ok(resp.bytes().await?.to_vec())
    }
}

fn track_from_item(item: TrackItem) -> Track {
    let cover_hd = best_cover_url(&item.cover, 800);
    let cover_thumb = best_cover_url(&item.cover, 200);
    let fallback_hd = if cover_hd.is_empty() {
        format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", item.id)
    } else {
        cover_hd
    };
    let fallback_thumb = if cover_thumb.is_empty() {
        fallback_hd.clone()
    } else {
        cover_thumb
    };

    Track {
        id: item.id,
        title: item.name,
        artist: join_artists(&item.artists),
        album: item.album.as_ref().map(|a| a.name.clone()),
        album_id: item.album.map(|a| a.id),
        duration_secs: item.duration,
        cover_url_hd: fallback_hd,
        cover_url_thumb: fallback_thumb,
    }
}

fn album_from_item(item: AlbumItem) -> AlbumSummary {
    AlbumSummary {
        id: item.id,
        title: item.name,
        artist: join_artists(&item.artists),
        year: item.year,
        cover_url: best_cover_url(&item.cover, 512),
    }
}

fn playlist_from_item(item: MusicPlaylistItem) -> PlaylistSummary {
    let author = item
        .channel
        .as_ref()
        .map(|c| c.name.clone())
        .unwrap_or_else(|| {
            if item.from_ytm {
                "YouTube Music".to_string()
            } else {
                "Tu biblioteca".to_string()
            }
        });
    PlaylistSummary {
        id: item.id,
        title: item.name,
        author,
        track_count: item.track_count,
        cover_url: best_cover_url(&item.thumbnail, 512),
    }
}

fn join_artists(artists: &[rustypipe::model::ArtistId]) -> String {
    if artists.is_empty() {
        "Artista desconocido".to_string()
    } else {
        artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Picks the highest-resolution thumbnail and upscales Googleusercontent album cover URLs
/// (`=w60-h60-l90-rj` -> `=w800-h800-l90-rj`) so artwork is razor-sharp on HiDPI displays.
pub fn best_cover_url(thumbnails: &[Thumbnail], target_size: u32) -> String {
    let Some(best) = thumbnails
        .iter()
        .max_by_key(|t| t.width.saturating_mul(t.height))
    else {
        return String::new();
    };
    upscale_cover_url(&best.url, target_size)
}

pub fn upscale_cover_url(url: &str, target_size: u32) -> String {
    if url.contains("googleusercontent.com") || url.contains("ggpht.com") {
        if let Some(eq_pos) = url.rfind('=') {
            let prefix = &url[..eq_pos];
            let suffix = &url[eq_pos..];
            if suffix.contains("-h") || suffix.starts_with("=s") || suffix.starts_with("=w") {
                return format!("{prefix}=w{target_size}-h{target_size}-l90-rj");
            }
        }
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upscales_google_cover_urls() {
        let src = "https://lh3.googleusercontent.com/abc123=w60-h60-l90-rj";
        assert_eq!(
            upscale_cover_url(src, 800),
            "https://lh3.googleusercontent.com/abc123=w800-h800-l90-rj"
        );
    }

    #[test]
    fn preserves_non_google_urls() {
        let src = "https://i.ytimg.com/vi/khnokW3Mw24/hqdefault.jpg";
        assert_eq!(upscale_cover_url(src, 800), src);
    }
}
