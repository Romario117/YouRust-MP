use crate::models::{AudioStreamInfo, EQ_BAND_COUNT, EQ_FREQUENCIES, EqualizerSettings};
use anyhow::{Result, anyhow};
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, Player, Sample, SampleRate, Source};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tokio::runtime::Handle as TokioHandle;

const CHUNK_SIZE: u64 = 256 * 1024; // 256 KB per Range request
const MAX_CACHED_CHUNKS: usize = 24; // ~6 MB RAM cap per active audio stream
const PREFETCH_AHEAD_CHUNKS: u64 = 14; // ~3.5 MB lookahead (~3.5 min of 128 kbps AAC)
pub const AUDIO_BANDS: usize = 32;

type StreamDecoder = Decoder<ChunkedHttpSource>;
type BoxedAudioSource = Box<dyn Source<Item = Sample> + Send>;

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub is_playing: bool,
    pub is_paused: bool,
    pub is_loading: bool,
    pub has_track: bool,
    pub position_secs: f32,
    pub duration_secs: f32,
    pub buffered_fraction: f32,
    pub volume: f32,
    pub muted: bool,
    pub codec_label: String,
    pub error: Option<String>,
    pub audio_level: f32,
    pub audio_bass: f32,
    pub audio_treble: f32,
    pub audio_bands: [f32; AUDIO_BANDS],
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            is_playing: false,
            is_paused: false,
            is_loading: false,
            has_track: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            buffered_fraction: 0.0,
            volume: 0.85,
            muted: false,
            codec_label: String::new(),
            error: None,
            audio_level: 0.0,
            audio_bass: 0.0,
            audio_treble: 0.0,
            audio_bands: [0.0; AUDIO_BANDS],
        }
    }
}

#[derive(Default)]
struct VisualizerData {
    level: f32,
    bass: f32,
    treble: f32,
    ring: [f32; AUDIO_BANDS],
    cursor: usize,
}

#[derive(Default)]
struct AudioVisualizer {
    inner: Mutex<VisualizerData>,
}

impl AudioVisualizer {
    fn push_window(&self, rms: f32, bass_rms: f32, treble_rms: f32) {
        let norm = |v: f32, gain: f32| -> f32 { (v * gain).powf(0.72).clamp(0.0, 1.0) };
        let l = norm(rms, 3.2);
        let b = norm(bass_rms, 3.6);
        let t = norm(treble_rms, 4.2);

        if let Ok(mut d) = self.inner.lock() {
            let blend = |cur: f32, target: f32| -> f32 {
                let k = if target > cur { 0.58 } else { 0.24 };
                cur + (target - cur) * k
            };
            d.level = blend(d.level, l);
            d.bass = blend(d.bass, b);
            d.treble = blend(d.treble, t);
            let idx = d.cursor;
            d.ring[idx] = (l * 0.58 + b * 0.30 + t * 0.18).clamp(0.0, 1.0);
            d.cursor = (idx + 1) % AUDIO_BANDS;
        }
    }

    fn decay_idle(&self) {
        if let Ok(mut d) = self.inner.lock() {
            d.level *= 0.80;
            d.bass *= 0.80;
            d.treble *= 0.80;
            for v in &mut d.ring {
                *v *= 0.82;
            }
        }
    }

    fn clear(&self) {
        if let Ok(mut d) = self.inner.lock() {
            *d = VisualizerData::default();
        }
    }

    fn read_snapshot(&self) -> (f32, f32, f32, [f32; AUDIO_BANDS]) {
        if let Ok(d) = self.inner.lock() {
            let mut ordered = [0.0f32; AUDIO_BANDS];
            for (i, slot) in ordered.iter_mut().enumerate() {
                *slot = d.ring[(d.cursor + i) % AUDIO_BANDS];
            }
            (d.level, d.bass, d.treble, ordered)
        } else {
            (0.0, 0.0, 0.0, [0.0; AUDIO_BANDS])
        }
    }
}

const MAX_EQ_CHANNELS: usize = 8;

/// Thread-safe shared 10-band equalizer configuration using a lock-free version counter so
/// the real-time audio thread never locks a mutex unless the user changed a band/preset.
struct SharedEq {
    version: AtomicU64,
    settings: Mutex<EqualizerSettings>,
}

impl SharedEq {
    fn new(initial: EqualizerSettings) -> Self {
        Self {
            version: AtomicU64::new(1),
            settings: Mutex::new(initial),
        }
    }

    fn update(&self, settings: EqualizerSettings) {
        if let Ok(mut guard) = self.settings.lock() {
            *guard = settings;
        }
        self.version.fetch_add(1, Ordering::Release);
    }

    fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    fn snapshot(&self) -> EqualizerSettings {
        self.settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    active: bool,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            active: false,
        }
    }
}

impl BiquadCoeffs {
    fn peaking(freq_hz: f32, sample_rate: u32, gain_db: f32, q: f64) -> Self {
        if gain_db.abs() < 0.05 || sample_rate == 0 {
            return Self::default();
        }
        let fs = sample_rate as f64;
        let f0 = (freq_hz as f64).clamp(20.0, fs * 0.45);
        let a = 10.0f64.powf((gain_db.clamp(-12.0, 12.0) as f64) / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * f0 / fs;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;
        let inv = 1.0 / a0;

        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            active: true,
        }
    }

