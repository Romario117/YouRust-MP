pub mod compact_players;
pub mod equalizer;
pub mod explore;
pub mod lyrics_panel;
pub mod now_playing;
pub mod settings;
pub mod widgets;

use crate::audio::{AudioEngine, AudioSnapshot};
use crate::bridge::{
    BridgeEvent, CookieBridge, open_extension_folder, open_external_url,
};
use crate::discord::{DiscordRpc, PresenceSnapshot};
use crate::icons::{Icon, paint_icon};
use crate::lyrics::fetch_lyrics;
use crate::models::{
    AccountLibrary, AlbumDetail, AlbumSummary, AppPersistence, DEFAULT_DISCORD_CLIENT_ID,
    DiscoverFeed, LyricsData, PlayerViewMode, PlaylistDetail, PlaylistSummary, RepeatMode,
    SearchFilter, SearchSuggestions, SuggestedItem, TimelineStyle, Track, format_time,
};
use crate::offline::{
    OfflineEntry, OfflineStatus, OfflineStore, download_track_offline, format_bytes,
};
use crate::taskbar::{TaskbarAction, TaskbarControls, TaskbarPlaybackState};
use crate::theme::{DEFAULT_SEED_RGB, MaterialPalette, configure_fonts, extract_seed_color, with_alpha};
use crate::ui::compact_players::{
    CompactPlayerAction, render_micro_widget, render_mini_player,
};
use crate::ui::equalizer::render_equalizer_dialog;
use crate::ui::explore::{
    ExploreAction, LibraryAction, LibraryTab, QueuePageAction, render_explore_view,
    render_library_view, render_queue_page,
};
use crate::ui::lyrics_panel::{
    LyricsViewState, SidePanelAction, SidePanelTab, render_side_panel,
};
use crate::ui::now_playing::{NowPlayingAction, render_now_playing};
use crate::ui::settings::{SettingsAction, render_about_licenses_dialog, render_settings_view};
use crate::ui::widgets::{
    TimelineAudio, m3_icon_button, m3_play_fab, m3_seek_bar, m3_volume_slider, paint_cover_art,
    regular_font, semibold_font, truncate_to_width,
};
use crate::ytm::YtmService;
use egui::{
    Align, Align2, ColorImage, CornerRadius, CursorIcon, Frame, Key, Layout, Margin,
    Panel, Rect, RichText, Sense, Stroke, TextEdit, TextureHandle, TextureOptions, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use rand::Rng;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::runtime::Handle as TokioHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    NowPlaying,
    Explore,
    Library,
    Queue,
    Settings,
}

enum AppEvent {
    DiscoverLoaded(Result<DiscoverFeed, String>),
    SearchLoaded {
        seq: u64,
        query: String,
        filter: SearchFilter,
        result: Result<(Vec<Track>, Vec<AlbumSummary>), String>,
    },
    SuggestionsLoaded {
        seq: u64,
        result: Result<SearchSuggestions, String>,
    },
    AlbumLoaded(Result<AlbumDetail, String>),
    PlaylistProgress(PlaylistDetail),
    PlaylistLoaded(Result<PlaylistDetail, String>),
    RadioLoaded(Result<Vec<Track>, String>),
    SessionChecked(bool),
    YoutubeAuthFinished(Result<(), String>),
    YoutubeLoggedOut,
    Bridge(BridgeEvent),
    AccountLibraryProgress(AccountLibrary),
    AccountLibraryLoaded(Result<AccountLibrary, String>),
    LyricsLoaded {
        track_id: String,
        data: LyricsData,
    },
    OfflineProgress {
        track_id: String,
        progress: f32,
    },
    OfflineFinished {
        track_id: String,
        title: String,
        result: Result<OfflineEntry, String>,
    },
    ImageDecoded {
        url: String,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        seed_rgb: Option<[f32; 3]>,
    },
    ImageFailed(String),
}

pub struct YtmApp {
    rt: TokioHandle,
    ytm: YtmService,
    audio: AudioEngine,
    discord: DiscordRpc,
    taskbar: Option<TaskbarControls>,
    persistence: AppPersistence,

    event_tx: mpsc::Sender<AppEvent>,
    event_rx: mpsc::Receiver<AppEvent>,

    // Material Design 3 theme state
    seed_rgb: [f32; 3],
    current_palette: MaterialPalette,
    target_palette: MaterialPalette,
    palette_applied_once: bool,

    // Navigation & layout
    nav_tab: NavTab,
    library_tab: LibraryTab,
    player_mode: PlayerViewMode,
    mini_show_lyrics: bool,
    micro_show_queue: bool,
    saved_classic_size: Option<Vec2>,
    saved_classic_maximized: bool,
    pending_classic_maximize: bool,
    show_side_panel: bool,
    side_panel_tab: SidePanelTab,
    focus_search_requested: bool,
    show_about_dialog: bool,
    show_eq_dialog: bool,
    eq_dirty_save: bool,

    // Search & discovery
    search_input: String,
    active_query: String,
    search_filter: SearchFilter,
    search_seq: u64,
    search_task: Option<tokio::task::JoinHandle<()>>,
    search_loading: bool,
    search_error: Option<String>,
    search_tracks: Vec<Track>,
    search_albums: Vec<AlbumSummary>,

    // Live search suggestions dropdown (YouTube Music autocomplete + track/album previews)
    search_bar_rect: Rect,
    suggestions_open: bool,
    suggestions_loading: bool,
    suggestions_seq: u64,
    suggestions_task: Option<tokio::task::JoinHandle<()>>,
    suggestions_query_sent: String,
    suggestions_pending_since: Option<Instant>,
    suggestions_data: SearchSuggestions,
    suggestions_selected_idx: Option<usize>,

    discover: Option<DiscoverFeed>,
    discover_loading: bool,

    album_detail: Option<AlbumDetail>,
    album_loading: bool,

    playlist_detail: Option<PlaylistDetail>,
    playlist_loading: bool,
    playlist_error: Option<String>,
    playlist_target_id: Option<String>,
    library_filter: String,
    playlist_filter: String,

    // YouTube account & personal library state
    bridge: CookieBridge,
    show_manual_cookie: bool,
    yt_logged_in: bool,
    yt_auth_busy: bool,
    yt_auth_error: Option<String>,
    account_library: Option<AccountLibrary>,
    account_library_loading: bool,
    cookie_input: String,
    cookie_file_path: String,

    // Discord RPC UI state & last synced snapshot signature
    discord_enabled_ui: bool,
    last_discord_key: Option<(String, bool, i64)>,

    // Playback queue & active track
    queue: Vec<Track>,
    queue_index: Option<usize>,
    current_track: Option<Track>,
    scrubbing_secs: Option<f32>,

    // Lyrics
    lyrics_cache: HashMap<String, LyricsData>,
    lyrics_loading_id: Option<String>,
    lyrics_state: LyricsViewState,

    // Artwork texture cache (bounded LRU for low RAM)
    covers: HashMap<String, TextureHandle>,
    cover_last_used: HashMap<String, u64>,
    cover_use_tick: u64,
    pending_covers: HashSet<String>,
    cover_seeds: HashMap<String, [f32; 3]>,
    image_decode_sem: Arc<tokio::sync::Semaphore>,

    // Offline storage & background download queue
    offline: OfflineStore,
    download_queue: VecDeque<Track>,
    active_downloads: HashMap<String, (String, f32)>,
    download_cancel: Arc<AtomicBool>,

    // Toast notification
    toast: Option<(String, Instant)>,
}

impl YtmApp {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: TokioHandle) -> Self {
        // Cap epaint's initial GlyphAtlas width to 2048 px before any font texture is created.
        cc.egui_ctx
            .input_mut(|i| i.max_texture_side = i.max_texture_side.min(2048));
        configure_fonts(&cc.egui_ctx);

        let persistence = AppPersistence::load();
        let initial_palette = MaterialPalette::from_seed(DEFAULT_SEED_RGB, persistence.dark_mode);
        initial_palette.apply_to_ctx(&cc.egui_ctx);

        let (event_tx, event_rx) = mpsc::channel();
        let audio = AudioEngine::new(persistence.volume, persistence.equalizer.clone());
        let discord = DiscordRpc::new(
            persistence.discord_rpc_enabled,
            DEFAULT_DISCORD_CLIENT_ID.to_string(),
        );
        let taskbar = TaskbarControls::new(cc);
        let discord_enabled_ui = persistence.discord_rpc_enabled;
        let start_mode = persistence.startup_player_mode;
        let ytm = YtmService::new();
        let offline = OfflineStore::load();
        let initial_lib_tab = if offline.len() > 0 {
            LibraryTab::Offline
        } else {
            LibraryTab::Favorites
        };

        let mut app = Self {
            rt,
            ytm,
            audio,
            discord,
            taskbar,
            persistence,
            event_tx,
            event_rx,
            seed_rgb: DEFAULT_SEED_RGB,
            current_palette: initial_palette,
            target_palette: initial_palette,
            palette_applied_once: true,
            nav_tab: NavTab::Explore,
            library_tab: initial_lib_tab,
            player_mode: start_mode,
            mini_show_lyrics: false,
            micro_show_queue: false,
            saved_classic_size: None,
            saved_classic_maximized: false,
            pending_classic_maximize: false,
            show_side_panel: true,
            side_panel_tab: SidePanelTab::Lyrics,
            focus_search_requested: false,
            show_about_dialog: false,
            show_eq_dialog: false,
            eq_dirty_save: false,
            search_input: String::new(),
            active_query: String::new(),
            search_filter: SearchFilter::Songs,
            search_seq: 0,
            search_task: None,
            search_loading: false,
            search_error: None,
            search_tracks: Vec::new(),
            search_albums: Vec::new(),
            search_bar_rect: Rect::NOTHING,
            suggestions_open: false,
            suggestions_loading: false,
            suggestions_seq: 0,
            suggestions_task: None,
            suggestions_query_sent: String::new(),
            suggestions_pending_since: None,
            suggestions_data: SearchSuggestions::default(),
            suggestions_selected_idx: None,
            discover: None,
            discover_loading: false,
            album_detail: None,
            album_loading: false,
            playlist_detail: None,
            playlist_loading: false,
            playlist_error: None,
            playlist_target_id: None,
            library_filter: String::new(),
            playlist_filter: String::new(),
            bridge: CookieBridge::new(),
            show_manual_cookie: false,
            yt_logged_in: false,
            yt_auth_busy: false,
            yt_auth_error: None,
            account_library: None,
            account_library_loading: false,
            cookie_input: String::new(),
            cookie_file_path: String::new(),
            discord_enabled_ui,
            last_discord_key: None,
            queue: Vec::new(),
            queue_index: None,
            current_track: None,
            scrubbing_secs: None,
            lyrics_cache: HashMap::new(),
            lyrics_loading_id: None,
            lyrics_state: LyricsViewState::new(),
            covers: HashMap::new(),
            cover_last_used: HashMap::new(),
            cover_use_tick: 0,
            pending_covers: HashSet::new(),
            cover_seeds: HashMap::new(),
            image_decode_sem: Arc::new(tokio::sync::Semaphore::new(2)),
            offline,
            download_queue: VecDeque::new(),
            active_downloads: HashMap::new(),
            download_cancel: Arc::new(AtomicBool::new(false)),
            toast: None,
        };

