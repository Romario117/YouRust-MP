use crate::models::{
    AccountLibrary, AlbumDetail, AlbumSummary, AppPersistence, AudioStreamInfo, DiscoverFeed,
    PlaylistDetail, PlaylistSummary, SearchFilter, SearchSuggestions, SuggestedItem, Track,
};
use anyhow::{Context, Result, anyhow};
use rustypipe::client::{ClientType, RustyPipe};
use rustypipe::model::{
    AlbumItem, AudioCodec, MusicItem, MusicPlaylistItem, Thumbnail, TrackItem, VideoItem,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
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
            .pool_max_idle_per_host(2)
            .pool_idle_timeout(std::time::Duration::from_secs(15))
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

    /// Progressively loads ALL tracks in a YouTube Music playlist (paginating past the 100-item limit).
    /// Uses a 4-tier strategy so personal editable playlists, private playlists, unlisted playlists,
    /// and curated YouTube Music playlists all open reliably:
    ///   1. RustyPipe `music_playlist` (authenticated when logged in)
    ///   2. RustyPipe `music_playlist` (unauthenticated — avoids `musicEditablePlaylistDetailHeaderRenderer` on public/unlisted user playlists)
    ///   3. Direct authenticated YouTube Music `WEB_REMIX` InnerTube browse + continuation JSON parser (handles editable/private YTM playlists)
    ///   4. RustyPipe Desktop `playlist` (authenticated fallback)
    pub async fn playlist_detail_progressive<F>(
        &self,
        playlist_id: String,
        summary_hint: Option<PlaylistSummary>,
        authenticated: bool,
        on_progress: F,
    ) -> Result<PlaylistDetail>
    where
        F: Fn(PlaylistDetail) + Send + Sync + 'static,
    {
        let clean_id = playlist_id
            .strip_prefix("VL")
            .unwrap_or(&playlist_id)
            .to_string();
        let on_progress = Arc::new(on_progress);

        // Tier 1 & Tier 2: RustyPipe YouTube Music playlist (authenticated -> unauthenticated fallback)
        let rp_music_res = {
            let clean = clean_id.clone();
            let hint = summary_hint.clone();
            let cb = Arc::clone(&on_progress);
            self.safe_rp(move |rp| async move {
                let first_try = if clean == "LM" && authenticated {
                    rp.query().music_liked_tracks().await
                } else if authenticated {
                    rp.query().authenticated().music_playlist(&clean).await
                } else {
                    rp.query().music_playlist(&clean).await
                };

                let (mut pl, used_auth) = match first_try {
                    Ok(pl) => (pl, authenticated),
                    Err(err1) if authenticated && clean != "LM" => {
                        // Tier 2: Unauthenticated YTM music_playlist avoids editable header mismatch on public/unlisted playlists
                        match rp.query().music_playlist(&clean).await {
                            Ok(pl) => (pl, false),
                            Err(_) => return Err(anyhow!("music_playlist: {err1}")),
                        }
                    }
                    Err(err1) => return Err(anyhow!("music_playlist: {err1}")),
                };

                let query = if used_auth {
                    rp.query().authenticated()
                } else {
                    rp.query()
                };

                let cover_hd = {
                    let c = best_cover_url(&pl.thumbnail, 600);
                    if !c.is_empty() {
                        c
                    } else {
                        hint.as_ref().map(|h| h.cover_url.clone()).unwrap_or_default()
                    }
                };
                let author = pl
                    .channel
                    .as_ref()
                    .map(|c| c.name.clone())
                    .or_else(|| hint.as_ref().map(|h| h.author.clone()))
                    .unwrap_or_else(|| "YouTube Music".to_string());
                let title = if !pl.name.trim().is_empty() {
                    pl.name
                } else {
                    hint.as_ref()
                        .map(|h| h.title.clone())
                        .unwrap_or_else(|| "Playlist".to_string())
                };

                let summary = PlaylistSummary {
                    id: pl.id,
                    title,
                    author,
                    track_count: pl.track_count,
                    cover_url: cover_hd,
                };

                let make_detail = |items: &[TrackItem]| PlaylistDetail {
                    summary: summary.clone(),
                    tracks: items.iter().cloned().map(track_from_item).collect(),
                };

                cb(make_detail(&pl.tracks.items));

                pl.tracks.authenticated = used_auth;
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
                            cb(make_detail(&pl.tracks.items));
                        }
                        _ => break,
                    }
                }

                Ok(make_detail(&pl.tracks.items))
            })
            .await
        };

        if let Ok(detail) = rp_music_res {
            return Ok(detail);
        }

        // Tier 3: Direct authenticated YouTube Music WEB_REMIX InnerTube JSON browse
        // (Handles `musicEditablePlaylistDetailHeaderRenderer` on user-owned & private YTM playlists!)
        let tier3_err = match self
            .fetch_playlist_web_remix_direct(&clean_id, summary_hint.clone(), authenticated, &on_progress)
            .await
        {
            Ok(detail) => return Ok(detail),
            Err(e) => e,
        };

        // Tier 4: RustyPipe Desktop YouTube `playlist()` fallback
        let clean_t4 = clean_id.clone();
        let hint_t4 = summary_hint.clone();
        let cb_t4 = Arc::clone(&on_progress);
        self.safe_rp(move |rp| async move {
            let query = if authenticated {
                rp.query().authenticated()
            } else {
                rp.query()
            };
            let mut pl = query
                .playlist(&clean_t4)
                .await
                .map_err(|e| anyhow!("No se pudo cargar la playlist ({tier3_err}; {e})"))?;

            let cover_hd = {
                let c = best_cover_url(&pl.thumbnail, 600);
                if !c.is_empty() {
                    c
                } else {
                    hint_t4
                        .as_ref()
                        .map(|h| h.cover_url.clone())
                        .unwrap_or_default()
                }
            };
            let author = pl
                .channel
                .as_ref()
                .map(|c| c.name.clone())
                .or_else(|| hint_t4.as_ref().map(|h| h.author.clone()))
                .unwrap_or_else(|| "Tu biblioteca".to_string());
            let title = if !pl.name.trim().is_empty() {
                pl.name
            } else {
                hint_t4
                    .as_ref()
                    .map(|h| h.title.clone())
                    .unwrap_or_else(|| "Playlist".to_string())
            };

            let summary = PlaylistSummary {
                id: pl.id,
                title,
                author,
                track_count: Some(pl.video_count),
                cover_url: cover_hd,
            };

            let make_detail = |items: &[VideoItem]| PlaylistDetail {
                summary: summary.clone(),
                tracks: items.iter().cloned().map(track_from_video_item).collect(),
            };

            cb_t4(make_detail(&pl.videos.items));

            pl.videos.authenticated = authenticated;
            let mut seen_tokens = HashSet::new();
            for _ in 0..60 {
                let Some(tok) = pl.videos.ctoken.clone() else {
                    break;
                };
                if !seen_tokens.insert(tok) || pl.videos.items.len() >= 5_000 {
                    break;
                }
                let prev_len = pl.videos.items.len();
                match pl.videos.extend(&query).await {
                    Ok(true) if pl.videos.items.len() > prev_len => {
                        cb_t4(make_detail(&pl.videos.items));
                    }
                    _ => break,
                }
            }

            Ok(make_detail(&pl.videos.items))
        })
        .await
    }

    /// Direct YouTube Music `WEB_REMIX` InnerTube browse + continuation fetcher that works
    /// regardless of header renderer type (`musicEditablePlaylistDetailHeaderRenderer`, etc.).
    async fn fetch_playlist_web_remix_direct<F>(
        &self,
        clean_id: &str,
        summary_hint: Option<PlaylistSummary>,
        authenticated: bool,
        on_progress: &Arc<F>,
    ) -> Result<PlaylistDetail>
    where
        F: Fn(PlaylistDetail) + Send + Sync + 'static,
    {
        let auth = if authenticated {
            load_saved_auth_cookie()
        } else {
            None
        };
        let visitor_data = self.get_visitor_data().await;
        let browse_id = format!("VL{clean_id}");

        let first_body = json!({
            "browseId": browse_id,
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": "1.20260101.01.00",
                    "hl": "es",
                    "gl": "US",
                    "visitorData": visitor_data,
                }
            }
        });

        let first_json = self
            .post_ytm_browse("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false", &first_body, auth.as_ref())
            .await?;

        let (parsed_title, parsed_author, parsed_cover) = extract_ytm_playlist_header(&first_json);
        let title = parsed_title
            .filter(|s| !s.trim().is_empty())
            .or_else(|| summary_hint.as_ref().map(|h| h.title.clone()))
            .unwrap_or_else(|| "Playlist".to_string());
        let author = parsed_author
            .filter(|s| !s.trim().is_empty())
            .or_else(|| summary_hint.as_ref().map(|h| h.author.clone()))
            .unwrap_or_else(|| "Tu biblioteca".to_string());
        let cover_url = parsed_cover
            .filter(|s| !s.trim().is_empty())
            .or_else(|| summary_hint.as_ref().map(|h| h.cover_url.clone()))
            .unwrap_or_default();

        let mut tracks = Vec::new();
        let mut seen_ids = HashSet::new();
        collect_ytm_responsive_tracks(&first_json, &mut tracks, &mut seen_ids);
        let mut next_token = find_ytm_continuation_token(&first_json);

        // If the page returned zero tracks AND no header, consider this tier failed so Tier 4 can try
        if tracks.is_empty() && summary_hint.is_none() && next_token.is_none() {
            return Err(anyhow!("La respuesta de YouTube Music no contenía canciones"));
        }

        let summary = PlaylistSummary {
            id: clean_id.to_string(),
            title,
            author,
            track_count: summary_hint.as_ref().and_then(|h| h.track_count),
            cover_url,
        };

        let make_detail = |items: &[Track]| PlaylistDetail {
            summary: PlaylistSummary {
                track_count: Some(items.len() as u64).max(summary.track_count),
                ..summary.clone()
            },
            tracks: items.to_vec(),
        };

        on_progress(make_detail(&tracks));

        let mut seen_tokens = HashSet::new();
        for _ in 0..60 {
            let Some(tok) = next_token.take() else {
                break;
            };
            if !seen_tokens.insert(tok.clone()) || tracks.len() >= 5_000 {
                break;
            }
            let cont_url = format!(
                "https://music.youtube.com/youtubei/v1/browse?ctoken={}&continuation={}&type=next&prettyPrint=false",
                urlencoding::encode(&tok),
                urlencoding::encode(&tok)
            );
            let cont_body = json!({
                "continuation": tok,
                "context": {
                    "client": {
                        "clientName": "WEB_REMIX",
                        "clientVersion": "1.20260101.01.00",
                        "hl": "es",
                        "gl": "US",
                        "visitorData": visitor_data,
                    }
                }
            });
            let Ok(page_json) = self
                .post_ytm_browse(&cont_url, &cont_body, auth.as_ref())
                .await
            else {
                break;
            };
            let prev_len = tracks.len();
            collect_ytm_responsive_tracks(&page_json, &mut tracks, &mut seen_ids);
            next_token = find_ytm_continuation_token(&page_json);
            if tracks.len() > prev_len {
                on_progress(make_detail(&tracks));
            } else {
                break;
            }
        }

        Ok(make_detail(&tracks))
    }

    async fn post_ytm_browse(
        &self,
        url: &str,
        body: &Value,
        auth: Option<&SavedAuthCookie>,
    ) -> Result<Value> {
        let mut req = self
            .http
            .post(url)
            .header("User-Agent", DESKTOP_UA)
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/")
            .header("X-Origin", "https://music.youtube.com")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", "1.20260101.01.00")
            .json(body)
            .timeout(std::time::Duration::from_secs(12));

        if let Some(a) = auth {
            req = req.header("Cookie", &a.cookie);
            if let Some(hdr) = compute_sapisidhash(&a.cookie, "https://music.youtube.com") {
                req = req.header("Authorization", hdr);
            }
            if let Some(idx) = &a.session_index {
                req = req.header("X-Goog-AuthUser", idx);
            }
            if let Some(page_id) = &a.channel_syncid {
                req = req.header("X-Goog-PageId", page_id);
            }
        }

        let resp = req.send().await?;
        if !resp.status().is_success() {
            return Err(anyhow!("YouTube Music respondió HTTP {}", resp.status()));
        }
        Ok(resp.json::<Value>().await?)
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

    pub async fn search_suggestions(&self, query: String) -> Result<SearchSuggestions> {
        let trimmed = query.trim().to_string();
        if trimmed.is_empty() {
            return Ok(SearchSuggestions::default());
        }

        self.safe_rp(move |rp| async move {
            let res = rp
                .query()
                .music_search_suggestion(&trimmed)
                .await
                .context("No se pudieron cargar sugerencias de búsqueda")?;

            let terms: Vec<String> = res
                .terms
                .into_iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .take(6)
                .collect();

            let mut items = Vec::new();
            for item in res.items {
                if items.len() >= 5 {
                    break;
                }
                match item {
                    MusicItem::Track(t) => {
                        let mut tr = track_from_item(t);
                        if !tr.cover_url_thumb.is_empty() {
                            tr.cover_url_thumb = upscale_cover_url(&tr.cover_url_thumb, 120);
                        }
                        items.push(SuggestedItem::Track(tr));
                    }
                    MusicItem::Album(a) => {
                        let mut alb = album_from_item(a);
                        if !alb.cover_url.is_empty() {
                            alb.cover_url = upscale_cover_url(&alb.cover_url, 120);
                        }
                        items.push(SuggestedItem::Album(alb));
                    }
                    MusicItem::Artist(a) => items.push(SuggestedItem::Artist {
                        name: a.name,
                        cover_url: best_cover_url(&a.avatar, 120),
                    }),
                    MusicItem::Playlist(p) => {
                        let mut pl = playlist_from_item(p);
                        if !pl.cover_url.is_empty() {
                            pl.cover_url = upscale_cover_url(&pl.cover_url, 120);
                        }
                        items.push(SuggestedItem::Playlist(pl));
                    }
                    MusicItem::User(_) => {}
                }
            }

            Ok(SearchSuggestions { terms, items })
        })
        .await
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

fn track_from_video_item(item: VideoItem) -> Track {
    let cover_hd = best_cover_url(&item.thumbnail, 800);
    let cover_thumb = best_cover_url(&item.thumbnail, 226);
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
    let raw_artist = item
        .channel
        .map(|c| c.name)
        .unwrap_or_else(|| "Artista desconocido".to_string());
    let artist = raw_artist
        .strip_suffix(" - Topic")
        .unwrap_or(&raw_artist)
        .trim()
        .to_string();

    Track {
        id: item.id,
        title: item.name,
        artist,
        album: None,
        album_id: None,
        duration_secs: item.duration,
        cover_url_hd: fallback_hd,
        cover_url_thumb: fallback_thumb,
    }
}

#[derive(Debug, Deserialize)]
struct SavedCacheFile {
    auth_cookie: Option<SavedAuthCookie>,
}

#[derive(Debug, Clone, Deserialize)]
struct SavedAuthCookie {
    cookie: String,
    #[serde(default, alias = "account_syncid")]
    channel_syncid: Option<String>,
    #[serde(default)]
    session_index: Option<String>,
}

fn load_saved_auth_cookie() -> Option<SavedAuthCookie> {
    let path = AppPersistence::data_dir()?.join("rustypipe_cache.json");
    let raw = std::fs::read_to_string(path).ok()?;
    let parsed: SavedCacheFile = serde_json::from_str(&raw).ok()?;
    parsed.auth_cookie
}

fn compute_sapisidhash(cookie: &str, origin: &str) -> Option<String> {
    let sapisid = cookie.split(';').find_map(|part| {
        let p = part.trim();
        p.strip_prefix("SAPISID=")
            .or_else(|| p.strip_prefix("__Secure-3PAPISID="))
    })?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    let msg = format!("{now} {sapisid} {origin}");
    let digest = sha1_hex(msg.as_bytes());
    Some(format!("SAPISIDHASH {now}_{digest}"))
}

/// Pure-Rust SHA-1 (FIPS 180-4) used exclusively to compute Google InnerTube `SAPISIDHASH` headers.
fn sha1_hex(data: &[u8]) -> String {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

fn runs_to_string(v: &Value) -> String {
    v.get("runs")
        .and_then(|r| r.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.get("text").and_then(|t| t.as_str()))
                .collect::<String>()
        })
        .or_else(|| v.get("simpleText").and_then(|t| t.as_str()).map(str::to_string))
        .unwrap_or_default()
}

fn parse_duration_text(s: &str) -> Option<u32> {
    let parts: Vec<u32> = s
        .trim()
        .split(':')
        .map(|p| p.trim().parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()?;
    match parts.as_slice() {
        [m, s] => Some(m * 60 + s),
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

fn extract_best_json_thumb(v: &Value, target_size: u32) -> String {
    let Some(arr) = v
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .or_else(|| v.pointer("/musicThumbnailRenderer/thumbnail/thumbnails"))
        .or_else(|| v.pointer("/croppedSquareThumbnailRenderer/thumbnail/thumbnails"))
        .or_else(|| v.pointer("/thumbnail/thumbnails"))
        .and_then(|t| t.as_array())
    else {
        return String::new();
    };
    let best = arr.iter().max_by_key(|t| {
        let w = t.get("width").and_then(|x| x.as_u64()).unwrap_or(0);
        let h = t.get("height").and_then(|x| x.as_u64()).unwrap_or(0);
        w.saturating_mul(h)
    });
    best.and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .map(|u| upscale_cover_url(u, target_size))
        .unwrap_or_default()
}

fn extract_ytm_playlist_header(root: &Value) -> (Option<String>, Option<String>, Option<String>) {
    fn find_header(v: &Value) -> Option<&Value> {
        match v {
            Value::Object(map) => {
                if let Some(editable) = map.get("musicEditablePlaylistDetailHeaderRenderer") {
                    if let Some(inner) = editable.get("header") {
                        if let Some(found) = find_header(inner) {
                            return Some(found);
                        }
                    }
                }
                if let Some(h) = map
                    .get("musicResponsiveHeaderRenderer")
                    .or_else(|| map.get("musicDetailHeaderRenderer"))
                {
                    return Some(h);
                }
                for child in map.values() {
                    if let Some(found) = find_header(child) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Array(arr) => arr.iter().find_map(find_header),
            _ => None,
        }
    }

    let Some(h) = find_header(root) else {
        return (None, None, None);
    };
    let title = h.get("title").map(runs_to_string).filter(|s| !s.is_empty());
    let author = h
        .get("straplineTextOne")
        .map(runs_to_string)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            h.pointer("/facepile/avatarStackViewModel/text/content")
                .and_then(|x| x.as_str())
                .map(str::to_string)
        });
    let cover = {
        let c = extract_best_json_thumb(h, 600);
        if c.is_empty() { None } else { Some(c) }
    };
    (title, author, cover)
}

fn collect_ytm_responsive_tracks(v: &Value, out: &mut Vec<Track>, seen: &mut HashSet<String>) {
    match v {
        Value::Object(map) => {
            if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                if let Some(track) = parse_ytm_responsive_track(item) {
                    // Use videoId + index-friendly uniqueness so playlists with duplicate tracks still keep distinct songs cleanly
                    let key = format!("{}#{}", track.id, out.len());
                    if seen.insert(key) {
                        out.push(track);
                    }
                }
                return;
            }
            for child in map.values() {
                collect_ytm_responsive_tracks(child, out, seen);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_ytm_responsive_tracks(child, out, seen);
            }
        }
        _ => {}
    }
}

fn parse_ytm_responsive_track(item: &Value) -> Option<Track> {
    let video_id = item
        .pointer("/playlistItemData/videoId")
        .or_else(|| item.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
        .or_else(|| item.pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/videoId"))
        .and_then(|x| x.as_str())?
        .to_string();

    if video_id.is_empty() {
        return None;
    }

    let flex = item.get("flexColumns").and_then(|f| f.as_array())?;
    let title = flex
        .first()
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
        .map(runs_to_string)
        .filter(|s| !s.trim().is_empty())?;

    let mut artists: Vec<String> = Vec::new();
    let mut album: Option<String> = None;
    let mut album_id: Option<String> = None;

    if let Some(runs) = flex
        .get(1)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(|r| r.as_array())
    {
        for run in runs {
            let text = run
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .trim();
            if text.is_empty() || text == "•" || text == "·" || text == "," || text == "&" {
                continue;
            }
            let page_type = run
                .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                .and_then(|p| p.as_str())
                .unwrap_or("");
            let browse_id = run
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(|b| b.as_str());

            if page_type == "MUSIC_PAGE_TYPE_ALBUM" {
                album = Some(text.to_string());
                album_id = browse_id.map(str::to_string);
            } else if page_type == "MUSIC_PAGE_TYPE_ARTIST"
                || page_type == "MUSIC_PAGE_TYPE_USER_CHANNEL"
                || artists.is_empty()
            {
                // Skip view counts / durations mixed into subtitle runs
                if parse_duration_text(text).is_none() && !text.ends_with("views") && !text.ends_with("vistas") && !text.ends_with("reproducciones") {
                    artists.push(text.to_string());
                }
            }
        }
    }

    if album.is_none() {
        if let Some(runs) = flex
            .get(2)
            .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
            .and_then(|r| r.as_array())
        {
            if let Some(first) = runs.first() {
                let t = first.get("text").and_then(|x| x.as_str()).unwrap_or("").trim();
                if !t.is_empty() {
                    album = Some(t.to_string());
                    album_id = first
                        .pointer("/navigationEndpoint/browseEndpoint/browseId")
                        .and_then(|b| b.as_str())
                        .map(str::to_string);
                }
            }
        }
    }

    let duration_secs = item
        .pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text")
        .map(runs_to_string)
        .and_then(|s| parse_duration_text(&s));

    let cover_hd = {
        let c = extract_best_json_thumb(item, 800);
        if c.is_empty() {
            format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")
        } else {
            c
        }
    };
    let cover_thumb = {
        let c = extract_best_json_thumb(item, 226);
        if c.is_empty() {
            cover_hd.clone()
        } else {
            c
        }
    };

    let artist = if artists.is_empty() {
        "Artista desconocido".to_string()
    } else {
        artists.join(", ")
    };

    Some(Track {
        id: video_id,
        title,
        artist,
        album,
        album_id,
        duration_secs,
        cover_url_hd: cover_hd,
        cover_url_thumb: cover_thumb,
    })
}

fn find_ytm_continuation_token(v: &Value) -> Option<String> {
    match v {
        Value::Object(map) => {
            if let Some(tok) = v
                .pointer("/nextContinuationData/continuation")
                .or_else(|| v.pointer("/continuationEndpoint/continuationCommand/token"))
                .and_then(|t| t.as_str())
            {
                if !tok.is_empty() {
                    return Some(tok.to_string());
                }
            }
            for child in map.values() {
                if let Some(found) = find_ytm_continuation_token(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(find_ytm_continuation_token),
        _ => None,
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

    #[test]
    fn computes_rfc_sha1_and_parses_editable_ytm_playlist() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");

        let sample = json!({
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicEditablePlaylistDetailHeaderRenderer": {
                                            "header": {
                                                "musicResponsiveHeaderRenderer": {
                                                    "title": { "runs": [{ "text": "Mi Mix Rock" }] },
                                                    "straplineTextOne": { "runs": [{ "text": "Romario" }] }
                                                }
                                            }
                                        }
                                    }]
                                }
                            }
                        }
                    }],
                    "secondaryContents": {
                        "sectionListRenderer": {
                            "contents": [{
                                "musicPlaylistShelfRenderer": {
                                    "contents": [{
                                        "musicResponsiveListItemRenderer": {
                                            "playlistItemData": { "videoId": "vid12345678" },
                                            "flexColumns": [
                                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Cloud Connected" }] } } },
                                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "In Flames" }] } } }
                                            ],
                                            "fixedColumns": [
                                                { "musicResponsiveListItemFixedColumnRenderer": { "text": { "runs": [{ "text": "3:41" }] } } }
                                            ]
                                        }
                                    }]
                                }
                            }]
                        }
                    }
                }
            }
        });

        let (title, author, _) = extract_ytm_playlist_header(&sample);
        assert_eq!(title.as_deref(), Some("Mi Mix Rock"));
        assert_eq!(author.as_deref(), Some("Romario"));

        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        collect_ytm_responsive_tracks(&sample, &mut tracks, &mut seen);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "vid12345678");
        assert_eq!(tracks[0].title, "Cloud Connected");
        assert_eq!(tracks[0].artist, "In Flames");
        assert_eq!(tracks[0].duration_secs, Some(221));
    }
}