    fn low_shelf(freq_hz: f32, sample_rate: u32, gain_db: f32, slope: f64) -> Self {
        if gain_db.abs() < 0.05 || sample_rate == 0 {
            return Self::default();
        }
        let fs = sample_rate as f64;
        let f0 = (freq_hz as f64).clamp(20.0, fs * 0.45);
        let a = 10.0f64.powf((gain_db.clamp(-12.0, 12.0) as f64) / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * f0 / fs;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = (sin_w0 * 0.5) * ((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0).max(0.0).sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        let inv = 1.0 / a0;

        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            active: true,
        }
    }

    fn high_shelf(freq_hz: f32, sample_rate: u32, gain_db: f32, slope: f64) -> Self {
        if gain_db.abs() < 0.05 || sample_rate == 0 {
            return Self::default();
        }
        let fs = sample_rate as f64;
        let f0 = (freq_hz as f64).clamp(20.0, fs * 0.45);
        let a = 10.0f64.powf((gain_db.clamp(-12.0, 12.0) as f64) / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * f0 / fs;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = (sin_w0 * 0.5) * ((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0).max(0.0).sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
        let inv = 1.0 / a0;

        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            active: true,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

/// Real-time 10-band graphic equalizer DSP (Direct Form II Transposed in f64)
/// with independent per-channel state and transparent soft-knee anti-clipping.
struct EqProcessor {
    enabled: bool,
    preamp_lin: f64,
    sample_rate: u32,
    channels: usize,
    coeffs: [BiquadCoeffs; EQ_BAND_COUNT],
    states: [[BiquadState; MAX_EQ_CHANNELS]; EQ_BAND_COUNT],
    ch_cursor: usize,
}

impl EqProcessor {
    fn new(sample_rate: u32, channels: usize, settings: &EqualizerSettings) -> Self {
        let mut proc = Self {
            enabled: false,
            preamp_lin: 1.0,
            sample_rate: sample_rate.max(8000),
            channels: channels.clamp(1, MAX_EQ_CHANNELS),
            coeffs: [BiquadCoeffs::default(); EQ_BAND_COUNT],
            states: [[BiquadState::default(); MAX_EQ_CHANNELS]; EQ_BAND_COUNT],
            ch_cursor: 0,
        };
        proc.apply_settings(settings);
        proc
    }

    fn apply_settings(&mut self, settings: &EqualizerSettings) {
        let was_enabled = self.enabled;
        self.enabled = settings.enabled;
        self.preamp_lin = 10.0f64.powf(settings.effective_preamp_db() as f64 / 20.0);

        for (i, &freq) in EQ_FREQUENCIES.iter().enumerate() {
            let gain = settings.bands_db[i];
            self.coeffs[i] = match i {
                0 => BiquadCoeffs::low_shelf(freq, self.sample_rate, gain, 0.85),
                idx if idx == EQ_BAND_COUNT - 1 => {
                    BiquadCoeffs::high_shelf(freq, self.sample_rate, gain, 0.85)
                }
                _ => BiquadCoeffs::peaking(freq, self.sample_rate, gain, 1.41421356),
            };
        }

        if !was_enabled && self.enabled {
            self.reset_state();
        }
    }

    fn reset_state(&mut self) {
        self.states = [[BiquadState::default(); MAX_EQ_CHANNELS]; EQ_BAND_COUNT];
        self.ch_cursor = 0;
    }

    #[inline]
    fn process_sample(&mut self, sample: Sample) -> Sample {
        if !self.enabled {
            return sample;
        }
        let ch = self.ch_cursor;
        self.ch_cursor = (ch + 1) % self.channels;

        let mut x = (sample as f64) * self.preamp_lin;
        for band in 0..EQ_BAND_COUNT {
            let c = &self.coeffs[band];
            if !c.active {
                continue;
            }
            let st = &mut self.states[band][ch];
            let y = c.b0 * x + st.z1;
            st.z1 = c.b1 * x - c.a1 * y + st.z2;
            st.z2 = c.b2 * x - c.a2 * y;
            x = y;
        }

        soft_limit(x)
    }
}

#[inline]
fn soft_limit(x: f64) -> f32 {
    const THRESH: f64 = 0.92;
    const HEADROOM: f64 = 0.08;
    let abs = x.abs();
    if abs <= THRESH {
        x as f32
    } else {
        let excess = (abs - THRESH) / HEADROOM;
        let shaped = THRESH + HEADROOM * excess.tanh();
        (shaped * x.signum()) as f32
    }
}

/// Zero-allocation PCM tap wrapping the decoded `rodio::Source` to apply real-time 10-band
/// Biquad EQ and compute live RMS, bass, treble, and rolling waveform energy while preserving
/// full sample-accurate seeking.
struct AnalyzerSource<S> {
    inner: S,
    viz: Arc<AudioVisualizer>,
    shared_eq: Arc<SharedEq>,
    eq_version: u64,
    eq: EqProcessor,
    lp_state: f32,
    sum_sq: f32,
    bass_sq: f32,
    treble_sq: f32,
    count: u32,
}

impl<S: Source> AnalyzerSource<S> {
    fn new(inner: S, viz: Arc<AudioVisualizer>, shared_eq: Arc<SharedEq>) -> Self {
        let sr = inner.sample_rate().get();
        let ch = inner.channels().get() as usize;
        let eq_version = shared_eq.version();
        let settings = shared_eq.snapshot();
        let eq = EqProcessor::new(sr, ch, &settings);
        Self {
            inner,
            viz,
            shared_eq,
            eq_version,
            eq,
            lp_state: 0.0,
            sum_sq: 0.0,
            bass_sq: 0.0,
            treble_sq: 0.0,
            count: 0,
        }
    }
}

impl<S: Iterator<Item = Sample>> Iterator for AnalyzerSource<S> {
    type Item = Sample;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let raw = self.inner.next()?;

        let ver = self.shared_eq.version();
        if ver != self.eq_version {
            self.eq_version = ver;
            let settings = self.shared_eq.snapshot();
            self.eq.apply_settings(&settings);
        }

        let s = self.eq.process_sample(raw);

        // 1-pole low-pass split (~300 Hz at 44.1 kHz stereo) for bass vs highs
        self.lp_state += 0.045 * (s - self.lp_state);
        let low = self.lp_state;
        let high = s - low;

        self.sum_sq += s * s;
        self.bass_sq += low * low;
        self.treble_sq += high * high;
        self.count += 1;

        if self.count >= 1024 {
            let n = self.count as f32;
            let rms = (self.sum_sq / n).sqrt();
            let bass_rms = (self.bass_sq / n).sqrt();
            let treble_rms = (self.treble_sq / n).sqrt();
            self.viz.push_window(rms, bass_rms, treble_rms);
            self.sum_sq = 0.0;
            self.bass_sq = 0.0;
            self.treble_sq = 0.0;
            self.count = 0;
        }
        Some(s)
    }
}

impl<S: Source> Source for AnalyzerSource<S> {
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    #[inline]
    fn try_seek(&mut self, pos: Duration) -> std::result::Result<(), rodio::source::SeekError> {
        self.eq.reset_state();
        self.lp_state = 0.0;
        self.sum_sq = 0.0;
        self.bass_sq = 0.0;
        self.treble_sq = 0.0;
        self.count = 0;
        self.inner.try_seek(pos)
    }
}

enum AudioCommand {
    Attach {
        generation: u64,
        source: BoxedAudioSource,
        duration_secs: f32,
        codec_label: String,
    },
    TogglePlay,
    Stop,
    Seek(f32),
    SetVolume(f32),
    SetMuted(bool),
}

/// Progressive HTTP Range-chunked `Read + Seek` audio stream built specifically for YouTube's
/// `googlevideo.com` servers (which require ranged byte requests and support instant seeking).
pub struct ChunkedHttpSource {
    rt: TokioHandle,
    http: reqwest::Client,
    url: String,
    total_len: u64,
    pos: u64,
    cache: Arc<Mutex<HashMap<u64, Arc<Vec<u8>>>>>,
    current_chunk: Arc<AtomicU64>,
    prefetch_cursor: Arc<AtomicU64>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for ChunkedHttpSource {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

impl ChunkedHttpSource {
    pub async fn open(
        rt: TokioHandle,
        http: reqwest::Client,
        url: String,
        known_len: Option<u64>,
        on_buffered: Arc<dyn Fn(f32) + Send + Sync>,
    ) -> Result<Self> {
        let (first_chunk, detected_total) = fetch_range_chunk(&http, &url, 0, CHUNK_SIZE - 1).await?;
        if first_chunk.is_empty() {
            return Err(anyhow!("El flujo de audio está vacío"));
        }

        let total_len = detected_total
            .or(known_len)
            .unwrap_or(first_chunk.len() as u64)
            .max(first_chunk.len() as u64);

        let mut initial_map = HashMap::new();
        initial_map.insert(0, Arc::new(first_chunk));
        let cache = Arc::new(Mutex::new(initial_map));
        let current_chunk = Arc::new(AtomicU64::new(0));
        let prefetch_cursor = Arc::new(AtomicU64::new(1));
        let cancelled = Arc::new(AtomicBool::new(false));

        let total_chunks = total_len.div_ceil(CHUNK_SIZE).max(1);
        on_buffered((1.0 / total_chunks as f32).clamp(0.0, 1.0));

        // Bounded lookahead prefetcher so playback stays stutter-free without hoarding huge mixes in RAM
        let bg_http = http.clone();
        let bg_url = url.clone();
        let bg_cache = Arc::clone(&cache);
        let bg_cur_chunk = Arc::clone(&current_chunk);
        let bg_cursor = Arc::clone(&prefetch_cursor);
        let bg_cancel = Arc::clone(&cancelled);
        let bg_cb = Arc::clone(&on_buffered);

        rt.spawn(async move {
            loop {
                if bg_cancel.load(Ordering::Relaxed) {
                    break;
                }

                let play_idx = bg_cur_chunk.load(Ordering::Relaxed);
                let window_end = (play_idx + PREFETCH_AHEAD_CHUNKS).min(total_chunks);
                let start_idx = bg_cursor
                    .load(Ordering::Relaxed)
                    .clamp(play_idx, total_chunks.saturating_sub(1));

                let next_missing = {
                    let guard = bg_cache.lock().unwrap();
                    let mut found = None;
                    for idx in start_idx..window_end {
                        if !guard.contains_key(&idx) {
                            found = Some(idx);
                            break;
                        }
                    }
                    if found.is_none() {
                        for idx in play_idx..start_idx.min(window_end) {
                            if !guard.contains_key(&idx) {
                                found = Some(idx);
                                break;
                            }
                        }
                    }
                    found
                };

                let Some(idx) = next_missing else {
                    if window_end >= total_chunks {
                        bg_cb(1.0);
                        // Still sleep briefly in case user seeks backward to an evicted chunk
                        tokio::time::sleep(Duration::from_millis(600)).await;
                    } else {
                        bg_cb((window_end as f32 / total_chunks as f32).clamp(0.0, 1.0));
                        tokio::time::sleep(Duration::from_millis(350)).await;
                    }
                    continue;
                };

                let byte_start = idx * CHUNK_SIZE;
                let byte_end = ((idx + 1) * CHUNK_SIZE - 1).min(total_len - 1);

                let mut fetched = None;
                for attempt in 0..3 {
                    if bg_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match fetch_range_chunk(&bg_http, &bg_url, byte_start, byte_end).await {
                        Ok((data, _)) if !data.is_empty() => {
                            fetched = Some(data);
                            break;
                        }
                        _ => {
                            tokio::time::sleep(Duration::from_millis(180 * (attempt + 1))).await;
                        }
                    }
                }

                if let Some(data) = fetched {
                    let cur = bg_cur_chunk.load(Ordering::Relaxed);
                    let high_water = {
                        let mut guard = bg_cache.lock().unwrap();
                        insert_chunk_bounded(&mut guard, idx, Arc::new(data), cur);
                        let mut reach = cur;
                        while reach < total_chunks && guard.contains_key(&reach) {
                            reach += 1;
                        }
                        reach
                    };
                    let frac = (high_water as f32 / total_chunks as f32).clamp(0.0, 1.0);
                    bg_cb(frac);
                    bg_cursor.store((idx + 1).min(total_chunks.saturating_sub(1)), Ordering::Relaxed);
                } else {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        });

        Ok(Self {
            rt,
            http,
            url,
            total_len,
            pos: 0,
            cache,
            current_chunk,
            prefetch_cursor,
            cancelled,
        })
    }

    pub fn byte_len(&self) -> u64 {
        self.total_len
    }

    fn get_or_fetch_chunk(&self, chunk_idx: u64) -> io::Result<Arc<Vec<u8>>> {
        if let Ok(guard) = self.cache.lock() {
            if let Some(existing) = guard.get(&chunk_idx) {
                return Ok(Arc::clone(existing));
            }
        }

        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "stream cancelled"));
        }

        let total_chunks = self.total_len.div_ceil(CHUNK_SIZE).max(1);
        self.prefetch_cursor
            .store((chunk_idx + 1).min(total_chunks.saturating_sub(1)), Ordering::Relaxed);

        let byte_start = chunk_idx * CHUNK_SIZE;
        let byte_end = ((chunk_idx + 1) * CHUNK_SIZE - 1).min(self.total_len.saturating_sub(1));
        if byte_start >= self.total_len {
            return Ok(Arc::new(Vec::new()));
        }

        let http = self.http.clone();
        let url = self.url.clone();

        let data = self
            .rt
            .block_on(async move {
                let mut last_err = None;
                for attempt in 0..3 {
                    match fetch_range_chunk(&http, &url, byte_start, byte_end).await {
                        Ok((bytes, _)) if !bytes.is_empty() => return Ok(bytes),
                        Ok(_) => last_err = Some(anyhow!("Chunk vacío")),
                        Err(e) => last_err = Some(e),
                    }
                    tokio::time::sleep(Duration::from_millis(120 * (attempt + 1))).await;
                }
                Err(last_err.unwrap_or_else(|| anyhow!("Error leyendo rango HTTP")))
            })
            .map_err(|e| io::Error::other(e.to_string()))?;

        let arc = Arc::new(data);
        if let Ok(mut guard) = self.cache.lock() {
            let cur = self.current_chunk.load(Ordering::Relaxed);
            insert_chunk_bounded(&mut guard, chunk_idx, Arc::clone(&arc), cur);
        }
        Ok(arc)
    }
}

/// Inserts a chunk while keeping RAM capped at `MAX_CACHED_CHUNKS` (~6 MB).
/// Always preserves chunk 0 (container header) and chunks closest to playback.
fn insert_chunk_bounded(
    cache: &mut HashMap<u64, Arc<Vec<u8>>>,
    chunk_idx: u64,
    data: Arc<Vec<u8>>,
    play_chunk: u64,
) {
    cache.insert(chunk_idx, data);
    while cache.len() > MAX_CACHED_CHUNKS {
        let victim = cache
            .keys()
            .copied()
            .filter(|&k| k != 0 && k != chunk_idx && k != play_chunk)
            .max_by_key(|&k| {
                // Prefer evicting already-played chunks behind playback before lookahead chunks
                if k + 2 < play_chunk {
                    1_000_000 + (play_chunk - k)
                } else {
                    k.abs_diff(play_chunk)
                }
            });
        if let Some(v) = victim {
            cache.remove(&v);
        } else {
            break;
        }
    }
}

impl Read for ChunkedHttpSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.total_len {
            return Ok(0);
        }

        let chunk_idx = self.pos / CHUNK_SIZE;
        self.current_chunk.store(chunk_idx, Ordering::Relaxed);
        let offset = (self.pos % CHUNK_SIZE) as usize;
        let chunk = self.get_or_fetch_chunk(chunk_idx)?;
        if offset >= chunk.len() {
            return Ok(0);
        }

        let available = chunk.len() - offset;
        let to_copy = available.min(buf.len());
        buf[..to_copy].copy_from_slice(&chunk[offset..offset + to_copy]);
        self.pos += to_copy as u64;
        Ok(to_copy)
    }
}

impl Seek for ChunkedHttpSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let new_pos: i128 = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(delta) => self.total_len as i128 + delta as i128,
            SeekFrom::Current(delta) => self.pos as i128 + delta as i128,
        };
        if new_pos < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before start of stream",
            ));
        }
        self.pos = (new_pos as u64).min(self.total_len);
        self.current_chunk
            .store(self.pos / CHUNK_SIZE, Ordering::Relaxed);
        Ok(self.pos)
    }
}