        // Load YouTube Music Discover & check saved YouTube account session on startup
        app.load_discover(cc.egui_ctx.clone());
        app.check_saved_session(cc.egui_ctx.clone());
        app
    }

    fn check_saved_session(&self, ctx: egui::Context) {
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let valid = ytm.check_session().await.unwrap_or(false);
            let _ = tx.send(AppEvent::SessionChecked(valid));
            ctx.request_repaint();
        });
    }

    fn connect_youtube_cookies(&mut self, raw: String, ctx: egui::Context) {
        self.yt_auth_busy = true;
        self.yt_auth_error = None;
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let res = ytm.login_with_cookies(raw).await.map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::YoutubeAuthFinished(res));
            ctx.request_repaint();
        });
    }

    fn logout_youtube(&mut self, ctx: egui::Context) {
        self.bridge.stop();
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let _ = ytm.logout().await;
            let _ = tx.send(AppEvent::YoutubeLoggedOut);
            ctx.request_repaint();
        });
    }

    fn start_browser_bridge(&mut self, ctx: egui::Context) {
        self.yt_auth_error = None;
        let tx = self.event_tx.clone();
        let ytm = self.ytm.clone();
        let rt = self.rt.clone();
        match self.bridge.start(ytm, rt, move |ev| {
            let _ = tx.send(AppEvent::Bridge(ev));
            ctx.request_repaint();
        }) {
            Ok(port) => {
                self.show_toast(format!(
                    "Esperando clic en la extensión del navegador (puerto {port})"
                ));
            }
            Err(e) => {
                self.yt_auth_error = Some(e);
            }
        }
    }

    fn load_account_library(&mut self, ctx: egui::Context) {
        if self.account_library_loading {
            return;
        }
        self.account_library_loading = true;
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        let tx_prog = tx.clone();
        let ctx_prog = ctx.clone();
        self.rt.spawn(async move {
            let res = ytm
                .fetch_account_library_progressive(move |partial| {
                    let _ = tx_prog.send(AppEvent::AccountLibraryProgress(partial));
                    ctx_prog.request_repaint();
                })
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::AccountLibraryLoaded(res));
            ctx.request_repaint();
        });
    }

    fn open_playlist(&mut self, playlist_id: String, ctx: egui::Context) {
        self.nav_tab = NavTab::Library;
        self.playlist_loading = true;
        self.playlist_detail = None;
        self.playlist_error = None;
        self.playlist_target_id = Some(playlist_id.clone());
        self.playlist_filter.clear();
        let summary_hint = self.account_library.as_ref().and_then(|lib| {
            lib.playlists
                .iter()
                .find(|p| p.id == playlist_id)
                .cloned()
        });
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        let tx_prog = tx.clone();
        let ctx_prog = ctx.clone();
        let authed = self.yt_logged_in;
        self.rt.spawn(async move {
            let res = ytm
                .playlist_detail_progressive(playlist_id, summary_hint, authed, move |partial| {
                    let _ = tx_prog.send(AppEvent::PlaylistProgress(partial));
                    ctx_prog.request_repaint();
                })
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::PlaylistLoaded(res));
            ctx.request_repaint();
        });
    }

    fn sync_discord_presence(&mut self, audio: &AudioSnapshot, force: bool) {
        if !self.persistence.discord_rpc_enabled {
            return;
        }
        let Some(track) = &self.current_track else {
            if self.last_discord_key.take().is_some() {
                self.discord.update_presence(None);
            }
            return;
        };

        let dur = audio
            .duration_secs
            .max(track.duration_secs.unwrap_or(0) as f32);
        // Compute expected epoch start bucket (stable unless user seeks or switches track/play state)
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let est_start = if audio.is_playing {
            now_secs - audio.position_secs.floor() as i64
        } else {
            0
        };

        let should_push = force
            || match &self.last_discord_key {
                None => true,
                Some((prev_id, prev_playing, prev_start)) => {
                    prev_id != &track.id
                        || *prev_playing != audio.is_playing
                        || (audio.is_playing && (est_start - *prev_start).abs() >= 3)
                }
            };

        if should_push {
            self.last_discord_key = Some((track.id.clone(), audio.is_playing, est_start));
            self.discord.update_presence(Some(PresenceSnapshot {
                track: track.clone(),
                is_playing: audio.is_playing,
                position_secs: audio.position_secs,
                duration_secs: dur,
            }));
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn refresh_target_palette(&mut self) {
        let seed = if self.persistence.dynamic_theme {
            self.seed_rgb
        } else {
            DEFAULT_SEED_RGB
        };
        self.target_palette = MaterialPalette::from_seed(seed, self.persistence.dark_mode);
    }

    fn load_discover(&mut self, ctx: egui::Context) {
        if self.discover_loading {
            return;
        }
        self.discover_loading = true;
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let res = ytm.discover_feed().await.map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::DiscoverLoaded(res));
            ctx.request_repaint();
        });
    }

    fn dismiss_suggestions(&mut self) {
        if let Some(handle) = self.suggestions_task.take() {
            handle.abort();
        }
        self.suggestions_open = false;
        self.suggestions_loading = false;
        self.suggestions_pending_since = None;
        self.suggestions_selected_idx = None;
        self.suggestions_data = SearchSuggestions::default();
        self.suggestions_query_sent.clear();
    }

    fn fetch_search_suggestions(&mut self, query: String, ctx: egui::Context) {
        let trimmed = query.trim().to_string();
        if trimmed.chars().count() < 2 {
            self.dismiss_suggestions();
            return;
        }
        if trimmed == self.suggestions_query_sent && !self.suggestions_data.is_empty() {
            return;
        }
        if let Some(handle) = self.suggestions_task.take() {
            handle.abort();
        }
        self.suggestions_seq += 1;
        let seq = self.suggestions_seq;
        self.suggestions_loading = true;
        self.suggestions_query_sent = trimmed.clone();

        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.suggestions_task = Some(self.rt.spawn(async move {
            let result = ytm
                .search_suggestions(trimmed)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::SuggestionsLoaded { seq, result });
            ctx.request_repaint();
        }));
    }

    fn run_search(&mut self, query: String, filter: SearchFilter, ctx: egui::Context) {
        let trimmed = query.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.dismiss_suggestions();
        if let Some(handle) = self.search_task.take() {
            handle.abort();
        }
        self.search_input = trimmed.clone();
        self.active_query = trimmed.clone();
        self.search_filter = filter;
        self.album_detail = None;
        self.album_loading = false;
        self.nav_tab = NavTab::Explore;
        self.search_seq += 1;
        let seq = self.search_seq;
        self.search_loading = true;
        self.search_error = None;

        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.search_task = Some(self.rt.spawn(async move {
            let result = ytm.search(trimmed.clone(), filter).await.map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::SearchLoaded {
                seq,
                query: trimmed,
                filter,
                result,
            });
            ctx.request_repaint();
        }));
    }

    fn open_album(&mut self, album_id: String, ctx: egui::Context) {
        self.nav_tab = NavTab::Explore;
        self.album_loading = true;
        self.album_detail = None;
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let res = ytm.album_detail(album_id).await.map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::AlbumLoaded(res));
            ctx.request_repaint();
        });
    }

    fn generate_radio(&mut self, track: &Track, ctx: egui::Context) {
        self.show_toast(format!("Generando Radio Mix basada en «{}»…", track.title));
        let vid = track.id.clone();
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let res = ytm.radio_tracks(vid).await.map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::RadioLoaded(res));
            ctx.request_repaint();
        });
    }

    fn play_track_list(
        &mut self,
        tracks: Vec<Track>,
        index: usize,
        enable_shuffle: bool,
        switch_to_now_playing: bool,
        ctx: &egui::Context,
    ) {
        if tracks.is_empty() {
            return;
        }
        let idx = if enable_shuffle && tracks.len() > 1 {
            rand::rng().random_range(0..tracks.len())
        } else {
            index.min(tracks.len() - 1)
        };
        self.queue = tracks;
        self.queue_index = Some(idx);
        if enable_shuffle {
            self.persistence.shuffle = true;
            self.persistence.save();
        }
        if switch_to_now_playing {
            self.nav_tab = NavTab::NowPlaying;
        }
        let track = self.queue[idx].clone();
        self.start_track_playback(track, ctx);
    }

    fn offline_status_for(&self, track_id: &str) -> OfflineStatus {
        if self.offline.is_saved(track_id) {
            OfflineStatus::Saved
        } else if let Some((_, p)) = self.active_downloads.get(track_id) {
            OfflineStatus::Downloading(*p)
        } else if self.download_queue.iter().any(|t| t.id == track_id) {
            OfflineStatus::Queued
        } else {
            OfflineStatus::NotSaved
        }
    }

    fn toggle_track_offline(&mut self, track: Track, ctx: &egui::Context) {
        if self.offline.is_saved(&track.id) {
            match self.offline.remove(&track.id) {
                Ok(true) => {
                    self.show_toast(format!("Eliminada de Offline: {}", track.title));
                }
                Ok(false) => {}
                Err(e) => {
                    self.show_toast(format!("No se pudo eliminar: {e}"));
                }
            }
            return;
        }
        self.enqueue_offline_tracks(vec![track], ctx);
    }

    fn enqueue_offline_tracks(&mut self, tracks: Vec<Track>, ctx: &egui::Context) {
        self.download_cancel.store(false, Ordering::SeqCst);
        let mut added = 0usize;
        for t in tracks {
            if self.offline.is_saved(&t.id)
                || self.active_downloads.contains_key(&t.id)
                || self.download_queue.iter().any(|q| q.id == t.id)
            {
                continue;
            }
            self.download_queue.push_back(t);
            added += 1;
        }
        if added == 0 {
            self.show_toast("Esas canciones ya están guardadas o en descarga.");
        } else if added == 1 {
            if let Some(last) = self.download_queue.back() {
                self.show_toast(format!("Descargando offline: {}", last.title));
            }
        } else {
            self.show_toast(format!("+{added} canciones en cola de descarga offline"));
        }
        self.pump_offline_downloads(ctx);
    }

    fn cancel_offline_downloads(&mut self) {
        self.download_cancel.store(true, Ordering::SeqCst);
        self.download_queue.clear();
        self.active_downloads.clear();
        self.show_toast("Descargas offline canceladas");
    }

    fn pump_offline_downloads(&mut self, ctx: &egui::Context) {
        const MAX_CONCURRENT: usize = 2;
        while self.active_downloads.len() < MAX_CONCURRENT {
            let Some(track) = self.download_queue.pop_front() else {
                break;
            };
            if self.offline.is_saved(&track.id) {
                continue;
            }
            let tid = track.id.clone();
            let title = track.title.clone();
            self.active_downloads.insert(tid.clone(), (title.clone(), 0.01));

            let ytm = self.ytm.clone();
            let tx = self.event_tx.clone();
            let tx_prog = tx.clone();
            let tid_prog = tid.clone();
            let ctx_prog = ctx.clone();
            let ctx_done = ctx.clone();
            let cancel = Arc::clone(&self.download_cancel);

            self.rt.spawn(async move {
                let res = download_track_offline(track, ytm, cancel, move |progress| {
                    let _ = tx_prog.send(AppEvent::OfflineProgress {
                        track_id: tid_prog.clone(),
                        progress,
                    });
                    ctx_prog.request_repaint();
                })
                .await
                .map_err(|e| e.to_string());

                let _ = tx.send(AppEvent::OfflineFinished {
                    track_id: tid,
                    title,
                    result: res,
                });
                ctx_done.request_repaint();
            });
        }
    }

    fn active_downloads_summary(&self) -> Option<String> {
        let active_n = self.active_downloads.len();
        let queued_n = self.download_queue.len();
        if active_n == 0 && queued_n == 0 {
            return None;
        }
        if let Some((_, (title, prog))) = self.active_downloads.iter().next() {
            let pct = (*prog * 100.0).round() as u32;
            let rest = (active_n + queued_n).saturating_sub(1);
            if rest > 0 {
                Some(format!(
                    "Descargando offline: «{title}» ({pct}%) · +{rest} pendiente(s)"
                ))
            } else {
                Some(format!("Descargando offline: «{title}» ({pct}%)"))
            }
        } else {
            Some(format!("Preparando {queued_n} descarga(s) offline…"))
        }
    }

    fn start_track_playback(&mut self, track: Track, ctx: &egui::Context) {
        let track_id = track.id.clone();
        self.current_track = Some(track.clone());
        self.scrubbing_secs = None;
        self.persistence.record_recent(&track);

        // Request HD artwork and apply dynamic Material You seed if cached
        if let Some(&cached_seed) = self.cover_seeds.get(&track.cover_url_hd) {
            self.seed_rgb = cached_seed;
            self.refresh_target_palette();
        }
        self.request_image(&track.cover_url_hd, true, ctx);
        if track.cover_url_thumb != track.cover_url_hd {
            self.request_image(&track.cover_url_thumb, false, ctx);
        }

        // Load lyrics (offline-first, then async network fallback)
        if !self.lyrics_cache.contains_key(&track_id) {
            self.request_lyrics(track.clone(), ctx.clone());
        } else {
            self.lyrics_loading_id = None;
        }

        // Offline-first playback: if the track is downloaded locally, play directly from disk!
        let expected_dur = track.duration_secs.map(|d| d as f32);
        let gen_id = self.audio.begin_loading(expected_dur);

        if let Some((local_path, entry)) = self.offline.audio_path(&track_id) {
            let loader = self.audio.clone_loader();
            loader.start_local_file(
                &self.rt,
                gen_id,
                local_path,
                entry.format_hint,
                entry.codec_label,
                entry.duration_secs.or(expected_dur),
            );
            return;
        }

        // Otherwise resolve YouTube Music audio stream & start native Rodio streaming
        let ytm = self.ytm.clone();
        let rt_handle = self.rt.clone();
        let ctx_clone = ctx.clone();

        let (stream_tx, stream_rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = ytm.resolve_audio_stream(&track_id).await;
            let _ = stream_tx.send(res);
            ctx_clone.request_repaint();
        });

        self.spawn_stream_bridge(gen_id, expected_dur, stream_rx, rt_handle, ctx.clone());
    }

    fn spawn_stream_bridge(
        &self,
        gen_id: u64,
        expected_dur: Option<f32>,
        rx: tokio::sync::oneshot::Receiver<anyhow::Result<crate::models::AudioStreamInfo>>,
        rt: TokioHandle,
        ctx: egui::Context,
    ) {
        // Clone audio handles indirectly through a helper task? Instead, AudioEngine methods are
        // lightweight; let's expose a small cloneable loader or resolve + load directly!
        // Even cleaner: poll in AudioEngine::resolve_and_play! Let's call audio.start_stream once resolved.
        let loader = self.audio.clone_loader();
        rt.clone().spawn(async move {
            if let Ok(result) = rx.await {
                match result {
                    Ok(info) => {
                        loader.start_stream(&rt, gen_id, info, expected_dur);
                    }
                    Err(e) => {
                        loader.set_load_error(gen_id, e.to_string());
                    }
                }
                ctx.request_repaint();
            }
        });
    }

    fn touch_cover(&mut self, url: &str) {
        self.cover_use_tick = self.cover_use_tick.wrapping_add(1);
        self.cover_last_used.insert(url.to_string(), self.cover_use_tick);
    }

    fn evict_covers_lru(&mut self) {
        const MAX_CACHED_COVERS: usize = 40;
        if self.covers.len() <= MAX_CACHED_COVERS {
            return;
        }
        let keep_hd = self
            .current_track
            .as_ref()
            .map(|t| t.cover_url_hd.as_str())
            .unwrap_or("");
        let keep_th = self
            .current_track
            .as_ref()
            .map(|t| t.cover_url_thumb.as_str())
            .unwrap_or("");

        let mut victims: Vec<(String, u64)> = self
            .covers
            .keys()
            .filter(|k| k.as_str() != keep_hd && k.as_str() != keep_th)
            .map(|k| (k.clone(), self.cover_last_used.get(k).copied().unwrap_or(0)))
            .collect();
        victims.sort_unstable_by_key(|(_, ts)| *ts);

        let to_remove = self.covers.len().saturating_sub(MAX_CACHED_COVERS);
        for (url, _) in victims.into_iter().take(to_remove) {
            self.covers.remove(&url);
            self.cover_last_used.remove(&url);
        }
    }

    fn insert_lyrics_bounded(&mut self, track_id: String, data: LyricsData) {
        const MAX_CACHED_LYRICS: usize = 16;
        if self.lyrics_cache.len() >= MAX_CACHED_LYRICS && !self.lyrics_cache.contains_key(&track_id)
        {
            let keep_id = self.current_track.as_ref().map(|t| t.id.as_str());
            if let Some(evict_key) = self
                .lyrics_cache
                .keys()
                .find(|k| Some(k.as_str()) != keep_id)
                .cloned()
            {
                self.lyrics_cache.remove(&evict_key);
            }
        }
        self.lyrics_cache.insert(track_id, data);
    }

    fn target_cover_max_dim(url: &str, compute_seed: bool) -> u32 {
        if compute_seed {
            480
        } else if url.contains("=w512")
            || url.contains("=w600")
            || url.contains("=s512")
            || url.contains("=s600")
        {
            200
        } else {
            96
        }
    }

    fn request_lyrics(&mut self, track: Track, ctx: egui::Context) {
        let tid = track.id.clone();
        // Offline-first lyrics lookup (works in airplane mode)
        if let Some(local_lyrics) = self.offline.read_lyrics(&tid) {
            self.lyrics_loading_id = None;
            self.insert_lyrics_bounded(tid, local_lyrics);
            return;
        }
        self.lyrics_loading_id = Some(tid.clone());
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let data = fetch_lyrics(&ytm, &track).await;
            let _ = tx.send(AppEvent::LyricsLoaded {
                track_id: tid,
                data,
            });
            ctx.request_repaint();
        });
    }

    fn request_image(&mut self, url: &str, compute_seed: bool, ctx: &egui::Context) {
        if url.is_empty() {
            return;
        }
        if self.covers.contains_key(url) {
            self.touch_cover(url);
            return;
        }
        if self.pending_covers.contains(url) {
            return;
        }
        let max_dim = Self::target_cover_max_dim(url, compute_seed);
        // Offline-first cover lookup: load directly from disk if this track is saved offline
        if let Some(local_cover_path) = self.offline.cover_path_for_url(url) {
            self.pending_covers.insert(url.to_string());
            let url_owned = url.to_string();
            let tx = self.event_tx.clone();
            let ctx_clone = ctx.clone();
            let decode_sem = Arc::clone(&self.image_decode_sem);
            self.rt.spawn(async move {
                let _permit = decode_sem.acquire_owned().await.ok();
                let decoded = tokio::task::spawn_blocking(move || {
                    let bytes = std::fs::read(&local_cover_path).ok()?;
                    let img = image::load_from_memory(&bytes).ok()?;
                    let img = if img.width().max(img.height()) > max_dim {
                        img.thumbnail(max_dim, max_dim)
                    } else {
                        img
                    };
                    let rgba_img = img.to_rgba8();
                    let w = rgba_img.width() as usize;
                    let h = rgba_img.height() as usize;
                    let raw = rgba_img.into_raw();
                    let seed = if compute_seed {
                        Some(extract_seed_color(&raw, w, h))
                    } else {
                        None
                    };
                    Some((w, h, raw, seed))
                })
                .await
                .ok()
                .flatten();

                if let Some((width, height, rgba, seed_rgb)) = decoded {
                    let _ = tx.send(AppEvent::ImageDecoded {
                        url: url_owned,
                        width,
                        height,
                        rgba,
                        seed_rgb,
                    });
                } else {
                    let _ = tx.send(AppEvent::ImageFailed(url_owned));
                }
                ctx_clone.request_repaint();
            });
            return;
        }
        // Throttle non-critical thumbnail fetches so fast scrolling/searching stays low-RAM
        if !compute_seed && self.pending_covers.len() >= 6 {
            return;
        }

        self.pending_covers.insert(url.to_string());
        let url_owned = url.to_string();
        let ytm = self.ytm.clone();
        let tx = self.event_tx.clone();
        let ctx_clone = ctx.clone();
        let decode_sem = Arc::clone(&self.image_decode_sem);

        self.rt.spawn(async move {
            match ytm.fetch_image_bytes(&url_owned).await {
                Ok(bytes) => {
                    let _permit = decode_sem.acquire_owned().await.ok();
                    let decoded = tokio::task::spawn_blocking(move || {
                        let img = image::load_from_memory(&bytes).ok()?;
                        let img = if img.width().max(img.height()) > max_dim {
                            img.thumbnail(max_dim, max_dim)
                        } else {
                            img
                        };
                        let rgba_img = img.to_rgba8();
                        let w = rgba_img.width() as usize;
                        let h = rgba_img.height() as usize;
                        let raw = rgba_img.into_raw();
                        let seed = if compute_seed {
                            Some(extract_seed_color(&raw, w, h))
                        } else {
                            None
                        };
                        Some((w, h, raw, seed))
                    })
                    .await
                    .ok()
                    .flatten();

                    if let Some((width, height, rgba, seed_rgb)) = decoded {
                        let _ = tx.send(AppEvent::ImageDecoded {
                            url: url_owned,
                            width,
                            height,
                            rgba,
                            seed_rgb,
                        });
                    } else {
                        let _ = tx.send(AppEvent::ImageFailed(url_owned));
                    }
                }
                Err(_) => {
                    let _ = tx.send(AppEvent::ImageFailed(url_owned));
                }
            }
            ctx_clone.request_repaint();
        });
    }

    fn prefetch_track_covers(&mut self, tracks: &[Track], ctx: &egui::Context) {
        for t in tracks.iter().take(12) {
            self.request_image(&t.cover_url_thumb, false, ctx);
        }
    }

    fn prefetch_album_covers(&mut self, albums: &[AlbumSummary], ctx: &egui::Context) {
        for a in albums.iter().take(10) {
            self.request_image(&a.cover_url, false, ctx);
        }
    }

    fn prefetch_playlist_covers(&mut self, playlists: &[PlaylistSummary], ctx: &egui::Context) {
        for p in playlists.iter().take(12) {
            self.request_image(&p.cover_url, false, ctx);
        }
    }

    fn play_next(&mut self, from_track_end: bool, ctx: &egui::Context) {
        if self.persistence.repeat_mode == RepeatMode::One && from_track_end {
            if let Some(curr) = self.current_track.clone() {
                self.start_track_playback(curr, ctx);
                return;
            }
        }
        if self.queue.is_empty() {
            return;
        }
        let next_idx = if self.persistence.shuffle && self.queue.len() > 1 {
            let mut rng = rand::rng();
            let curr = self.queue_index.unwrap_or(0);
            let mut candidate = rng.random_range(0..self.queue.len());
            if candidate == curr {
                candidate = (candidate + 1) % self.queue.len();
            }
            Some(candidate)
        } else {
            match self.queue_index {
                Some(i) if i + 1 < self.queue.len() => Some(i + 1),
                Some(_) if self.persistence.repeat_mode == RepeatMode::All || !from_track_end => {
                    Some(0)
                }
                None => Some(0),
                _ => None,
            }
        };

        if let Some(idx) = next_idx {
            self.queue_index = Some(idx);
            let track = self.queue[idx].clone();
            self.start_track_playback(track, ctx);
        }
    }

    fn current_taskbar_state(&self, audio: &AudioSnapshot) -> TaskbarPlaybackState {
        let has_track = self.current_track.is_some() || audio.has_track;
        let is_favorite = self
            .current_track
            .as_ref()
            .is_some_and(|t| self.persistence.is_favorite(&t.id));
        TaskbarPlaybackState {
            has_track,
            is_playing: audio.is_playing,
            is_favorite,
            can_skip: !self.queue.is_empty(),
        }
    }

    fn handle_taskbar_controls(&mut self, audio: &AudioSnapshot, ctx: &egui::Context) {
        let state = self.current_taskbar_state(audio);
        let actions = match self.taskbar.as_mut() {
            Some(tb) => tb.drain_actions(state),
            None => return,
        };

        let mut triggered = false;
        for action in actions {
            triggered = true;
            match action {
                TaskbarAction::ToggleFavorite => {
                    if let Some(track) = self.current_track.clone() {
                        let added = self.persistence.toggle_favorite(&track);
                        self.show_toast(if added {
                            "Guardada en favoritos"
                        } else {
                            "Quitada de favoritos"
                        });
                    }
                }
                TaskbarAction::Previous => self.play_prev(audio, ctx),
                TaskbarAction::TogglePlay => {
                    if audio.has_track {
                        self.audio.toggle_play();
                    }
                }
                TaskbarAction::Next => self.play_next(false, ctx),
            }
        }

        self.sync_taskbar_controls(audio);
        if triggered {
            // Wake the UI loop shortly so async audio play/pause state updates
            // immediately reflect on the taskbar buttons even when minimized.
            ctx.request_repaint_after(Duration::from_millis(60));
        } else if self
            .taskbar
            .as_ref()
            .is_some_and(TaskbarControls::needs_fallback_wakeup)
        {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }

    fn sync_taskbar_controls(&mut self, audio: &AudioSnapshot) {
        let state = self.current_taskbar_state(audio);
        if let Some(tb) = self.taskbar.as_mut() {
            tb.sync(state);
        }
    }

    fn play_prev(&mut self, audio: &AudioSnapshot, ctx: &egui::Context) {
        // Standard player UX: if >3.5s into a song, restart current song first
        if audio.position_secs > 3.5 && audio.has_track {
            self.audio.seek(0.0);
            return;
        }
        if self.queue.is_empty() {
            return;
        }
        let prev_idx = match self.queue_index {
            Some(0) => self.queue.len() - 1,
            Some(i) => i - 1,
            None => 0,
        };
        self.queue_index = Some(prev_idx);
        let track = self.queue[prev_idx].clone();
        self.start_track_playback(track, ctx);
    }

    fn process_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                AppEvent::DiscoverLoaded(res) => {
                    self.discover_loading = false;
                    match res {
                        Ok(feed) => {
                            self.prefetch_track_covers(&feed.tracks, ctx);
                            self.prefetch_album_covers(&feed.albums, ctx);
                            self.discover = Some(feed);
                        }
                        Err(_) => {
                            // If launched completely offline and we have saved tracks, open Offline library automatically
                            if self.offline.len() > 0
                                && self.nav_tab == NavTab::Explore
                                && self.current_track.is_none()
                            {
                                self.nav_tab = NavTab::Library;
                                self.library_tab = LibraryTab::Offline;
                                self.show_toast("Sin conexión — mostrando tus canciones Offline");
                            }
                        }
                    }
                }
                AppEvent::SearchLoaded {
                    seq,
                    query,
                    filter,
                    result,
                } => {
                    if seq != self.search_seq {
                        continue;
                    }
                    self.search_loading = false;
                    self.active_query = query;
                    self.search_filter = filter;
                    match result {
                        Ok((tracks, albums)) => {
                            self.prefetch_track_covers(&tracks, ctx);
                            self.prefetch_album_covers(&albums, ctx);
                            self.search_tracks = tracks;
                            self.search_albums = albums;
                            self.search_error = None;
                        }
                        Err(err) => {
                            self.search_error = Some(err);
                        }
                    }
                }
                AppEvent::SuggestionsLoaded { seq, result } => {
                    if seq != self.suggestions_seq {
                        continue;
                    }
                    self.suggestions_loading = false;
                    if !self.suggestions_open || self.search_input.trim().chars().count() < 2 {
                        continue;
                    }
                    if let Ok(data) = result {
                        for item in &data.items {
                            match item {
                                SuggestedItem::Track(t) => {
                                    self.request_image(&t.cover_url_thumb, false, ctx);
                                }
                                SuggestedItem::Album(a) => {
                                    self.request_image(&a.cover_url, false, ctx);
                                }
                                SuggestedItem::Artist { cover_url, .. } => {
                                    self.request_image(cover_url, false, ctx);
                                }
                                SuggestedItem::Playlist(p) => {
                                    self.request_image(&p.cover_url, false, ctx);
                                }
                            }
                        }
                        self.suggestions_data = data;
                        self.suggestions_selected_idx = None;
                    }
                }
                AppEvent::AlbumLoaded(res) => {
                    self.album_loading = false;
                    match res {
                        Ok(detail) => {
                            self.request_image(&detail.summary.cover_url, false, ctx);
                            self.prefetch_track_covers(&detail.tracks, ctx);
                            self.album_detail = Some(detail);
                        }
                        Err(e) => {
                            self.show_toast(format!("Error al cargar álbum: {e}"));
                        }
                    }
                }
                AppEvent::PlaylistProgress(detail) => {
                    self.request_image(&detail.summary.cover_url, false, ctx);
                    if self.playlist_detail.is_none() {
                        self.prefetch_track_covers(&detail.tracks, ctx);
                    }
                    self.playlist_detail = Some(detail);
                }
                AppEvent::PlaylistLoaded(res) => {
                    self.playlist_loading = false;
                    match res {
                        Ok(detail) => {
                            self.playlist_error = None;
                            self.request_image(&detail.summary.cover_url, false, ctx);
                            if self.playlist_detail.is_none() {
                                self.prefetch_track_covers(&detail.tracks, ctx);
                            }
                            self.playlist_detail = Some(detail);
                        }
                        Err(e) => {
                            self.playlist_error = Some(format!("No se pudo cargar la playlist: {e}"));
                            self.show_toast(format!("Error al cargar playlist: {e}"));
                        }
                    }
                }
                AppEvent::SessionChecked(valid) => {
                    self.yt_logged_in = valid;
                    if valid {
                        self.library_tab = LibraryTab::YtLiked;
                        self.load_account_library(ctx.clone());
                    }
                }
                AppEvent::YoutubeAuthFinished(res) => {
                    self.yt_auth_busy = false;
                    match res {
                        Ok(()) => {
                            self.bridge.stop();
                            self.yt_logged_in = true;
                            self.yt_auth_error = None;
                            self.cookie_input.clear();
                            self.library_tab = LibraryTab::YtLiked;
                            self.show_toast("Sesión de YouTube Music conectada");
                            self.load_account_library(ctx.clone());
                        }
                        Err(e) => {
                            self.yt_logged_in = false;
                            self.yt_auth_error = Some(e);
                        }
                    }
                }
                AppEvent::Bridge(ev) => match ev {
                    BridgeEvent::Validating => {
                        self.yt_auth_busy = true;
                        self.yt_auth_error = None;
                    }
                    BridgeEvent::Connected => {
                        self.yt_auth_busy = false;
                        self.bridge.stop();
                        self.yt_logged_in = true;
                        self.yt_auth_error = None;
                        self.cookie_input.clear();
                        self.library_tab = LibraryTab::YtLiked;
                        self.show_toast("¡Sesión conectada automáticamente desde tu navegador!");
                        self.load_account_library(ctx.clone());
                    }
                    BridgeEvent::ValidationError(msg) => {
                        self.yt_auth_busy = false;
                        self.yt_auth_error = Some(msg);
                    }
                    BridgeEvent::Stopped(reason) => {
                        self.yt_auth_busy = false;
                        self.bridge.stop();
                        if let Some(msg) = reason {
                            self.show_toast(msg);
                        }
                    }
                },
                AppEvent::YoutubeLoggedOut => {
                    self.yt_logged_in = false;
                    self.account_library = None;
                    self.playlist_detail = None;
                    self.library_tab = LibraryTab::Favorites;
                    self.show_toast("Sesión de YouTube cerrada");
                }
                AppEvent::AccountLibraryProgress(lib) => {
                    if self.account_library.is_none() {
                        self.prefetch_track_covers(&lib.liked_tracks, ctx);
                        self.prefetch_playlist_covers(&lib.playlists, ctx);
                        self.prefetch_album_covers(&lib.saved_albums, ctx);
                        self.prefetch_track_covers(&lib.history, ctx);
                    }
                    self.account_library = Some(lib);
                }
                AppEvent::AccountLibraryLoaded(res) => {
                    self.account_library_loading = false;
                    match res {
                        Ok(lib) => {
                            self.prefetch_playlist_covers(&lib.playlists, ctx);
                            self.prefetch_album_covers(&lib.saved_albums, ctx);
                            let total_liked = lib.liked_tracks.len();
                            self.account_library = Some(lib);
                            self.yt_auth_error = None;
                            if total_liked > 100 {
                                self.show_toast(format!(
                                    "Biblioteca completa cargada ({total_liked} Me gusta)"
                                ));
                            }
                        }
                        Err(e) => {
                            self.yt_auth_error = Some(e);
                        }
                    }
                }
                AppEvent::RadioLoaded(res) => match res {
                    Ok(tracks) => {
                        let count = tracks.len();
                        self.prefetch_track_covers(&tracks, ctx);
                        let existing: HashSet<String> =
                            self.queue.iter().map(|t| t.id.clone()).collect();
                        let mut added = 0usize;
                        for t in tracks {
                            if !existing.contains(&t.id) {
                                self.queue.push(t);
                                added += 1;
                            }
                        }
                        if count == 0 {
                            self.show_toast("No se encontraron pistas relacionadas para Radio.");
                        } else {
                            self.show_toast(format!("+{added} canciones añadidas desde Radio Mix"));
                        }
                    }
                    Err(e) => {
                        self.show_toast(format!("Error generando Radio: {e}"));
                    }
                },
                AppEvent::LyricsLoaded { track_id, data } => {
                    if self.lyrics_loading_id.as_deref() == Some(track_id.as_str()) {
                        self.lyrics_loading_id = None;
                    }
                    self.insert_lyrics_bounded(track_id, data);
                }
                AppEvent::OfflineProgress { track_id, progress } => {
                    if let Some(entry) = self.active_downloads.get_mut(&track_id) {
                        entry.1 = progress;
                    }
                }
                AppEvent::OfflineFinished {
                    track_id,
                    title,
                    result,
                } => {
                    self.active_downloads.remove(&track_id);
                    match result {
                        Ok(entry) => {
                            let sz = format_bytes(entry.size_bytes);
                            self.offline.upsert(entry);
                            if self.active_downloads.is_empty() && self.download_queue.is_empty() {
                                self.show_toast(format!("Guardada offline: «{title}» ({sz})"));
                            }
                        }
                        Err(e) => {
                            if !self.download_cancel.load(Ordering::Relaxed) {
                                self.show_toast(format!("Error descargando «{title}»: {e}"));
                            }
                        }
                    }
                    self.pump_offline_downloads(ctx);
                }
                AppEvent::ImageDecoded {
                    url,
                    width,
                    height,
                    rgba,
                    seed_rgb,
                } => {
                    self.pending_covers.remove(&url);
                    let image = ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    let tex = ctx.load_texture(
                        format!("cover_{url}"),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.covers.insert(url.clone(), tex);
                    self.touch_cover(&url);
                    self.evict_covers_lru();

                    if let Some(seed) = seed_rgb {
                        const MAX_CACHED_SEEDS: usize = 120;
                        if self.cover_seeds.len() >= MAX_CACHED_SEEDS
                            && !self.cover_seeds.contains_key(&url)
                        {
                            let keep_hd = self
                                .current_track
                                .as_ref()
                                .map(|t| t.cover_url_hd.as_str());
                            if let Some(evict_k) = self
                                .cover_seeds
                                .keys()
                                .find(|k| Some(k.as_str()) != keep_hd)
                                .cloned()
                            {
                                self.cover_seeds.remove(&evict_k);
                            }
                        }
                        self.cover_seeds.insert(url.clone(), seed);
                        if self
                            .current_track
                            .as_ref()
                            .is_some_and(|t| t.cover_url_hd == url)
                        {
                            self.seed_rgb = seed;
                            self.refresh_target_palette();
                        }
                    }
                }
                AppEvent::ImageFailed(url) => {
                    self.pending_covers.remove(&url);
                }
            }
        }
    }

    fn apply_compact_window_bounds(&self, target: Vec2, growing: bool, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        if growing {
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(target));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(target));
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(target));
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(target));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::EnableButtons {
            close: true,
            minimized: true,
            maximize: false,
        });
        let level = if self.persistence.compact_always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    }

    fn current_compact_size(&self) -> Vec2 {
        match self.player_mode {
            PlayerViewMode::Mini => {
                if self.mini_show_lyrics {
                    Vec2::from(PlayerViewMode::Mini.expanded_size())
                } else {
                    Vec2::from(PlayerViewMode::Mini.default_size())
                }
            }
            PlayerViewMode::Micro => {
                if self.micro_show_queue {
                    Vec2::from(PlayerViewMode::Micro.expanded_size())
                } else {
                    Vec2::from(PlayerViewMode::Micro.default_size())
                }
            }
            PlayerViewMode::Classic => Vec2::from(PlayerViewMode::Classic.default_size()),
        }
    }

    fn set_player_mode(&mut self, target: PlayerViewMode, ctx: &egui::Context) {
        if target == self.player_mode {
            return;
        }
        let prev_size = self.current_compact_size();
        if self.player_mode == PlayerViewMode::Classic {
            let (is_max, inner_sz) = ctx.input(|i| {
                let vp = i.viewport();
                (vp.maximized.unwrap_or(false), vp.inner_rect.map(|r| r.size()))
            });
            self.saved_classic_maximized = is_max;
            if !is_max {
                if let Some(sz) = inner_sz {
                    if sz.x >= 900.0 && sz.y >= 600.0 {
                        self.saved_classic_size = Some(sz);
                    }
                }
            }
            self.dismiss_suggestions();
            self.show_about_dialog = false;
            self.show_eq_dialog = false;
        }

        self.player_mode = target;
        match target {
            PlayerViewMode::Classic => {
                let min_sz = Vec2::from(PlayerViewMode::Classic.min_size());
                let default_sz = Vec2::from(PlayerViewMode::Classic.default_size());
                let restore = self
                    .saved_classic_size
                    .filter(|s| s.x >= min_sz.x && s.y >= min_sz.y)
                    .unwrap_or(default_sz);

                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::Normal,
                ));
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(Vec2::INFINITY));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min_sz));
                ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::EnableButtons {
                    close: true,
                    minimized: true,
                    maximize: true,
                });
                // Always restore the underlying normal window size FIRST so Windows updates
                // WINDOWPLACEMENT.rcNormalPosition (preventing later Restore-from-Maximize
                // from snapping back to the tiny 376x176 Micro Widget dimensions).
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(restore));
                if self.saved_classic_maximized {
                    self.pending_classic_maximize = true;
                    ctx.request_repaint();
                } else {
                    self.pending_classic_maximize = false;
                }
            }
            PlayerViewMode::Mini | PlayerViewMode::Micro => {
                self.pending_classic_maximize = false;
                let target_sz = self.current_compact_size();
                let growing = target_sz.x > prev_size.x || target_sz.y > prev_size.y;
                self.apply_compact_window_bounds(target_sz, growing, ctx);
            }
        }
    }

    fn toggle_mini_lyrics(&mut self, ctx: &egui::Context) {
        self.mini_show_lyrics = !self.mini_show_lyrics;
        let target_sz = self.current_compact_size();
        self.apply_compact_window_bounds(target_sz, self.mini_show_lyrics, ctx);
    }

    fn toggle_micro_queue(&mut self, ctx: &egui::Context) {
        self.micro_show_queue = !self.micro_show_queue;
        let target_sz = self.current_compact_size();
        self.apply_compact_window_bounds(target_sz, self.micro_show_queue, ctx);
    }

    fn toggle_compact_always_on_top(&mut self, ctx: &egui::Context) {
        self.persistence.compact_always_on_top = !self.persistence.compact_always_on_top;
        self.persistence.save();
        if self.player_mode != PlayerViewMode::Classic {
            let level = if self.persistence.compact_always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, audio: &AudioSnapshot) {
        let typing = ctx.egui_wants_keyboard_input();

        let (ctrl_f, ctrl_e, ctrl_m, ctrl_shift_m) = ctx.input(|i| {
            (
                i.modifiers.ctrl && i.key_pressed(Key::F),
                i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(Key::E),
                i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(Key::M),
                i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(Key::M),
            )
        });

        if ctrl_f && self.player_mode == PlayerViewMode::Classic {
            self.focus_search_requested = true;
        }
        if ctrl_e && self.player_mode == PlayerViewMode::Classic {
            self.show_eq_dialog = !self.show_eq_dialog;
            if self.show_eq_dialog {
                self.dismiss_suggestions();
            }
            return;
        }
        if ctrl_m {
            let next = if self.player_mode == PlayerViewMode::Mini {
                PlayerViewMode::Classic
            } else {
                PlayerViewMode::Mini
            };
            self.set_player_mode(next, ctx);
            return;
        }
        if ctrl_shift_m {
            let next = if self.player_mode == PlayerViewMode::Micro {
                PlayerViewMode::Classic
            } else {
                PlayerViewMode::Micro
            };
            self.set_player_mode(next, ctx);
            return;
        }

        if typing {
            return;
        }

        let (space, left, right, up, down, mute, ctrl_next, ctrl_prev) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                !i.modifiers.ctrl && i.key_pressed(Key::ArrowLeft),
                !i.modifiers.ctrl && i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                !i.modifiers.ctrl && i.key_pressed(Key::M),
                i.modifiers.ctrl && i.key_pressed(Key::ArrowRight),
                i.modifiers.ctrl && i.key_pressed(Key::ArrowLeft),
            )
        });

        if space && audio.has_track {
            self.audio.toggle_play();
        }
        if left && audio.has_track {
            self.audio.seek((audio.position_secs - 5.0).max(0.0));
        }
        if right && audio.has_track {
            self.audio.seek(audio.position_secs + 5.0);
        }
        if up {
            let v = (audio.volume + 0.05).clamp(0.0, 1.0);
            self.audio.set_volume(v);
            self.persistence.volume = v;
        }
        if down {
            let v = (audio.volume - 0.05).clamp(0.0, 1.0);
            self.audio.set_volume(v);
            self.persistence.volume = v;
        }
        if mute {
            self.audio.toggle_mute();
        }
        if ctrl_next {
            self.play_next(false, ctx);
        }
        if ctrl_prev {
            self.play_prev(audio, ctx);
        }
    }

    fn render_nav_rail(&mut self, ui: &mut Ui) {
        let palette = self.current_palette;

        ui.vertical_centered(|ui| {
            ui.add_space(12.0);

            // Brand emblem (Material You crimson music disc)
            let (brand_rect, brand_resp) =
                ui.allocate_exact_size(Vec2::splat(46.0), Sense::click());
            if brand_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            ui.painter().rect_filled(
                brand_rect,
                CornerRadius::same(16),
                palette.primary_container,
            );
            let inner_disc = Rect::from_center_size(brand_rect.center(), Vec2::splat(26.0));
            paint_icon(
                ui.painter(),
                inner_disc,
                Icon::NowPlaying,
                palette.on_primary_container,
            );
            if brand_resp.clicked() {
                self.nav_tab = NavTab::NowPlaying;
            }

            ui.add_space(22.0);

            let items = [
                (NavTab::NowPlaying, Icon::NowPlaying, "Ahora"),
                (NavTab::Explore, Icon::Explore, "Explorar"),
                (NavTab::Library, Icon::HeartFilled, "Biblioteca"),
                (NavTab::Queue, Icon::Queue, "Cola"),
                (NavTab::Settings, Icon::Settings, "Ajustes"),
            ];

            for (tab, icon, label) in items {
                let active = self.nav_tab == tab;
                let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 56.0), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }

                let pill_rect = Rect::from_center_size(
                    pos2(rect.center().x, rect.top() + 18.0),
                    vec2(56.0, 32.0),
                );
                if active {
                    ui.painter().rect_filled(
                        pill_rect,
                        CornerRadius::same(16),
                        palette.secondary_container,
                    );
                } else if resp.hovered() {
                    ui.painter().rect_filled(
                        pill_rect,
                        CornerRadius::same(16),
                        with_alpha(palette.on_surface, 16),
                    );
                }

                let icon_color = if active {
                    palette.on_secondary_container
                } else {
                    palette.on_surface_variant
                };
                let ir = Rect::from_center_size(pill_rect.center(), Vec2::splat(20.0));
                paint_icon(ui.painter(), ir, icon, icon_color);

                ui.painter().text(
                    pos2(rect.center().x, rect.bottom() - 9.0),
                    Align2::CENTER_CENTER,
                    label,
                    if active {
                        semibold_font(11.0)
                    } else {
                        regular_font(11.0)
                    },
                    if active {
                        palette.on_surface
                    } else {
                        palette.on_surface_variant
                    },
                );

                if resp.clicked() {
                    self.nav_tab = tab;
                    if tab == NavTab::Library {
                        let ctx = ui.ctx().clone();
                        let urls: Vec<String> = self
                            .persistence
                            .favorites
                            .iter()
                            .take(12)
                            .chain(self.persistence.recent.iter().take(12))
                            .map(|t| t.cover_url_thumb.clone())
                            .collect();
                        for url in urls {
                            self.request_image(&url, false, &ctx);
                        }
                    }
                }
                ui.add_space(6.0);
            }

            // Push utility buttons to the bottom of the Navigation Rail
            let rem = (ui.available_height() - 102.0).max(8.0);
            ui.add_space(rem);

            // Dynamic Material You color toggle
            if m3_icon_button(
                ui,
                &palette,
                Icon::Palette,
                40.0,
                self.persistence.dynamic_theme,
                false,
                if self.persistence.dynamic_theme {
                    "Color dinámico Material You: Activado"
                } else {
                    "Color dinámico Material You: Desactivado"
                },
            )
            .clicked()
            {
                self.persistence.dynamic_theme = !self.persistence.dynamic_theme;
                self.persistence.save();
                self.refresh_target_palette();
            }

            ui.add_space(6.0);

            // Light / Dark Mode toggle
            let theme_icon = if self.persistence.dark_mode {
                Icon::Sun
            } else {
                Icon::Moon
            };
            if m3_icon_button(
                ui,
                &palette,
                theme_icon,
                40.0,
                false,
                true,
                if self.persistence.dark_mode {
                    "Cambiar a tema claro"
                } else {
                    "Cambiar a tema oscuro"
                },
            )
            .clicked()
            {
                self.persistence.dark_mode = !self.persistence.dark_mode;
                self.persistence.save();
                self.refresh_target_palette();
            }
        });
    }

    fn render_top_search_bar(&mut self, ui: &mut Ui) {
        let palette = self.current_palette;
        let ctx = ui.ctx().clone();
        let search_id = ui.make_persistent_id("ytm_global_search");

        // Trigger debounced live search suggestions 280ms after the last keystroke
        if let Some(since) = self.suggestions_pending_since {
            if since.elapsed() >= Duration::from_millis(280) {
                self.suggestions_pending_since = None;
                let q = self.search_input.clone();
                self.fetch_search_suggestions(q, ctx.clone());
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        ui.horizontal(|ui| {
            let bar_w = (ui.available_width() - 16.0).clamp(260.0, 580.0);

            let frame_resp = Frame::new()
                .fill(palette.surface_container_high)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(
                    1.0,
                    with_alpha(
                        if self.suggestions_open {
                            palette.primary
                        } else {
                            palette.outline_variant
                        },
                        160,
                    ),
                ))
                .inner_margin(Margin::symmetric(14, 6))
                .show(ui, |ui| {
                    ui.set_width(bar_w - 28.0);
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Search, palette.on_surface_variant);

                        ui.add_space(4.0);

                        let input_w = (ui.available_width() - 32.0).max(120.0);
                        let edit = TextEdit::singleline(&mut self.search_input)
                            .id(search_id)
                            .hint_text(
                                RichText::new("Buscar canciones, artistas o álbumes en YouTube Music… (Ctrl+F)")
                                    .color(palette.on_surface_variant),
                            )
                            .font(regular_font(14.0))
                            .frame(Frame::NONE)
                            .desired_width(input_w);

                        let resp = ui.add(edit);

                        if self.focus_search_requested {
                            resp.request_focus();
                            self.focus_search_requested = false;
                        }

                        if resp.gained_focus() && self.search_input.trim().chars().count() >= 2 {
                            self.suggestions_open = true;
                            if self.search_input.trim() != self.suggestions_query_sent {
                                self.suggestions_pending_since = Some(Instant::now());
                            }
                        }

                        if resp.changed() {
                            let trimmed = self.search_input.trim();
                            self.suggestions_selected_idx = None;
                            if trimmed.chars().count() < 2 {
                                self.dismiss_suggestions();
                            } else {
                                self.suggestions_open = true;
                                self.suggestions_pending_since = Some(Instant::now());
                            }
                        }

                        // Keyboard navigation inside live suggestions dropdown
                        if resp.has_focus() && self.suggestions_open {
                            let total = self.suggestions_data.total_rows();
                            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                                self.dismiss_suggestions();
                            } else if total > 0 && ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
                                self.suggestions_selected_idx =
                                    Some(match self.suggestions_selected_idx {
                                        None => 0,
                                        Some(i) => (i + 1) % total,
                                    });
                            } else if total > 0 && ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
                                self.suggestions_selected_idx =
                                    Some(match self.suggestions_selected_idx {
                                        None | Some(0) => total - 1,
                                        Some(i) => i - 1,
                                    });
                            }
                        }

                        if resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                            if let Some(sel) = self.suggestions_selected_idx {
                                self.activate_suggestion_index(sel, &ctx);
                            } else {
                                let q = self.search_input.clone();
                                let f = self.search_filter;
                                self.run_search(q, f, ctx.clone());
                            }
                        }

                        if !self.search_input.is_empty()
                            && m3_icon_button(ui, &palette, Icon::Close, 26.0, false, false, "Limpiar texto")
                                .clicked()
                        {
                            if let Some(h) = self.search_task.take() {
                                h.abort();
                            }
                            self.search_input.clear();
                            self.active_query.clear();
                            self.search_tracks.clear();
                            self.search_tracks.shrink_to_fit();
                            self.search_albums.clear();
                            self.search_albums.shrink_to_fit();
                            self.search_error = None;
                            self.dismiss_suggestions();
                        }
                    });
                });

            self.search_bar_rect = frame_resp.response.rect;

            // Active Toast Pill on the right side of the header
            if let Some((msg, since)) = &self.toast {
                if since.elapsed() < Duration::from_secs(3) {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        Frame::new()
                            .fill(palette.secondary_container)
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(12, 7))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(msg)
                                        .font(semibold_font(12.0))
                                        .color(palette.on_secondary_container),
                                );
                            });
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(250));
                } else {
                    self.toast = None;
                }
            }
        });
    }

    fn activate_suggestion_index(&mut self, index: usize, ctx: &egui::Context) {
        let terms_len = self.suggestions_data.terms.len();
        if index < terms_len {
            let term = self.suggestions_data.terms[index].clone();
            self.search_input = term.clone();
            self.run_search(term, self.search_filter, ctx.clone());
            return;
        }
        let item_idx = index - terms_len;
        let Some(item) = self.suggestions_data.items.get(item_idx).cloned() else {
            return;
        };
        self.dismiss_suggestions();
        match item {
            SuggestedItem::Track(track) => {
                self.play_track_list(vec![track], 0, false, true, ctx);
            }
            SuggestedItem::Album(album) => {
                self.open_album(album.id, ctx.clone());
            }
            SuggestedItem::Artist { name, .. } => {
                self.search_input = name.clone();
                self.run_search(name, SearchFilter::Songs, ctx.clone());
            }
            SuggestedItem::Playlist(pl) => {
                self.open_playlist(pl.id, ctx.clone());
            }
        }
    }

    /// Floating Material Design 3 live search suggestions & instant song/album preview dropdown.
    fn render_search_suggestions_popup(&mut self, ctx: &egui::Context) {
        if !self.suggestions_open
            || self.search_input.trim().is_empty()
            || self.show_about_dialog
            || self.show_eq_dialog
        {
            return;
        }
        if self.suggestions_data.is_empty() && !self.suggestions_loading {
            return;
        }
        if !self.search_bar_rect.is_finite() || self.search_bar_rect.width() < 100.0 {
            return;
        }

        let palette = self.current_palette;
        let screen = ctx.content_rect();
        let popup_pos = pos2(self.search_bar_rect.left(), self.search_bar_rect.bottom() + 6.0);
        let popup_w = self
            .search_bar_rect
            .width()
            .max(420.0)
            .min((screen.right() - popup_pos.x - 16.0).max(260.0));

        let mut clicked_row: Option<usize> = None;
        let mut queue_track: Option<Track> = None;

        let terms_ref = &self.suggestions_data.terms;
        let items_ref = &self.suggestions_data.items;
        let typed_lower = self.search_input.trim().to_lowercase();
        let selected_idx = self.suggestions_selected_idx;

        let area_resp = egui::Area::new(egui::Id::new("ytm_search_suggestions_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(popup_pos)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(palette.surface_container_high)
                    .corner_radius(CornerRadius::same(20))
                    .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 175)))
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 26,
                        spread: 1,
                        color: egui::Color32::from_black_alpha(125),
                    })
                    .inner_margin(Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        ui.set_width(popup_w - 16.0);

                        if self.suggestions_loading
                            && terms_ref.is_empty()
                            && items_ref.is_empty()
                        {
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                ui.spinner();
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Buscando sugerencias…")
                                        .font(regular_font(13.0))
                                        .color(palette.on_surface_variant),
                                );
                            });
                            return;
                        }

                        // 1. Autocomplete text terms (with bold matching prefix)
                        for (idx, term) in terms_ref.iter().enumerate() {
                            let is_sel = selected_idx == Some(idx);
                            let row_w = ui.available_width();
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(row_w, 36.0), Sense::click());
                            if resp.hovered() {
                                ctx.set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if is_sel || resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(12),
                                    if is_sel {
                                        with_alpha(palette.primary_container, 130)
                                    } else {
                                        with_alpha(palette.on_surface, 14)
                                    },
                                );
                            }

                            let ir = Rect::from_center_size(
                                pos2(rect.left() + 20.0, rect.center().y),
                                Vec2::splat(16.0),
                            );
                            paint_icon(ui.painter(), ir, Icon::Search, palette.on_surface_variant);

                            let job = build_highlighted_suggestion_job(term, &typed_lower, &palette);
                            let galley = ui.painter().layout_job(job);
                            let text_y = rect.center().y - galley.size().y * 0.5;
                            let clip = Rect::from_min_max(
                                pos2(rect.left() + 40.0, rect.top()),
                                pos2(rect.right() - 12.0, rect.bottom()),
                            );
                            ui.painter().with_clip_rect(clip).galley(
                                pos2(rect.left() + 40.0, text_y),
                                galley,
                                palette.on_surface,
                            );

                            if resp.clicked() {
                                clicked_row = Some(idx);
                            }
                        }

                        // Subtle hairline divider between text suggestions and rich media items
                        if !terms_ref.is_empty() && !items_ref.is_empty() {
                            ui.add_space(4.0);
                            let (div_r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 1.0),
                                Sense::hover(),
                            );
                            ui.painter().line_segment(
                                [
                                    pos2(div_r.left() + 8.0, div_r.center().y),
                                    pos2(div_r.right() - 8.0, div_r.center().y),
                                ],
                                Stroke::new(1.0, with_alpha(palette.outline_variant, 130)),
                            );
                            ui.add_space(4.0);
                        }

                        // 2. Instant rich song / album / artist / playlist preview rows
                        for (i_idx, item) in items_ref.iter().enumerate() {
                            let global_idx = terms_ref.len() + i_idx;
                            let is_sel = selected_idx == Some(global_idx);
                            let row_w = ui.available_width();
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(row_w, 54.0), Sense::click());
                            if resp.hovered() {
                                ctx.set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if is_sel || resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(12),
                                    if is_sel {
                                        with_alpha(palette.primary_container, 135)
                                    } else {
                                        with_alpha(palette.on_surface, 14)
                                    },
                                );
                            }

                            let (title, subtitle, cover_url, is_artist, track_opt) = match item {
                                SuggestedItem::Track(t) => {
                                    let sub = match &t.album {
                                        Some(alb) if !alb.is_empty() && alb != &t.title => {
                                            format!("Canción · {} · {}", t.artist, alb)
                                        }
                                        _ => format!("Canción · {}", t.artist),
                                    };
                                    (
                                        t.title.clone(),
                                        sub,
                                        t.cover_url_thumb.clone(),
                                        false,
                                        Some(t),
                                    )
                                }
                                SuggestedItem::Album(a) => {
                                    let sub = match a.year {
                                        Some(y) => format!("Álbum · {} · {y}", a.artist),
                                        None => format!("Álbum · {}", a.artist),
                                    };
                                    (a.title.clone(), sub, a.cover_url.clone(), false, None)
                                }
                                SuggestedItem::Artist { name, cover_url } => (
                                    name.clone(),
                                    "Artista".to_string(),
                                    cover_url.clone(),
                                    true,
                                    None,
                                ),
                                SuggestedItem::Playlist(p) => {
                                    let sub = format!("Playlist · {}", p.author);
                                    (p.title.clone(), sub, p.cover_url.clone(), false, None)
                                }
                            };

                            let art_rect = Rect::from_center_size(
                                pos2(rect.left() + 29.0, rect.center().y),
                                Vec2::splat(42.0),
                            );
                            let cover = self.covers.get(&cover_url);
                            paint_cover_art(
                                ui,
                                art_rect,
                                cover,
                                &palette,
                                if is_artist { 21 } else { 8 },
                                false,
                            );

                            let right_pad = if track_opt.is_some() { 44.0 } else { 14.0 };
                            let text_left = art_rect.right() + 12.0;
                            let text_max_w = (rect.right() - right_pad - text_left).max(60.0);

                            let t_clipped = truncate_to_width(
                                ui.painter(),
                                &title,
                                semibold_font(13.5),
                                text_max_w,
                            );
                            let s_clipped = truncate_to_width(
                                ui.painter(),
                                &subtitle,
                                regular_font(12.0),
                                text_max_w,
                            );

                            ui.painter().text(
                                pos2(text_left, rect.center().y - 9.0),
                                Align2::LEFT_CENTER,
                                t_clipped,
                                semibold_font(13.5),
                                palette.on_surface,
                            );
                            ui.painter().text(
                                pos2(text_left, rect.center().y + 9.5),
                                Align2::LEFT_CENTER,
                                s_clipped,
                                regular_font(12.0),
                                palette.on_surface_variant,
                            );

                            let mut sub_clicked = false;
                            if let Some(tr) = track_opt {
                                let btn_rect = Rect::from_center_size(
                                    pos2(rect.right() - 22.0, rect.center().y),
                                    Vec2::splat(30.0),
                                );
                                ui.scope_builder(
                                    UiBuilder::new()
                                        .max_rect(btn_rect)
                                        .layout(Layout::centered_and_justified(
                                            egui::Direction::LeftToRight,
                                        )),
                                    |ui| {
                                        if m3_icon_button(
                                            ui,
                                            &palette,
                                            Icon::AddToQueue,
                                            30.0,
                                            false,
                                            false,
                                            "Añadir a la cola",
                                        )
                                        .clicked()
                                        {
                                            queue_track = Some(tr.clone());
                                            sub_clicked = true;
                                        }
                                    },
                                );
                            }

                            if resp.clicked() && !sub_clicked {
                                clicked_row = Some(global_idx);
                            }
                        }
                    });
            });

        let popup_rect = area_resp.response.rect;

        if let Some(tr) = queue_track {
            self.request_image(&tr.cover_url_thumb, false, ctx);
            self.show_toast(format!("Añadida a la cola: {}", tr.title));
            self.queue.push(tr);
            return;
        }

        if let Some(idx) = clicked_row {
            self.activate_suggestion_index(idx, ctx);
            return;
        }

        // Dismiss popup cleanly when clicking outside both search bar and dropdown
        let clicked_outside = ctx.input(|i| {
            if !i.pointer.any_pressed() {
                return false;
            }
            if let Some(pos) = i.pointer.interact_pos() {
                !self.search_bar_rect.contains(pos) && !popup_rect.contains(pos)
            } else {
                false
            }
        });
        if clicked_outside {
            self.dismiss_suggestions();
        }
    }

    fn render_bottom_player_bar(&mut self, ui: &mut Ui, audio: &AudioSnapshot) {
        let palette = self.current_palette;
        let ctx = ui.ctx().clone();

        ui.spacing_mut().item_spacing.y = 4.0;

        let total_w = ui.available_width();
        let dur = audio.duration_secs.max(
            self.current_track
                .as_ref()
                .and_then(|t| t.duration_secs)
                .unwrap_or(0) as f32,
        );

        // Top integrated Material 3 Seek Bar
        ui.horizontal(|ui| {
            let shown_pos = self.scrubbing_secs.unwrap_or(audio.position_secs);
            ui.label(
                RichText::new(format_time(shown_pos))
                    .font(regular_font(11.0))
                    .color(palette.on_surface_variant),
            );
            let bar_w = (ui.available_width() - 48.0).max(120.0);
            let live_audio = TimelineAudio {
                is_playing: audio.is_playing,
                level: audio.audio_level,
                bass: audio.audio_bass,
                treble: audio.audio_treble,
                bands: &audio.audio_bands,
            };
            ui.allocate_ui(vec2(bar_w, 24.0), |ui| {
                if let Some(target) = m3_seek_bar(
                    ui,
                    &palette,
                    audio.position_secs,
                    dur,
                    audio.buffered_fraction,
                    &mut self.scrubbing_secs,
                    audio.has_track && !audio.is_loading,
                    self.persistence.timeline_style,
                    live_audio,
                ) {
                    self.audio.seek(target);
                }
            });
            ui.label(
                RichText::new(format_time(dur))
                    .font(regular_font(11.0))
                    .color(palette.on_surface_variant),
            );
        });

        // 3 mathematically balanced zones: Left Track Info | Exact Center Controls | Right Tools & Volume
        let row_h = 54.0;
        let (row_rect, _) = ui.allocate_exact_size(vec2(total_w, row_h), Sense::hover());
        let center_w = 248.0_f32.min((total_w * 0.42).max(220.0));
        let side_w = ((total_w - center_w) * 0.5 - 8.0).max(160.0);

        let left_rect = Rect::from_min_size(row_rect.min, vec2(side_w, row_h));
        let center_rect = Rect::from_center_size(row_rect.center(), vec2(center_w, row_h));
        let right_rect =
            Rect::from_min_size(pos2(row_rect.right() - side_w, row_rect.top()), vec2(side_w, row_h));

        // LEFT ZONE: Cover thumbnail + Title + Artist + Favorite
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                if let Some(track) = self.current_track.clone() {
                    let (art_rect, art_resp) =
                        ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
                    if art_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let cover = self
                        .covers
                        .get(&track.cover_url_hd)
                        .or_else(|| self.covers.get(&track.cover_url_thumb));
                    paint_cover_art(ui, art_rect, cover, &palette, 12, false);
                    if art_resp.clicked() {
                        self.nav_tab = NavTab::NowPlaying;
                    }

                    ui.add_space(10.0);

                    let text_w = (side_w - 114.0).clamp(72.0, 260.0);
                    ui.allocate_ui_with_layout(
                        vec2(text_w, 42.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            let title = truncate_to_width(
                                ui.painter(),
                                &track.title,
                                semibold_font(13.5),
                                text_w,
                            );
                            let artist = truncate_to_width(
                                ui.painter(),
                                &track.artist,
                                regular_font(12.0),
                                text_w,
                            );
                            let t_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(title)
                                        .font(semibold_font(13.5))
                                        .color(palette.on_surface),
                                )
                                .sense(Sense::click()),
                            );
                            if t_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if t_resp.clicked() {
                                self.nav_tab = NavTab::NowPlaying;
                            }
                            ui.label(
                                RichText::new(artist)
                                    .font(regular_font(12.0))
                                    .color(palette.on_surface_variant),
                            );
                        },
                    );

                    ui.add_space(4.0);

                    let is_fav = self.persistence.is_favorite(&track.id);
                    if m3_icon_button(
                        ui,
                        &palette,
                        if is_fav {
                            Icon::HeartFilled
                        } else {
                            Icon::HeartOutline
                        },
                        34.0,
                        is_fav,
                        false,
                        if is_fav {
                            "Quitar de favoritos"
                        } else {
                            "Guardar en favoritos"
                        },
                    )
                    .clicked()
                    {
                        let added = self.persistence.toggle_favorite(&track);
                        self.show_toast(if added {
                            "Guardada en favoritos"
                        } else {
                            "Quitada de favoritos"
                        });
                    }
                } else {
                    let (art_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                    paint_cover_art(ui, art_rect, None, &palette, 12, false);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Sin reproducción")
                            .font(regular_font(13.0))
                            .color(palette.on_surface_variant),
                    );
                }
            },
        );

        // CENTER ZONE: Shuffle · Prev · Play FAB · Next · Repeat (strictly centered)
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(center_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                let controls_w = 36.0 + 38.0 + 46.0 + 38.0 + 36.0 + 10.0 * 4.0;
                let pad = ((center_rect.width() - controls_w) * 0.5).max(0.0);
                if pad > 0.0 {
                    ui.add_space(pad);
                }
                ui.spacing_mut().item_spacing.x = 10.0;

                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::Shuffle,
                    36.0,
                    self.persistence.shuffle,
                    false,
                    "Aleatorio",
                )
                .clicked()
                {
                    self.persistence.shuffle = !self.persistence.shuffle;
                    self.persistence.save();
                }

                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::SkipPrevious,
                    38.0,
                    false,
                    false,
                    "Anterior (Ctrl+←)",
                )
                .clicked()
                {
                    self.play_prev(audio, &ctx);
                }

                if m3_play_fab(
                    ui,
                    &palette,
                    46.0,
                    audio.is_playing,
                    audio.is_loading,
                    audio.has_track,
                )
                .clicked()
                {
                    self.audio.toggle_play();
                }

                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::SkipNext,
                    38.0,
                    false,
                    false,
                    "Siguiente (Ctrl+→)",
                )
                .clicked()
                {
                    self.play_next(false, &ctx);
                }

                let rep_icon = if self.persistence.repeat_mode == RepeatMode::One {
                    Icon::RepeatOne
                } else {
                    Icon::Repeat
                };
                if m3_icon_button(
                    ui,
                    &palette,
                    rep_icon,
                    36.0,
                    self.persistence.repeat_mode != RepeatMode::Off,
                    false,
                    self.persistence.repeat_mode.label(),
                )
                .clicked()
                {
                    self.persistence.repeat_mode = self.persistence.repeat_mode.cycle();
                    self.persistence.save();
                }
            },
        );

        // RIGHT ZONE: Side Lyrics/Queue toggles + Volume Mute & Slider (strictly right-aligned)
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if let Some(new_vol) =
                    m3_volume_slider(ui, &palette, audio.volume, audio.muted, 96.0)
                {
                    self.audio.set_volume(new_vol);
                    self.persistence.volume = new_vol;
                }

                let vol_icon = if audio.muted || audio.volume <= 0.005 {
                    Icon::VolumeMute
                } else if audio.volume < 0.5 {
                    Icon::VolumeLow
                } else {
                    Icon::VolumeHigh
                };
                if m3_icon_button(
                    ui,
                    &palette,
                    vol_icon,
                    34.0,
                    audio.muted,
                    false,
                    "Silenciar (M)",
                )
                .clicked()
                {
                    self.audio.toggle_mute();
                }

                ui.add_space(4.0);

                let queue_open = self.show_side_panel
                    && self.side_panel_tab == SidePanelTab::Queue
                    && self.nav_tab != NavTab::NowPlaying;
                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::Queue,
                    34.0,
                    queue_open,
                    false,
                    "Panel de cola",
                )
                .clicked()
                {
                    if self.nav_tab == NavTab::NowPlaying {
                        self.nav_tab = NavTab::Queue;
                    } else if queue_open {
                        self.show_side_panel = false;
                    } else {
                        self.show_side_panel = true;
                        self.side_panel_tab = SidePanelTab::Queue;
                    }
                }

                let lyrics_active = self.nav_tab == NavTab::NowPlaying
                    || (self.show_side_panel && self.side_panel_tab == SidePanelTab::Lyrics);
                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::Lyrics,
                    34.0,
                    lyrics_active,
                    false,
                    "Mostrar / ocultar letra",
                )
                .clicked()
                {
                    if self.nav_tab == NavTab::NowPlaying {
                        self.nav_tab = NavTab::Explore;
                        self.show_side_panel = true;
                        self.side_panel_tab = SidePanelTab::Lyrics;
                    } else if self.show_side_panel && self.side_panel_tab == SidePanelTab::Lyrics {
                        self.show_side_panel = false;
                    } else {
                        self.show_side_panel = true;
                        self.side_panel_tab = SidePanelTab::Lyrics;
                    }
                }

                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::Equalizer,
                    32.0,
                    self.persistence.equalizer.enabled || self.show_eq_dialog,
                    false,
                    if self.persistence.equalizer.enabled {
                        "Ecualizador de 10 bandas: Activo (Ctrl+E)"
                    } else {
                        "Ecualizador de 10 bandas (Ctrl+E)"
                    },
                )
                .clicked()
                {
                    self.show_eq_dialog = !self.show_eq_dialog;
                    if self.show_eq_dialog {
                        self.dismiss_suggestions();
                    }
                }

                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::MicroWidget,
                    32.0,
                    false,
                    false,
                    "Micro reproductor tipo widget (Ctrl+Shift+M)",
                )
                .clicked()
                {
                    self.set_player_mode(PlayerViewMode::Micro, &ctx);
                }

                if m3_icon_button(
                    ui,
                    &palette,
                    Icon::MiniPlayer,
                    32.0,
                    false,
                    false,
                    "Mini reproductor (Ctrl+M)",
                )
                .clicked()
                {
                    self.set_player_mode(PlayerViewMode::Mini, &ctx);
                }
            },
        );
    }
}

