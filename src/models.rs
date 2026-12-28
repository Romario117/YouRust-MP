use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub duration_secs: Option<u32>,
    pub cover_url_hd: String,
    pub cover_url_thumb: String,
}

impl Track {
    pub fn primary_artist(&self) -> &str {
        self.artist
            .split([',', '&', '•'])
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.artist)
    }

    pub fn formatted_duration(&self) -> String {
        match self.duration_secs {
            Some(s) if s > 0 => format_time(s as f32),
            _ => "--:--".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlbumSummary {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u16>,
    pub cover_url: String,
}

#[derive(Debug, Clone)]
pub struct AlbumDetail {
    pub summary: AlbumSummary,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaylistSummary {
    pub id: String,
    pub title: String,
    pub author: String,
    pub track_count: Option<u64>,
    pub cover_url: String,
}

#[derive(Debug, Clone)]
pub struct PlaylistDetail {
    pub summary: PlaylistSummary,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default)]
pub struct AccountLibrary {
    pub liked_tracks: Vec<Track>,
    pub playlists: Vec<PlaylistSummary>,
    pub saved_albums: Vec<AlbumSummary>,
    pub history: Vec<Track>,
}

#[derive(Debug, Clone)]
pub struct DiscoverFeed {
    pub tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
}

#[derive(Debug, Clone)]
pub enum SuggestedItem {
    Track(Track),
    Album(AlbumSummary),
    Artist { name: String, cover_url: String },
    Playlist(PlaylistSummary),
}

#[derive(Debug, Clone, Default)]
pub struct SearchSuggestions {
    pub terms: Vec<String>,
    pub items: Vec<SuggestedItem>,
}

impl SearchSuggestions {
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && self.items.is_empty()
    }

    pub fn total_rows(&self) -> usize {
        self.terms.len() + self.items.len()
    }
}

#[derive(Debug, Clone)]
pub struct AudioStreamInfo {
    pub url: String,
    pub content_length: Option<u64>,
    pub duration_secs: Option<f32>,
    pub format_hint: String,
    pub codec_label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncedLyricWord {
    pub start_secs: f32,
    pub end_secs: f32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncedLyricLine {
    pub time_secs: f32,
    pub text: String,
    #[serde(default)]
    pub words: Option<Vec<SyncedLyricWord>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LyricsData {
    pub synced: Option<Vec<SyncedLyricLine>>,
    pub plain: Option<String>,
    pub source: String,
    pub instrumental: bool,
}

impl LyricsData {
    pub fn is_empty(&self) -> bool {
        !self.instrumental
            && self.synced.as_ref().is_none_or(Vec::is_empty)
            && self
                .plain
                .as_ref()
                .is_none_or(|p| p.trim().is_empty())
    }

    /// Returns the index of the currently active synced lyric line at `position_secs`.
    pub fn active_synced_index(&self, position_secs: f32) -> Option<usize> {
        let lines = self.synced.as_ref()?;
        if lines.is_empty() {
            return None;
        }
        // Small lookahead (0.18s) feels natural for singing along
        let t = position_secs + 0.18;
        let idx = lines.partition_point(|line| line.time_secs <= t);
        if idx == 0 {
            None
        } else {
            Some(idx - 1)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repetir: Desactivado",
            Self::All => "Repetir: Toda la cola",
            Self::One => "Repetir: Canción actual",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchFilter {
    Songs,
    Videos,
    Albums,
}

impl SearchFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Songs => "Canciones",
            Self::Videos => "Videos",
            Self::Albums => "Álbumes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TimelineStyle {
    Classic,
    #[default]
    Wave,
    Equalizer,
    LiquidGlass,
}

impl TimelineStyle {
    pub const ALL: [Self; 4] = [
        Self::Wave,
        Self::Equalizer,
        Self::LiquidGlass,
        Self::Classic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Wave => "Onda Expressive",
            Self::Equalizer => "Barras de ecualizador",
            Self::LiquidGlass => "Cristal líquido",
            Self::Classic => "Clásica",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Wave => "Onda fluida Material 3 que pulsa en vivo al ritmo de la música",
            Self::Equalizer => "Barras de ecualizador redondeadas a lo largo de la pista",
            Self::LiquidGlass => "Cápsula de cristal líquido con reflejos especulares y cáusticas",
            Self::Classic => "Línea de progreso minimalista clásica de Material Design 3",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlayerViewMode {
    #[default]
    Classic,
    Mini,
    Micro,
}

impl PlayerViewMode {
    pub const ALL: [Self; 3] = [Self::Classic, Self::Mini, Self::Micro];

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Clásico (por defecto)",
            Self::Mini => "Mini reproductor",
            Self::Micro => "Micro reproductor (Widget)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Classic => "Clásico",
            Self::Mini => "Mini",
            Self::Micro => "Widget",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Classic => "Ventana completa con Explorar, Biblioteca, Ahora sonando y barra inferior.",
            Self::Mini => "Reproductor vertical compacto con carátula HD, todos los controles y letra desplegable debajo.",
            Self::Micro => "Widget horizontal ultra compacto con controles esenciales y cola de reproducción debajo.",
        }
    }

    pub fn default_size(self) -> [f32; 2] {
        match self {
            Self::Classic => [1280.0, 820.0],
            Self::Mini => [368.0, 540.0],
            Self::Micro => [376.0, 176.0],
        }
    }

    pub fn expanded_size(self) -> [f32; 2] {
        match self {
            Self::Classic => [1280.0, 820.0],
            Self::Mini => [368.0, 776.0],
            Self::Micro => [376.0, 472.0],
        }
    }

    pub fn min_size(self) -> [f32; 2] {
        match self {
            Self::Classic => [920.0, 620.0],
            Self::Mini => [368.0, 540.0],
            Self::Micro => [376.0, 176.0],
        }
    }
}

pub const DEFAULT_DISCORD_CLIENT_ID: &str = "1585888722778329200";
pub const EQ_BAND_COUNT: usize = 10;
pub const EQ_FREQUENCIES: [f32; EQ_BAND_COUNT] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const EQ_LABELS: [&str; EQ_BAND_COUNT] = [
    "31", "62", "125", "250", "500", "1K", "2K", "4K", "8K", "16K",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EqPreset {
    #[default]
    Flat,
    BassBoost,
    Rock,
    Pop,
    Electronic,
    Vocal,
    Acoustic,
    Classical,
    Custom,
}

impl EqPreset {
    pub const SELECTABLE: [Self; 8] = [
        Self::Flat,
        Self::BassBoost,
        Self::Rock,
        Self::Pop,
        Self::Electronic,
        Self::Vocal,
        Self::Acoustic,
        Self::Classical,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Plano",
            Self::BassBoost => "Graves+",
            Self::Rock => "Rock",
            Self::Pop => "Pop",
            Self::Electronic => "Electrónica",
            Self::Vocal => "Vocal",
            Self::Acoustic => "Acústica",
            Self::Classical => "Clásica",
            Self::Custom => "Personalizado",
        }
    }

    pub fn gains_db(self) -> [f32; EQ_BAND_COUNT] {
        match self {
            Self::Flat | Self::Custom => [0.0; EQ_BAND_COUNT],
            Self::BassBoost => [6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.5, 1.0, 1.5],
            Self::Rock => [4.5, 3.0, 1.5, -1.0, -2.0, -0.5, 2.0, 3.5, 4.5, 4.0],
            Self::Pop => [-1.0, 1.5, 3.5, 4.0, 2.5, 0.0, -1.0, -0.5, 1.5, 2.5],
            Self::Electronic => [5.0, 4.0, 1.5, 0.0, -1.5, 1.0, 0.5, 2.0, 4.0, 5.0],
            Self::Vocal => [-2.5, -1.5, 0.0, 2.0, 4.0, 4.5, 3.5, 1.5, 0.0, -1.0],
            Self::Acoustic => [3.0, 2.5, 1.5, 0.5, 1.5, 1.5, 2.5, 3.0, 2.5, 1.5],
            Self::Classical => [3.5, 2.5, 1.5, 0.5, -1.0, -1.0, 0.0, 2.0, 3.0, 3.5],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqualizerSettings {
    pub enabled: bool,
    pub preamp_db: f32,
    pub auto_preamp: bool,
    pub bands_db: [f32; EQ_BAND_COUNT],
    pub preset: EqPreset,
}

impl Default for EqualizerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            auto_preamp: true,
            bands_db: [0.0; EQ_BAND_COUNT],
            preset: EqPreset::Flat,
        }
    }
}

impl EqualizerSettings {
    pub fn apply_preset(&mut self, preset: EqPreset) {
        self.preset = preset;
        if preset != EqPreset::Custom {
            self.bands_db = preset.gains_db();
        }
    }

    pub fn reset_flat(&mut self) {
        self.preamp_db = 0.0;
        self.bands_db = [0.0; EQ_BAND_COUNT];
        self.preset = EqPreset::Flat;
    }

    /// Computes effective preamp attenuation when auto-headroom protection is enabled.
    pub fn effective_preamp_db(&self) -> f32 {
        let max_boost = self
            .bands_db
            .iter()
            .copied()
            .fold(0.0f32, f32::max);
        let auto_cut = if self.auto_preamp {
            max_boost * 0.55
        } else {
            0.0
        };
        (self.preamp_db - auto_cut).clamp(-18.0, 12.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPersistence {
    pub favorites: Vec<Track>,
    pub recent: Vec<Track>,
    pub dark_mode: bool,
    pub dynamic_theme: bool,
    pub volume: f32,
    pub repeat_mode: RepeatMode,
    pub shuffle: bool,
    pub discord_rpc_enabled: bool,
    pub timeline_style: TimelineStyle,
    pub karaoke_lyrics_beta: bool,
    pub startup_player_mode: PlayerViewMode,
    pub compact_always_on_top: bool,
    pub equalizer: EqualizerSettings,
}

impl Default for AppPersistence {
    fn default() -> Self {
        Self {
            favorites: Vec::new(),
            recent: Vec::new(),
            dark_mode: true,
            dynamic_theme: true,
            volume: 0.85,
            repeat_mode: RepeatMode::Off,
            shuffle: false,
            discord_rpc_enabled: true,
            timeline_style: TimelineStyle::Wave,
            karaoke_lyrics_beta: false,
            startup_player_mode: PlayerViewMode::Classic,
            compact_always_on_top: true,
            equalizer: EqualizerSettings::default(),
        }
    }
}

impl AppPersistence {
    pub fn data_dir() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("com", "ytmusic-material", "YTMusicMaterial")?;
        let dir = dirs.data_local_dir().to_path_buf();
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }

    fn storage_path() -> Option<PathBuf> {
        Some(Self::data_dir()?.join("library.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::storage_path() else {
            return Self::default();
        };
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::storage_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn is_favorite(&self, track_id: &str) -> bool {
        self.favorites.iter().any(|t| t.id == track_id)
    }

    pub fn toggle_favorite(&mut self, track: &Track) -> bool {
        if let Some(pos) = self.favorites.iter().position(|t| t.id == track.id) {
            self.favorites.remove(pos);
            self.save();
            false
        } else {
            self.favorites.insert(0, track.clone());
            self.save();
            true
        }
    }

    pub fn record_recent(&mut self, track: &Track) {
        self.recent.retain(|t| t.id != track.id);
        self.recent.insert(0, track.clone());
        if self.recent.len() > 40 {
            self.recent.truncate(40);
        }
        self.save();
    }
}

pub fn format_time(seconds: f32) -> String {
    let total = seconds.max(0.0).floor() as u32;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_timeline_style_and_defaults_legacy_config() {
        let legacy_json = r#"{"dark_mode":true,"volume":0.75}"#;
        let parsed: AppPersistence = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.timeline_style, TimelineStyle::Wave);
        assert!(!parsed.karaoke_lyrics_beta);
        assert_eq!(parsed.startup_player_mode, PlayerViewMode::Classic);
        assert!(parsed.compact_always_on_top);
        assert!(!parsed.equalizer.enabled);
        assert_eq!(parsed.equalizer.preset, EqPreset::Flat);

        let mut cfg = AppPersistence::default();
        cfg.timeline_style = TimelineStyle::LiquidGlass;
        cfg.karaoke_lyrics_beta = true;
        cfg.startup_player_mode = PlayerViewMode::Micro;
        cfg.compact_always_on_top = false;
        cfg.equalizer.enabled = true;
        cfg.equalizer.apply_preset(EqPreset::Rock);
        cfg.equalizer.preamp_db = 1.5;
        let serialized = serde_json::to_string(&cfg).unwrap();
        let roundtrip: AppPersistence = serde_json::from_str(&serialized).unwrap();
        assert_eq!(roundtrip.timeline_style, TimelineStyle::LiquidGlass);
        assert!(roundtrip.karaoke_lyrics_beta);
        assert_eq!(roundtrip.startup_player_mode, PlayerViewMode::Micro);
        assert!(!roundtrip.compact_always_on_top);
        assert!(roundtrip.equalizer.enabled);
        assert_eq!(roundtrip.equalizer.preset, EqPreset::Rock);
        assert_eq!(roundtrip.equalizer.bands_db, EqPreset::Rock.gains_db());
        assert!((roundtrip.equalizer.preamp_db - 1.5).abs() < 1e-4);
    }
}