async fn fetch_range_chunk(
    http: &reqwest::Client,
    url: &str,
    start: u64,
    end: u64,
) -> Result<(Vec<u8>, Option<u64>)> {
    let range_hdr = format!("bytes={start}-{end}");
    let resp = http
        .get(url)
        .header("Range", &range_hdr)
        .timeout(Duration::from_secs(12))
        .send()
        .await?;

    if resp.status().is_success() {
        let total = parse_content_range_total(resp.headers().get("content-range"));
        let bytes = resp.bytes().await?.to_vec();
        return Ok((bytes, total));
    }

    // Fallback: YouTube also accepts `&range=start-end` query parameter
    let ranged_url = format!("{url}&range={start}-{end}");
    let resp2 = http
        .get(&ranged_url)
        .timeout(Duration::from_secs(12))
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

pub struct AudioEngine {
    cmd_tx: mpsc::Sender<AudioCommand>,
    state: Arc<Mutex<AudioSnapshot>>,
    visualizer: Arc<AudioVisualizer>,
    shared_eq: Arc<SharedEq>,
    generation: Arc<AtomicU64>,
    finished_flag: Arc<AtomicBool>,
    http_client: reqwest::Client,
}

#[derive(Clone)]
pub struct AudioLoader {
    cmd_tx: mpsc::Sender<AudioCommand>,
    state: Arc<Mutex<AudioSnapshot>>,
    generation: Arc<AtomicU64>,
    http_client: reqwest::Client,
}

impl AudioLoader {
    pub fn set_load_error(&self, gen_id: u64, err: String) {
        if self.generation.load(Ordering::SeqCst) != gen_id {
            return;
        }
        if let Ok(mut s) = self.state.lock() {
            s.is_loading = false;
            s.is_playing = false;
            s.is_paused = false;
            s.error = Some(err);
        }
    }

    pub fn start_stream(
        &self,
        rt: &TokioHandle,
        gen_id: u64,
        info: AudioStreamInfo,
        fallback_duration: Option<f32>,
    ) {
        let cmd_tx = self.cmd_tx.clone();
        let state = Arc::clone(&self.state);
        let generation = Arc::clone(&self.generation);
        let client = self.http_client.clone();
        let rt_for_source = rt.clone();

        rt.spawn(async move {
            let result = open_stream_decoder(
                rt_for_source,
                client,
                &info,
                fallback_duration,
                gen_id,
                Arc::clone(&state),
                Arc::clone(&generation),
            )
            .await;

            if generation.load(Ordering::SeqCst) != gen_id {
                return;
            }

            match result {
                Ok((decoder, duration_secs)) => {
                    let _ = cmd_tx.send(AudioCommand::Attach {
                        generation: gen_id,
                        source: Box::new(decoder),
                        duration_secs,
                        codec_label: info.codec_label,
                    });
                }
                Err(e) => {
                    if let Ok(mut s) = state.lock() {
                        s.is_loading = false;
                        s.is_playing = false;
                        s.error = Some(format!("No se pudo decodificar el audio: {e}"));
                    }
                }
            }
        });
    }

    /// Plays an offline-cached local audio file directly from disk with zero network access,
    /// full seeking, and live PCM visualization.
    pub fn start_local_file(
        &self,
        rt: &TokioHandle,
        gen_id: u64,
        path: PathBuf,
        format_hint: String,
        codec_label: String,
        fallback_duration: Option<f32>,
    ) {
        let cmd_tx = self.cmd_tx.clone();
        let state = Arc::clone(&self.state);
        let generation = Arc::clone(&self.generation);

        rt.spawn(async move {
            let hint_clone = format_hint.clone();
            let expected_dur = fallback_duration.unwrap_or(0.0);
            let res = tokio::task::spawn_blocking(move || -> Result<(BoxedAudioSource, f32)> {
                let file = File::open(&path)
                    .map_err(|e| anyhow!("No se pudo abrir el archivo offline: {e}"))?;
                let byte_len = file
                    .metadata()
                    .map_err(|e| anyhow!("Error leyendo metadatos del archivo: {e}"))?
                    .len();
                let reader = BufReader::new(file);
                let decoder = Decoder::builder()
                    .with_data(reader)
                    .with_byte_len(byte_len)
                    .with_seekable(true)
                    .with_hint(&hint_clone)
                    .with_gapless(true)
                    .build()
                    .map_err(|e| anyhow!("No se pudo decodificar el archivo offline ({hint_clone}): {e}"))?;

                let dur = decoder
                    .total_duration()
                    .map(|d| d.as_secs_f32())
                    .filter(|d| *d > 0.5)
                    .unwrap_or(expected_dur);

                Ok((Box::new(decoder) as BoxedAudioSource, dur))
            })
            .await
            .map_err(|e| anyhow!("Error interno del decodificador local: {e}"))
            .and_then(|inner| inner);

            if generation.load(Ordering::SeqCst) != gen_id {
                return;
            }

            match res {
                Ok((source, duration_secs)) => {
                    if let Ok(mut s) = state.lock() {
                        s.buffered_fraction = 1.0;
                    }
                    let label = if codec_label.is_empty() {
                        "Offline".to_string()
                    } else {
                        format!("Offline · {codec_label}")
                    };
                    let _ = cmd_tx.send(AudioCommand::Attach {
                        generation: gen_id,
                        source,
                        duration_secs,
                        codec_label: label,
                    });
                }
                Err(e) => {
                    if let Ok(mut s) = state.lock() {
                        s.is_loading = false;
                        s.is_playing = false;
                        s.error = Some(e.to_string());
                    }
                }
            }
        });
    }
}

impl AudioEngine {
    pub fn clone_loader(&self) -> AudioLoader {
        AudioLoader {
            cmd_tx: self.cmd_tx.clone(),
            state: Arc::clone(&self.state),
            generation: Arc::clone(&self.generation),
            http_client: self.http_client.clone(),
        }
    }

    pub fn new(initial_volume: f32, initial_eq: EqualizerSettings) -> Self {
        let initial_vol = initial_volume.clamp(0.0, 1.0);
        let state = Arc::new(Mutex::new(AudioSnapshot {
            volume: initial_vol,
            ..Default::default()
        }));
        let visualizer = Arc::new(AudioVisualizer::default());
        let shared_eq = Arc::new(SharedEq::new(initial_eq));
        let generation = Arc::new(AtomicU64::new(0));
        let finished_flag = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioCommand>();

        let state_thread = Arc::clone(&state);
        let viz_thread = Arc::clone(&visualizer);
        let eq_thread = Arc::clone(&shared_eq);
        let gen_thread = Arc::clone(&generation);
        let finished_thread = Arc::clone(&finished_flag);

        let _ = std::thread::Builder::new()
            .name("ytm-audio-engine".to_string())
            .spawn(move || {
                audio_thread_loop(
                    cmd_rx,
                    state_thread,
                    viz_thread,
                    eq_thread,
                    gen_thread,
                    finished_thread,
                    initial_vol,
                );
            });

        let http_client = reqwest::Client::builder()
            .pool_max_idle_per_host(2)
            .pool_idle_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            cmd_tx,
            state,
            visualizer,
            shared_eq,
            generation,
            finished_flag,
            http_client,
        }
    }

    pub fn set_equalizer(&self, settings: EqualizerSettings) {
        self.shared_eq.update(settings);
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        let mut snap = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        if snap.is_playing && !snap.muted {
            let (lvl, bass, treble, bands) = self.visualizer.read_snapshot();
            snap.audio_level = lvl;
            snap.audio_bass = bass;
            snap.audio_treble = treble;
            snap.audio_bands = bands;
        } else {
            self.visualizer.decay_idle();
            let (lvl, bass, treble, bands) = self.visualizer.read_snapshot();
            snap.audio_level = lvl;
            snap.audio_bass = bass;
            snap.audio_treble = treble;
            snap.audio_bands = bands;
        }
        snap
    }

    pub fn take_track_finished(&self) -> bool {
        self.finished_flag.swap(false, Ordering::SeqCst)
    }

    pub fn begin_loading(&self, expected_duration: Option<f32>) -> u64 {
        let gen_id = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.finished_flag.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.send(AudioCommand::Stop);
        if let Ok(mut s) = self.state.lock() {
            s.is_loading = true;
            s.is_playing = false;
            s.is_paused = false;
            s.has_track = true;
            s.position_secs = 0.0;
            s.duration_secs = expected_duration.unwrap_or(0.0);
            s.buffered_fraction = 0.0;
            s.codec_label.clear();
            s.error = None;
        }
        gen_id
    }

    pub fn toggle_play(&self) {
        let _ = self.cmd_tx.send(AudioCommand::TogglePlay);
    }

    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.finished_flag.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.send(AudioCommand::Stop);
        if let Ok(mut s) = self.state.lock() {
            s.is_loading = false;
            s.is_playing = false;
            s.is_paused = false;
            s.position_secs = 0.0;
            s.buffered_fraction = 0.0;
        }
    }

    pub fn seek(&self, seconds: f32) {
        let clamped = seconds.max(0.0);
        if let Ok(mut s) = self.state.lock() {
            s.position_secs = if s.duration_secs > 0.0 {
                clamped.min(s.duration_secs)
            } else {
                clamped
            };
        }
        let _ = self.cmd_tx.send(AudioCommand::Seek(clamped));
    }

    pub fn set_volume(&self, volume: f32) {
        let v = volume.clamp(0.0, 1.0);
        if let Ok(mut s) = self.state.lock() {
            s.volume = v;
            if v > 0.0 {
                s.muted = false;
            }
        }
        let _ = self.cmd_tx.send(AudioCommand::SetVolume(v));
    }

    pub fn toggle_mute(&self) {
        let new_muted = if let Ok(mut s) = self.state.lock() {
            s.muted = !s.muted;
            s.muted
        } else {
            false
        };
        let _ = self.cmd_tx.send(AudioCommand::SetMuted(new_muted));
    }
}