impl eframe::App for YtmApp {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // Cap epaint's GlyphAtlas width to 2048 px instead of the GPU's 16,384 px GL_MAX_TEXTURE_SIZE.
        // At 16,384 px wide, crossing a single height doubling (256 -> 512 -> 1024 px) while typing
        // in search allocates +64 to +128 MB across CPU atlas, upload delta, and OpenGL texture RAM!
        raw_input.max_texture_side = Some(
            raw_input
                .max_texture_side
                .map_or(2048, |s| s.min(2048)),
        );
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // 1. Drain async events from Tokio worker tasks
        self.process_events(&ctx);

        // 2. Smoothly animate Material You dynamic palette transitions
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let blended = self.current_palette.lerp(&self.target_palette, (dt * 8.0).min(1.0));
        let palette_changed = !self.palette_applied_once
            || blended.surface != self.current_palette.surface
            || blended.primary != self.current_palette.primary
            || blended.dark != self.current_palette.dark;
        if palette_changed {
            self.current_palette = blended;
            self.current_palette.apply_to_ctx(&ctx);
            self.palette_applied_once = true;
            ctx.request_repaint();
        }

        // 3. Snapshot audio engine telemetry, handle track completion, & sync Discord RPC
        let audio = self.audio.snapshot();
        if self.audio.take_track_finished() {
            self.play_next(true, &ctx);
        }
        self.sync_discord_presence(&audio, false);
        self.handle_taskbar_controls(&audio, &ctx);
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        let animated_timeline = self.persistence.timeline_style != TimelineStyle::Classic;
        let karaoke_visible = self.persistence.karaoke_lyrics_beta
            && ((self.player_mode == PlayerViewMode::Mini && self.mini_show_lyrics)
                || (self.player_mode == PlayerViewMode::Classic
                    && (self.nav_tab == NavTab::NowPlaying
                        || (self.show_side_panel
                            && self.side_panel_tab == SidePanelTab::Lyrics))));
        if minimized {
            // Low-power background wakeups while minimized (audio & Discord stay active)
            if audio.is_playing || audio.is_loading {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        } else if audio.is_playing && (animated_timeline || karaoke_visible) {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if audio.is_playing || audio.is_loading {
            ctx.request_repaint_after(Duration::from_millis(55));
        } else if self.player_mode == PlayerViewMode::Classic && self.nav_tab == NavTab::Settings {
            // Keep Settings live timeline preview cards gently animated
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        // 4. Global keyboard shortcuts
        self.handle_shortcuts(&ctx, &audio);

        let palette = self.current_palette;

        // 4B. COMPACT MODES (Mini Player & Micro Widget — single-window morph, fixed size, zero extra RAM)
        if self.player_mode != PlayerViewMode::Classic {
            // Guard against OS shortcuts (e.g. Win+Up) or initial maximized state overriding compact bounds
            let (is_max, cur_sz) = ctx.input(|i| {
                let vp = i.viewport();
                (vp.maximized.unwrap_or(false), vp.inner_rect.map(|r| r.size()))
            });
            let expected = self.current_compact_size();
            let oversized = cur_sz.is_some_and(|s| s.x > expected.x + 24.0 || s.y > expected.y + 24.0);
            if is_max || oversized {
                self.apply_compact_window_bounds(expected, false, &ctx);
            }

            let mut compact_lazy_covers: Vec<String> = Vec::new();
            let mut compact_act = CompactPlayerAction::None;
            let margin = if self.player_mode == PlayerViewMode::Mini {
                Margin::symmetric(16, 12)
            } else {
                Margin::symmetric(14, 10)
            };

            egui::CentralPanel::default()
                .frame(Frame::new().fill(palette.surface).inner_margin(margin))
                .show(ui, |ui| {
                    let cur_track = self.current_track.clone();
                    let is_fav = cur_track
                        .as_ref()
                        .is_some_and(|t| self.persistence.is_favorite(&t.id));

                    match self.player_mode {
                        PlayerViewMode::Mini => {
                            let cover_hd = cur_track.as_ref().and_then(|t| {
                                self.covers
                                    .get(&t.cover_url_hd)
                                    .or_else(|| self.covers.get(&t.cover_url_thumb))
                            });
                            let cur_lyrics =
                                cur_track.as_ref().and_then(|t| self.lyrics_cache.get(&t.id));
                            let lyr_loading = cur_track.as_ref().is_some_and(|t| {
                                self.lyrics_loading_id.as_deref() == Some(t.id.as_str())
                            });
                            compact_act = render_mini_player(
                                ui,
                                &palette,
                                cur_track.as_ref(),
                                cover_hd,
                                &audio,
                                self.persistence.timeline_style,
                                &mut self.scrubbing_secs,
                                self.persistence.shuffle,
                                self.persistence.repeat_mode,
                                is_fav,
                                self.persistence.compact_always_on_top,
                                self.mini_show_lyrics,
                                cur_lyrics,
                                lyr_loading,
                                self.persistence.karaoke_lyrics_beta,
                                &mut self.lyrics_state,
                            );
                        }
                        PlayerViewMode::Micro => {
                            let cover_thumb = cur_track.as_ref().and_then(|t| {
                                self.covers
                                    .get(&t.cover_url_thumb)
                                    .or_else(|| self.covers.get(&t.cover_url_hd))
                            });
                            compact_act = render_micro_widget(
                                ui,
                                &palette,
                                cur_track.as_ref(),
                                cover_thumb,
                                &audio,
                                self.persistence.timeline_style,
                                &mut self.scrubbing_secs,
                                self.persistence.shuffle,
                                is_fav,
                                self.persistence.compact_always_on_top,
                                self.micro_show_queue,
                                &self.queue,
                                self.queue_index,
                                &self.covers,
                                &mut compact_lazy_covers,
                            );
                        }
                        PlayerViewMode::Classic => {}
                    }
                });

            match compact_act {
                CompactPlayerAction::TogglePlay => self.audio.toggle_play(),
                CompactPlayerAction::Prev => self.play_prev(&audio, &ctx),
                CompactPlayerAction::Next => self.play_next(false, &ctx),
                CompactPlayerAction::Seek(s) => self.audio.seek(s),
                CompactPlayerAction::ToggleShuffle => {
                    self.persistence.shuffle = !self.persistence.shuffle;
                    self.persistence.save();
                }
                CompactPlayerAction::CycleRepeat => {
                    self.persistence.repeat_mode = self.persistence.repeat_mode.cycle();
                    self.persistence.save();
                }
                CompactPlayerAction::ToggleFavorite(t) => {
                    let _ = self.persistence.toggle_favorite(&t);
                }
                CompactPlayerAction::SetVolume(v) => {
                    self.audio.set_volume(v);
                    self.persistence.volume = v;
                }
                CompactPlayerAction::ToggleMute => self.audio.toggle_mute(),
                CompactPlayerAction::ToggleLyrics => self.toggle_mini_lyrics(&ctx),
                CompactPlayerAction::ToggleQueue => self.toggle_micro_queue(&ctx),
                CompactPlayerAction::PlayQueueIndex(idx) => {
                    if let Some(t) = self.queue.get(idx).cloned() {
                        self.queue_index = Some(idx);
                        self.start_track_playback(t, &ctx);
                    }
                }
                CompactPlayerAction::RemoveQueueIndex(idx) => {
                    if idx < self.queue.len() {
                        self.queue.remove(idx);
                        if let Some(qi) = self.queue_index {
                            if idx < qi {
                                self.queue_index = Some(qi - 1);
                            } else if idx == qi {
                                self.queue_index = None;
                            }
                        }
                    }
                }
                CompactPlayerAction::ClearQueue => {
                    self.queue.clear();
                    self.queue_index = None;
                }
                CompactPlayerAction::ReloadLyrics => {
                    if let Some(t) = self.current_track.clone() {
                        self.lyrics_cache.remove(&t.id);
                        self.request_lyrics(t, ctx.clone());
                    }
                }
                CompactPlayerAction::ToggleAlwaysOnTop => self.toggle_compact_always_on_top(&ctx),
                CompactPlayerAction::SwitchMode(mode) => self.set_player_mode(mode, &ctx),
                CompactPlayerAction::None => {}
            }

            for url in compact_lazy_covers {
                self.request_image(&url, false, &ctx);
            }
            self.sync_taskbar_controls(&audio);
            return;
        }

        // 4C. CLASSIC MODE WINDOW SIZE GUARD (prevents Windows Restore-from-Maximized/Fullscreen
        // from ever collapsing the full desktop UI into stale compact/widget dimensions)
        if self.pending_classic_maximize {
            self.pending_classic_maximize = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        } else if !minimized {
            let (is_max, is_fs, cur_sz) = ctx.input(|i| {
                let vp = i.viewport();
                (
                    vp.maximized.unwrap_or(false),
                    vp.fullscreen.unwrap_or(false),
                    vp.inner_rect.map(|r| r.size()),
                )
            });
            if !is_max && !is_fs {
                if let Some(sz) = cur_sz {
                    let min_sz = Vec2::from(PlayerViewMode::Classic.min_size());
                    if sz.x < min_sz.x - 12.0 || sz.y < min_sz.y - 12.0 {
                        let restore = self
                            .saved_classic_size
                            .filter(|s| s.x >= min_sz.x && s.y >= min_sz.y)
                            .unwrap_or_else(|| Vec2::from(PlayerViewMode::Classic.default_size()));
                        ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(Vec2::INFINITY));
                        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min_sz));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::EnableButtons {
                            close: true,
                            minimized: true,
                            maximize: true,
                        });
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(restore));
                    } else {
                        self.saved_classic_size = Some(sz);
                    }
                }
            }
        }

        // 5. BOTTOM MATERIAL 3 FLOATING PLAYER DOCK (clear bottom separation from Windows taskbar)
        Panel::bottom("ytm_bottom_player")
            .exact_size(120.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(palette.surface)
                    .inner_margin(Margin {
                        left: 12,
                        right: 12,
                        top: 6,
                        bottom: 12,
                    }),
            )
            .show(ui, |ui| {
                // Crisp subtle bottom edge line so the app boundary is unmistakable above the Windows taskbar
                let screen = ui.ctx().content_rect();
                let bottom_y = screen.bottom() - 0.5;
                ui.painter().line_segment(
                    [pos2(screen.left(), bottom_y), pos2(screen.right(), bottom_y)],
                    Stroke::new(1.0, with_alpha(palette.outline, 145)),
                );

                Frame::new()
                    .fill(palette.surface_container_high)
                    .corner_radius(CornerRadius::same(20))
                    .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 190)))
                    .inner_margin(Margin {
                        left: 18,
                        right: 18,
                        top: 8,
                        bottom: 10,
                    })
                    .show(ui, |ui| {
                        self.render_bottom_player_bar(ui, &audio);
                    });
            });

        // 6. LEFT MATERIAL 3 NAVIGATION RAIL
        Panel::left("ytm_nav_rail")
            .exact_size(84.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(palette.surface_container_low)
                    .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 110)))
                    .inner_margin(Margin::symmetric(6, 8)),
            )
            .show(ui, |ui| {
                self.render_nav_rail(ui);
            });

        let mut lazy_covers: Vec<String> = Vec::new();

        // 7. RIGHT COLLAPSIBLE LYRICS / QUEUE SIDE PANEL (when browsing outside Now Playing)
        let show_right =
            self.show_side_panel && self.nav_tab != NavTab::NowPlaying && ui.available_width() >= 780.0;
        if show_right {
            let mut side_action = SidePanelAction::None;
            Panel::right("ytm_right_lyrics_panel")
                .default_size(355.0)
                .min_size(290.0)
                .max_size(480.0)
                .resizable(true)
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(palette.surface_container_low)
                        .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 115)))
                        .inner_margin(Margin::symmetric(16, 14)),
                )
                .show(ui, |ui| {
                    let cur_track = self.current_track.as_ref();
                    let cur_lyrics = cur_track.and_then(|t| self.lyrics_cache.get(&t.id));
                    let lyr_loading = cur_track
                        .is_some_and(|t| self.lyrics_loading_id.as_deref() == Some(t.id.as_str()));
                    let favs_ref = &self.persistence;
                    let fav_check = |id: &str| favs_ref.is_favorite(id);
                    let offline_ref = &self.offline;
                    let active_dl_ref = &self.active_downloads;
                    let queued_dl_ref = &self.download_queue;
                    let off_check = |id: &str| {
                        if offline_ref.is_saved(id) {
                            OfflineStatus::Saved
                        } else if let Some((_, p)) = active_dl_ref.get(id) {
                            OfflineStatus::Downloading(*p)
                        } else if queued_dl_ref.iter().any(|t| t.id == id) {
                            OfflineStatus::Queued
                        } else {
                            OfflineStatus::NotSaved
                        }
                    };

                    side_action = render_side_panel(
                        ui,
                        &palette,
                        &mut self.side_panel_tab,
                        cur_track,
                        audio.is_playing,
                        audio.position_secs,
                        cur_lyrics,
                        lyr_loading,
                        self.persistence.karaoke_lyrics_beta,
                        &mut self.lyrics_state,
                        &self.queue,
                        self.queue_index,
                        &fav_check,
                        &off_check,
                        &self.covers,
                        &mut lazy_covers,
                    );
                });

            match side_action {
                SidePanelAction::Seek(s) => self.audio.seek(s),
                SidePanelAction::ReloadLyrics => {
                    if let Some(t) = self.current_track.clone() {
                        self.lyrics_cache.remove(&t.id);
                        self.request_lyrics(t, ctx.clone());
                    }
                }
                SidePanelAction::PlayQueueIndex(idx) => {
                    if let Some(t) = self.queue.get(idx).cloned() {
                        self.queue_index = Some(idx);
                        self.start_track_playback(t, &ctx);
                    }
                }
                SidePanelAction::RemoveQueueIndex(idx) => {
                    if idx < self.queue.len() {
                        self.queue.remove(idx);
                        if let Some(qi) = self.queue_index {
                            if idx < qi {
                                self.queue_index = Some(qi - 1);
                            } else if idx == qi {
                                self.queue_index = None;
                            }
                        }
                    }
                }
                SidePanelAction::ToggleFavorite(t) => {
                    let added = self.persistence.toggle_favorite(&t);
                    self.show_toast(if added {
                        "Guardada en favoritos"
                    } else {
                        "Quitada de favoritos"
                    });
                }
                SidePanelAction::ToggleOffline(t) => {
                    self.toggle_track_offline(t, &ctx);
                }
                SidePanelAction::GenerateRadio => {
                    if let Some(t) = self.current_track.clone() {
                        self.generate_radio(&t, ctx.clone());
                    }
                }
                SidePanelAction::ClearQueue => {
                    self.queue.clear();
                    self.queue_index = None;
                    self.show_toast("Cola limpiada");
                }
                SidePanelAction::None => {}
            }
        }

        // 8. CENTRAL MAIN WORKSPACE
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.surface)
                    .inner_margin(Margin::symmetric(22, 14)),
            )
            .show(ui, |ui| {
                // Global Material 3 Search Bar at top
                self.render_top_search_bar(ui);
                ui.add_space(14.0);

                match self.nav_tab {
                    NavTab::NowPlaying => {
                        let cur_track = self.current_track.clone();
                        let cover_hd = cur_track.as_ref().and_then(|t| {
                            self.covers
                                .get(&t.cover_url_hd)
                                .or_else(|| self.covers.get(&t.cover_url_thumb))
                        });
                        let is_fav = cur_track
                            .as_ref()
                            .is_some_and(|t| self.persistence.is_favorite(&t.id));
                        let off_st = cur_track
                            .as_ref()
                            .map(|t| self.offline_status_for(&t.id))
                            .unwrap_or(OfflineStatus::NotSaved);
                        let cur_lyrics =
                            cur_track.as_ref().and_then(|t| self.lyrics_cache.get(&t.id));
                        let lyr_loading = cur_track.as_ref().is_some_and(|t| {
                            self.lyrics_loading_id.as_deref() == Some(t.id.as_str())
                        });

                        let np_act = render_now_playing(
                            ui,
                            &palette,
                            cur_track.as_ref(),
                            cover_hd,
                            &audio,
                            is_fav,
                            off_st,
                            cur_lyrics,
                            lyr_loading,
                            self.persistence.karaoke_lyrics_beta,
                            &mut self.lyrics_state,
                        );

                        match np_act {
                            NowPlayingAction::Seek(s) => self.audio.seek(s),
                            NowPlayingAction::ToggleFavorite(t) => {
                                let added = self.persistence.toggle_favorite(&t);
                                self.show_toast(if added {
                                    "Guardada en favoritos"
                                } else {
                                    "Quitada de favoritos"
                                });
                            }
                            NowPlayingAction::ToggleOffline(t) => {
                                self.toggle_track_offline(t, &ctx);
                            }
                            NowPlayingAction::OpenAlbum(alb_id) => {
                                self.open_album(alb_id, ctx.clone());
                            }
                            NowPlayingAction::GenerateRadio(t) => {
                                self.generate_radio(&t, ctx.clone());
                            }
                            NowPlayingAction::RetryPlayback => {
                                if let Some(t) = self.current_track.clone() {
                                    self.start_track_playback(t, &ctx);
                                }
                            }
                            NowPlayingAction::ReloadLyrics => {
                                if let Some(t) = self.current_track.clone() {
                                    self.lyrics_cache.remove(&t.id);
                                    self.request_lyrics(t, ctx.clone());
                                }
                            }
                            NowPlayingAction::GoExplore => {
                                self.nav_tab = NavTab::Explore;
                            }
                            NowPlayingAction::SetPlayerMode(mode) => {
                                self.set_player_mode(mode, &ctx);
                            }
                            NowPlayingAction::None => {}
                        }
                    }

                    NavTab::Explore => {
                        let cur_id = self.current_track.as_ref().map(|t| t.id.as_str());
                        let favs_ref = &self.persistence;
                        let fav_check = |id: &str| favs_ref.is_favorite(id);
                        let offline_ref = &self.offline;
                        let active_dl_ref = &self.active_downloads;
                        let queued_dl_ref = &self.download_queue;
                        let off_check = |id: &str| {
                            if offline_ref.is_saved(id) {
                                OfflineStatus::Saved
                            } else if let Some((_, p)) = active_dl_ref.get(id) {
                                OfflineStatus::Downloading(*p)
                            } else if queued_dl_ref.iter().any(|t| t.id == id) {
                                OfflineStatus::Queued
                            } else {
                                OfflineStatus::NotSaved
                            }
                        };

                        let exp_act = render_explore_view(
                            ui,
                            &palette,
                            &self.active_query,
                            self.search_filter,
                            self.search_loading,
                            self.search_error.as_deref(),
                            &self.search_tracks,
                            &self.search_albums,
                            self.discover.as_ref(),
                            self.discover_loading,
                            self.album_detail.as_ref(),
                            self.album_loading,
                            cur_id,
                            audio.is_playing,
                            &fav_check,
                            &off_check,
                            &self.covers,
                        );

                        match exp_act {
                            ExploreAction::QuickSearch(q) => {
                                self.run_search(q, SearchFilter::Songs, ctx.clone());
                            }
                            ExploreAction::ChangeFilter(f) => {
                                let q = self.active_query.clone();
                                self.run_search(q, f, ctx.clone());
                            }
                            ExploreAction::ClearSearch => {
                                if let Some(h) = self.search_task.take() {
                                    h.abort();
                                }
                                self.search_input.clear();
                                self.active_query.clear();
                                self.search_tracks.clear();
                                self.search_tracks.shrink_to_fit();
                                self.search_albums.clear();
                                self.search_albums.shrink_to_fit();
                                self.search_error = None;
                                self.dismiss_suggestions();
                            }
                            ExploreAction::PlayTrackFromList { tracks, index } => {
                                self.play_track_list(tracks, index, false, true, &ctx);
                            }
                            ExploreAction::AddToQueue(t) => {
                                self.request_image(&t.cover_url_thumb, false, &ctx);
                                self.show_toast(format!("Añadida a la cola: {}", t.title));
                                self.queue.push(t);
                            }
                            ExploreAction::ToggleFavorite(t) => {
                                let added = self.persistence.toggle_favorite(&t);
                                self.show_toast(if added {
                                    "Guardada en favoritos"
                                } else {
                                    "Quitada de favoritos"
                                });
                            }
                            ExploreAction::ToggleOffline(t) => {
                                self.toggle_track_offline(t, &ctx);
                            }
                            ExploreAction::DownloadTracks(tracks) => {
                                self.enqueue_offline_tracks(tracks, &ctx);
                            }
                            ExploreAction::OpenAlbum(id) => {
                                self.open_album(id, ctx.clone());
                            }
                            ExploreAction::CloseAlbum => {
                                self.album_detail = None;
                            }
                            ExploreAction::ReloadDiscover => {
                                self.load_discover(ctx.clone());
                            }
                            ExploreAction::None => {}
                        }
                    }

                    NavTab::Library => {
                        let cur_id = self.current_track.as_ref().map(|t| t.id.as_str());
                        let offline_tracks = self.offline.tracks();
                        let offline_bytes = self.offline.total_size_bytes();
                        let dl_summary = self.active_downloads_summary();
                        let favs_ref = &self.persistence;
                        let fav_check = |id: &str| favs_ref.is_favorite(id);
                        let offline_ref = &self.offline;
                        let active_dl_ref = &self.active_downloads;
                        let queued_dl_ref = &self.download_queue;
                        let off_check = |id: &str| {
                            if offline_ref.is_saved(id) {
                                OfflineStatus::Saved
                            } else if let Some((_, p)) = active_dl_ref.get(id) {
                                OfflineStatus::Downloading(*p)
                            } else if queued_dl_ref.iter().any(|t| t.id == id) {
                                OfflineStatus::Queued
                            } else {
                                OfflineStatus::NotSaved
                            }
                        };

                        let lib_act = render_library_view(
                            ui,
                            &palette,
                            &mut self.library_tab,
                            self.yt_logged_in,
                            self.account_library.as_ref(),
                            self.account_library_loading,
                            self.playlist_detail.as_ref(),
                            self.playlist_loading,
                            self.playlist_error.as_deref(),
                            &mut self.library_filter,
                            &mut self.playlist_filter,
                            offline_tracks,
                            offline_bytes,
                            dl_summary.as_deref(),
                            &self.persistence.favorites,
                            &self.persistence.recent,
                            cur_id,
                            audio.is_playing,
                            &fav_check,
                            &off_check,
                            &self.covers,
                            &mut lazy_covers,
                        );

                        match lib_act {
                            LibraryAction::PlayTrackFromList {
                                tracks,
                                index,
                                shuffle,
                            } => {
                                self.play_track_list(tracks, index, shuffle, true, &ctx);
                            }
                            LibraryAction::AddToQueue(t) => {
                                self.show_toast(format!("Añadida a la cola: {}", t.title));
                                self.queue.push(t);
                            }
                            LibraryAction::ToggleFavorite(t) => {
                                let added = self.persistence.toggle_favorite(&t);
                                self.show_toast(if added {
                                    "Guardada en favoritos"
                                } else {
                                    "Quitada de favoritos"
                                });
                            }
                            LibraryAction::ToggleOffline(t) => {
                                self.toggle_track_offline(t, &ctx);
                            }
                            LibraryAction::DownloadTracks(tracks) => {
                                self.enqueue_offline_tracks(tracks, &ctx);
                            }
                            LibraryAction::CancelDownloads => {
                                self.cancel_offline_downloads();
                            }
                            LibraryAction::OpenOfflineFolder => match OfflineStore::open_folder() {
                                Ok(dir) => {
                                    self.show_toast(format!(
                                        "Carpeta offline: {}",
                                        dir.display()
                                    ));
                                }
                                Err(e) => {
                                    self.show_toast(e);
                                }
                            },
                            LibraryAction::OpenPlaylist(pid) => {
                                self.open_playlist(pid, ctx.clone());
                            }
                            LibraryAction::RetryPlaylist => {
                                if let Some(pid) = self.playlist_target_id.clone() {
                                    self.open_playlist(pid, ctx.clone());
                                }
                            }
                            LibraryAction::ClosePlaylist => {
                                self.playlist_detail = None;
                                self.playlist_error = None;
                                self.playlist_target_id = None;
                            }
                            LibraryAction::OpenAlbum(aid) => {
                                self.open_album(aid, ctx.clone());
                            }
                            LibraryAction::RefreshAccountLibrary => {
                                self.load_account_library(ctx.clone());
                            }
                            LibraryAction::GoToSettings => {
                                self.nav_tab = NavTab::Settings;
                            }
                            LibraryAction::None => {}
                        }
                    }

                    NavTab::Settings => {
                        let discord_status = self.discord.status();
                        let cur_track = self.current_track.as_ref();
                        let bridge_port = self.bridge.port();
                        let bridge_remaining = self.bridge.remaining_secs();
                        if bridge_port.is_some() {
                            ctx.request_repaint_after(Duration::from_millis(500));
                        }
                        let set_act = render_settings_view(
                            ui,
                            &palette,
                            self.yt_logged_in,
                            self.yt_auth_busy,
                            self.yt_auth_error.as_deref(),
                            bridge_port,
                            bridge_remaining,
                            &mut self.show_manual_cookie,
                            self.account_library.as_ref(),
                            self.account_library_loading,
                            &mut self.cookie_input,
                            &mut self.cookie_file_path,
                            &mut self.discord_enabled_ui,
                            &discord_status,
                            self.persistence.timeline_style,
                            self.persistence.startup_player_mode,
                            &self.persistence.equalizer,
                            &mut self.persistence.karaoke_lyrics_beta,
                            &audio,
                            cur_track,
                            audio.is_playing,
                        );

                        match set_act {
                            SettingsAction::StartBrowserBridge => {
                                self.start_browser_bridge(ctx.clone());
                            }
                            SettingsAction::StopBrowserBridge => {
                                self.bridge.stop();
                                self.yt_auth_busy = false;
                                self.show_toast("Conexión local cancelada");
                            }
                            SettingsAction::OpenExtensionFolder => {
                                match open_extension_folder() {
                                    Ok(dir) => {
                                        self.show_toast(format!(
                                            "Carpeta abierta: {}",
                                            dir.display()
                                        ));
                                    }
                                    Err(e) => {
                                        self.yt_auth_error = Some(e);
                                    }
                                }
                            }
                            SettingsAction::OpenYoutubeMusicWeb => {
                                if let Err(e) = open_external_url("https://music.youtube.com") {
                                    self.yt_auth_error = Some(e);
                                }
                            }
                            SettingsAction::ConnectYoutubeCookies(raw) => {
                                self.connect_youtube_cookies(raw, ctx.clone());
                            }
                            SettingsAction::ImportCookiesFile(path) => {
                                match std::fs::read_to_string(&path) {
                                    Ok(contents) => {
                                        self.connect_youtube_cookies(contents, ctx.clone());
                                    }
                                    Err(e) => {
                                        self.yt_auth_error = Some(format!(
                                            "No se pudo leer el archivo «{path}»: {e}"
                                        ));
                                    }
                                }
                            }
                            SettingsAction::RefreshAccountLibrary => {
                                self.load_account_library(ctx.clone());
                                self.show_toast("Sincronizando biblioteca de YouTube Music…");
                            }
                            SettingsAction::LogoutYoutube => {
                                self.logout_youtube(ctx.clone());
                            }
                            SettingsAction::GoToLibrary => {
                                self.nav_tab = NavTab::Library;
                            }
                            SettingsAction::SetDiscordEnabled(enabled) => {
                                self.persistence.discord_rpc_enabled = enabled;
                                self.persistence.save();
                                self.discord
                                    .configure(enabled, DEFAULT_DISCORD_CLIENT_ID.to_string());
                                self.last_discord_key = None;
                                if enabled {
                                    self.sync_discord_presence(&audio, true);
                                    self.show_toast("Actividad en Discord activada");
                                } else {
                                    self.show_toast("Actividad en Discord desactivada");
                                }
                            }
                            SettingsAction::SetTimelineStyle(style) => {
                                self.persistence.timeline_style = style;
                                self.persistence.save();
                                self.show_toast(format!(
                                    "Línea de tiempo: {}",
                                    style.label()
                                ));
                            }
                            SettingsAction::SetStartupPlayerMode(mode) => {
                                self.persistence.startup_player_mode = mode;
                                self.persistence.save();
                                self.show_toast(format!(
                                    "Modo de inicio guardado: {}",
                                    mode.label()
                                ));
                            }
                            SettingsAction::PreviewPlayerMode(mode) => {
                                self.set_player_mode(mode, &ctx);
                            }
                            SettingsAction::ToggleEqualizer(enabled) => {
                                self.persistence.equalizer.enabled = enabled;
                                self.audio.set_equalizer(self.persistence.equalizer.clone());
                                self.persistence.save();
                                self.show_toast(if enabled {
                                    format!(
                                        "Ecualizador activado ({})",
                                        self.persistence.equalizer.preset.label()
                                    )
                                } else {
                                    "Ecualizador en bypass (desactivado)".to_string()
                                });
                            }
                            SettingsAction::OpenEqualizer => {
                                self.show_eq_dialog = true;
                            }
                            SettingsAction::SetKaraokeLyricsBeta(enabled) => {
                                self.persistence.karaoke_lyrics_beta = enabled;
                                self.persistence.save();
                                self.lyrics_state.line_focus.clear();
                                self.lyrics_state.smooth_scroll_y.clear();
                                self.show_toast(if enabled {
                                    "Letras Karaoke (Beta) activado"
                                } else {
                                    "Letras Karaoke (Beta) desactivado"
                                });
                            }
                            SettingsAction::OpenAboutDialog => {
                                self.show_about_dialog = true;
                            }
                            SettingsAction::None => {}
                        }
                    }

                    NavTab::Queue => {
                        let favs_ref = &self.persistence;
                        let fav_check = |id: &str| favs_ref.is_favorite(id);
                        let offline_ref = &self.offline;
                        let active_dl_ref = &self.active_downloads;
                        let queued_dl_ref = &self.download_queue;
                        let off_check = |id: &str| {
                            if offline_ref.is_saved(id) {
                                OfflineStatus::Saved
                            } else if let Some((_, p)) = active_dl_ref.get(id) {
                                OfflineStatus::Downloading(*p)
                            } else if queued_dl_ref.iter().any(|t| t.id == id) {
                                OfflineStatus::Queued
                            } else {
                                OfflineStatus::NotSaved
                            }
                        };

                        let q_act = render_queue_page(
                            ui,
                            &palette,
                            &self.queue,
                            self.queue_index,
                            audio.is_playing,
                            self.current_track.is_some(),
                            &fav_check,
                            &off_check,
                            &self.covers,
                            &mut lazy_covers,
                        );

                        match q_act {
                            QueuePageAction::PlayIndex(idx) => {
                                if let Some(t) = self.queue.get(idx).cloned() {
                                    self.queue_index = Some(idx);
                                    self.start_track_playback(t, &ctx);
                                }
                            }
                            QueuePageAction::RemoveIndex(idx) => {
                                if idx < self.queue.len() {
                                    self.queue.remove(idx);
                                    if let Some(qi) = self.queue_index {
                                        if idx < qi {
                                            self.queue_index = Some(qi - 1);
                                        } else if idx == qi {
                                            self.queue_index = None;
                                        }
                                    }
                                }
                            }
                            QueuePageAction::ToggleFavorite(t) => {
                                let added = self.persistence.toggle_favorite(&t);
                                self.show_toast(if added {
                                    "Guardada en favoritos"
                                } else {
                                    "Quitada de favoritos"
                                });
                            }
                            QueuePageAction::ToggleOffline(t) => {
                                self.toggle_track_offline(t, &ctx);
                            }
                            QueuePageAction::GenerateRadio => {
                                if let Some(t) = self.current_track.clone() {
                                    self.generate_radio(&t, ctx.clone());
                                }
                            }
                            QueuePageAction::ClearQueue => {
                                self.queue.clear();
                                self.queue_index = None;
                                self.show_toast("Cola limpiada");
                            }
                            QueuePageAction::None => {}
                        }
                    }
                }
            });

        // Floating live search suggestions & instant song/album previews
        self.render_search_suggestions_popup(&ctx);

        // Modal 10-band Graphic Equalizer dialog
        if render_equalizer_dialog(
            &ctx,
            &palette,
            &mut self.show_eq_dialog,
            &mut self.persistence.equalizer,
        ) {
            self.audio.set_equalizer(self.persistence.equalizer.clone());
            self.eq_dirty_save = true;
        }
        if self.eq_dirty_save && !ctx.input(|i| i.pointer.primary_down()) {
            self.persistence.save();
            self.eq_dirty_save = false;
        }

        // Modal About & Open-Source Licenses dialog
        if let Some(url) =
            render_about_licenses_dialog(&ctx, &palette, &mut self.show_about_dialog)
        {
            let _ = open_external_url(&url);
        }

        // Request thumbnails lazily for visible rows in virtualized lists (1,000+ tracks)
        for url in lazy_covers {
            self.request_image(&url, false, &ctx);
        }

        self.sync_taskbar_controls(&audio);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.taskbar = None;
        self.download_cancel.store(true, Ordering::SeqCst);
        self.bridge.stop();
        self.audio.stop();
        self.discord.shutdown();
        self.persistence.save();
    }
}

/// Builds a styled `LayoutJob` highlighting the user-typed prefix in bold (just like YouTube Music).
fn build_highlighted_suggestion_job(
    term: &str,
    typed_lower: &str,
    palette: &MaterialPalette,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let match_chars = term
        .chars()
        .zip(typed_lower.chars())
        .take_while(|(a, b)| a.to_lowercase().to_string() == b.to_string())
        .count();

    let split_byte = term
        .char_indices()
        .nth(match_chars)
        .map(|(i, _)| i)
        .unwrap_or(term.len());

    let (prefix, rest) = term.split_at(split_byte);
    if !prefix.is_empty() {
        job.append(
            prefix,
            0.0,
            egui::TextFormat {
                font_id: semibold_font(14.0),
                color: palette.on_surface,
                ..Default::default()
            },
        );
    }
    if !rest.is_empty() {
        job.append(
            rest,
            0.0,
            egui::TextFormat {
                font_id: regular_font(14.0),
                color: palette.on_surface_variant,
                ..Default::default()
            },
        );
    }
    job
}