async fn open_stream_decoder(
    rt: TokioHandle,
    client: reqwest::Client,
    info: &AudioStreamInfo,
    fallback_duration: Option<f32>,
    gen_id: u64,
    state: Arc<Mutex<AudioSnapshot>>,
    generation: Arc<AtomicU64>,
) -> Result<(StreamDecoder, f32)> {
    let progress_state = Arc::clone(&state);
    let progress_gen = Arc::clone(&generation);

    let on_buffered: Arc<dyn Fn(f32) + Send + Sync> = Arc::new(move |frac| {
        if progress_gen.load(Ordering::Relaxed) != gen_id {
            return;
        }
        if let Ok(mut s) = progress_state.lock() {
            if frac > s.buffered_fraction {
                s.buffered_fraction = frac;
            }
        }
    });

    let source = ChunkedHttpSource::open(
        rt,
        client,
        info.url.clone(),
        info.content_length,
        on_buffered,
    )
    .await?;

    let byte_len = source.byte_len();
    let hint = info.format_hint.clone();
    let expected_dur = info.duration_secs.or(fallback_duration).unwrap_or(0.0);

    let (decoder, detected_dur) = tokio::task::spawn_blocking(move || -> Result<(StreamDecoder, f32)> {
        let decoder = Decoder::builder()
            .with_data(source)
            .with_byte_len(byte_len)
            .with_seekable(true)
            .with_hint(&hint)
            .with_gapless(true)
            .build()
            .map_err(|e| anyhow!("Symphonia no pudo abrir el contenedor ({hint}): {e}"))?;

        let dur = decoder
            .total_duration()
            .map(|d| d.as_secs_f32())
            .filter(|d| *d > 0.5)
            .unwrap_or(expected_dur);

        Ok((decoder, dur))
    })
    .await
    .map_err(|e| anyhow!("Error interno del decodificador: {e}"))??;

    Ok((decoder, detected_dur))
}

fn audio_thread_loop(
    cmd_rx: mpsc::Receiver<AudioCommand>,
    state: Arc<Mutex<AudioSnapshot>>,
    visualizer: Arc<AudioVisualizer>,
    shared_eq: Arc<SharedEq>,
    generation: Arc<AtomicU64>,
    finished_flag: Arc<AtomicBool>,
    initial_vol: f32,
) {
    let device_sink = match DeviceSinkBuilder::open_default_sink() {
        Ok(sink) => sink,
        Err(e) => {
            if let Ok(mut s) = state.lock() {
                s.error = Some(format!(
                    "No se encontró dispositivo de salida de audio en Windows: {e}"
                ));
            }
            while cmd_rx.recv().is_ok() {}
            return;
        }
    };

    let mut player: Option<Player> = None;
    let mut track_active = false;
    let mut current_volume = initial_vol;
    let mut is_muted = false;
    let mut current_duration = 0.0f32;

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(40)) {
            Ok(cmd) => match cmd {
                AudioCommand::Attach {
                    generation: gen_id,
                    source,
                    duration_secs,
                    codec_label,
                } => {
                    if generation.load(Ordering::SeqCst) != gen_id {
                        continue;
                    }
                    if let Some(old) = player.take() {
                        old.stop();
                    }
                    let new_player = Player::connect_new(device_sink.mixer());
                    let eff_vol = if is_muted { 0.0 } else { current_volume };
                    new_player.set_volume(eff_vol);
                    visualizer.clear();
                    new_player.append(AnalyzerSource::new(
                        source,
                        Arc::clone(&visualizer),
                        Arc::clone(&shared_eq),
                    ));
                    new_player.play();

                    player = Some(new_player);
                    track_active = true;
                    current_duration = duration_secs;
                    finished_flag.store(false, Ordering::SeqCst);

                    if let Ok(mut s) = state.lock() {
                        s.is_loading = false;
                        s.is_playing = true;
                        s.is_paused = false;
                        s.has_track = true;
                        s.position_secs = 0.0;
                        if duration_secs > 0.0 {
                            s.duration_secs = duration_secs;
                        }
                        s.codec_label = codec_label;
                        s.error = None;
                    }
                }
                AudioCommand::TogglePlay => {
                    if let Some(p) = &player {
                        if p.is_paused() {
                            p.play();
                            if let Ok(mut s) = state.lock() {
                                s.is_playing = true;
                                s.is_paused = false;
                            }
                        } else {
                            p.pause();
                            if let Ok(mut s) = state.lock() {
                                s.is_playing = false;
                                s.is_paused = true;
                            }
                        }
                    }
                }
                AudioCommand::Stop => {
                    if let Some(old) = player.take() {
                        old.stop();
                    }
                    visualizer.clear();
                    track_active = false;
                    current_duration = 0.0;
                }
                AudioCommand::Seek(secs) => {
                    if let Some(p) = &player {
                        let clamped = if current_duration > 0.0 {
                            secs.clamp(0.0, (current_duration - 0.25).max(0.0))
                        } else {
                            secs.max(0.0)
                        };
                        let target = Duration::from_secs_f32(clamped);
                        if p.try_seek(target).is_ok() {
                            if let Ok(mut s) = state.lock() {
                                s.position_secs = clamped;
                            }
                        }
                    }
                }
                AudioCommand::SetVolume(vol) => {
                    current_volume = vol.clamp(0.0, 1.0);
                    if current_volume > 0.0 {
                        is_muted = false;
                    }
                    if let Some(p) = &player {
                        p.set_volume(if is_muted { 0.0 } else { current_volume });
                    }
                }
                AudioCommand::SetMuted(muted) => {
                    is_muted = muted;
                    if let Some(p) = &player {
                        p.set_volume(if is_muted { 0.0 } else { current_volume });
                    }
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if let Some(p) = &player {
            let empty = p.empty();
            let paused = p.is_paused();
            let pos = p.get_pos().as_secs_f32();

            if track_active && empty {
                track_active = false;
                finished_flag.store(true, Ordering::SeqCst);
                if let Ok(mut s) = state.lock() {
                    s.is_playing = false;
                    s.is_paused = false;
                    if s.duration_secs > 0.0 {
                        s.position_secs = s.duration_secs;
                    }
                }
            } else if track_active {
                if let Ok(mut s) = state.lock() {
                    s.is_playing = !paused;
                    s.is_paused = paused;
                    s.position_secs = if s.duration_secs > 0.0 {
                        pos.min(s.duration_secs)
                    } else {
                        pos
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure_sine_rms(proc: &mut EqProcessor, freq_hz: f32, sr: u32) -> f32 {
        let total = sr as usize; // 1 second mono
        let mut sum_sq = 0.0f64;
        let skip = total / 4; // settle filter transient
        for i in 0..total {
            let x = (2.0 * std::f32::consts::PI * freq_hz * (i as f32) / (sr as f32)).sin() * 0.25;
            let y = proc.process_sample(x) as f64;
            if i >= skip {
                sum_sq += y * y;
            }
        }
        (sum_sq / (total - skip) as f64).sqrt() as f32
    }

    #[test]
    fn eq_flat_preserves_unity_gain_and_band_boost_is_selective() {
        let sr = 48_000;
        let mut flat = EqualizerSettings::default();
        flat.enabled = true;
        let mut proc = EqProcessor::new(sr, 1, &flat);
        for i in 0..200 {
            let x = ((i as f32) * 0.1).sin() * 0.5;
            let y = proc.process_sample(x);
            assert!((y - x).abs() < 1e-5, "flat EQ altered sample: {x} -> {y}");
        }

        // Boost 1 kHz (band 5) by +10 dB without auto_preamp to verify frequency selectivity
        let mut boosted = EqualizerSettings::default();
        boosted.enabled = true;
        boosted.auto_preamp = false;
        boosted.bands_db[5] = 10.0;
        let mut proc_1k = EqProcessor::new(sr, 1, &boosted);
        let rms_1k = measure_sine_rms(&mut proc_1k, 1000.0, sr);
        proc_1k.reset_state();
        let rms_125 = measure_sine_rms(&mut proc_1k, 125.0, sr);

        let base_rms = 0.25 / std::f32::consts::SQRT_2;
        assert!(
            rms_1k > base_rms * 2.5,
            "1 kHz should be strongly boosted: {rms_1k} vs {base_rms}"
        );
        assert!(
            (rms_125 - base_rms).abs() < base_rms * 0.15,
            "125 Hz should remain near unity: {rms_125} vs {base_rms}"
        );
    }

    #[test]
    fn eq_soft_limiter_prevents_digital_clipping() {
        let mut extreme = EqualizerSettings::default();
        extreme.enabled = true;
        extreme.auto_preamp = false;
        extreme.preamp_db = 12.0;
        extreme.bands_db = [12.0; EQ_BAND_COUNT];
        let mut proc = EqProcessor::new(48_000, 2, &extreme);
        for i in 0..4000 {
            let x = ((i as f32) * 0.05).sin() * 0.95;
            let y = proc.process_sample(x);
            assert!(y.is_finite() && y.abs() <= 1.0, "output clipped: {y}");
        }
    }
}
