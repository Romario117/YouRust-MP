use crate::models::{LyricsData, SyncedLyricLine, SyncedLyricWord, Track};
use crate::ytm::YtmService;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibEntry {
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: Option<bool>,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    synced_lyrics: Option<String>,
}

/// Strip common YouTube/Music suffixes like "(Official Video)", "(feat. X)", "[Remastered]"
/// to maximize LRCLIB match rates.
pub fn clean_track_title(title: &str) -> String {
    let mut result = title.to_string();
    // Strip parenthetical / bracketed noise tokens
    let noise_keywords = [
        "official",
        "video",
        "audio",
        "lyric",
        "lyrics",
        "remaster",
        "feat.",
        "ft.",
        "hd",
        "4k",
        "mv",
        "visualizer",
        "en vivo",
        "live",
        "explicit",
        "clean",
        "album version",
        "radio edit",
    ];

    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut out = String::with_capacity(result.len());
        let mut chars = result.chars().peekable();
        while let Some(c) = chars.next() {
            if c == open {
                let mut inner = String::new();
                let mut depth = 1usize;
                for ic in chars.by_ref() {
                    if ic == open {
                        depth += 1;
                        inner.push(ic);
                    } else if ic == close {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                        inner.push(ic);
                    } else {
                        inner.push(ic);
                    }
                }
                let lower = inner.to_lowercase();
                if !noise_keywords.iter().any(|kw| lower.contains(kw)) {
                    out.push(open);
                    out.push_str(&inner);
                    out.push(close);
                }
            } else {
                out.push(c);
            }
        }
        result = out;
    }

    // Strip trailing " - Topic" or "- Official..."
    result
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

/// Parse standard LRC format (`[mm:ss.xx] line`, including multiple timestamps per line).
pub fn parse_lrc(raw: &str) -> Vec<SyncedLyricLine> {
    let mut lines = Vec::new();

    for raw_line in raw.lines() {
        let mut rest = raw_line.trim();
        let mut timestamps = Vec::new();

        while rest.starts_with('[') {
            if let Some(end) = rest.find(']') {
                let tag = &rest[1..end];
                if let Some(secs) = parse_lrc_timestamp(tag) {
                    timestamps.push(secs);
                    rest = &rest[end + 1..];
                    continue;
                }
            }
            break;
        }

        if timestamps.is_empty() {
            continue;
        }

        let raw_text = rest.trim();
        let (clean_text, parsed_words) = parse_enhanced_lrc_words(raw_text);
        for time_secs in timestamps {
            lines.push(SyncedLyricLine {
                time_secs,
                text: clean_text.clone(),
                words: parsed_words.clone(),
            });
        }
    }

    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    // Fill missing end_secs on the last word of Enhanced LRC lines using the next line's timestamp
    let len = lines.len();
    for i in 0..len {
        let next_start = lines.get(i + 1).map(|l| l.time_secs);
        if let Some(words) = lines[i].words.as_mut() {
            for w_idx in 0..words.len() {
                if words[w_idx].end_secs <= words[w_idx].start_secs {
                    let fallback_end = words
                        .get(w_idx + 1)
                        .map(|nw| nw.start_secs)
                        .or(next_start)
                        .unwrap_or(words[w_idx].start_secs + 0.65);
                    words[w_idx].end_secs = fallback_end.max(words[w_idx].start_secs + 0.12);
                }
            }
        }
    }
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<f32> {
    let (min_str, sec_part) = tag.split_once(':')?;
    let mins: f32 = min_str.trim().parse().ok()?;
    let secs: f32 = sec_part.trim().parse().ok()?;
    if mins < 0.0 || secs < 0.0 || secs >= 60.0 {
        return None;
    }
    Some(mins * 60.0 + secs)
}

/// Fetches synced/plain lyrics from LRCLIB first, falling back to YouTube Music native lyrics.
pub async fn fetch_lyrics(ytm: &YtmService, track: &Track) -> LyricsData {
    // 1. Try LRCLIB (best source for time-synced karaoke lyrics)
    if let Some(lrc) = fetch_lrclib(ytm.http(), track).await {
        if !lrc.is_empty() {
            // If LRCLIB returned synced lyrics, return right away!
            if lrc.synced.is_some() || lrc.instrumental {
                return lrc;
            }
            // Otherwise we already have plain lyrics from LRCLIB; return it cleanly
            return lrc;
        }
    }

    // 2. Fallback to YouTube Music native lyrics (Musixmatch / LyricFind via InnerTube)
    if let Ok(Some((body, footer))) = ytm.fetch_ytm_lyrics(&track.id).await {
        let cleaned = body.trim().to_string();
        if !cleaned.is_empty() {
            let source = if footer.trim().is_empty() {
                "YouTube Music".to_string()
            } else {
                format!("YouTube Music · {}", footer.trim())
            };
            return LyricsData {
                synced: None,
                plain: Some(cleaned),
                source,
                instrumental: false,
            };
        }
    }

    LyricsData::default()
}

async fn fetch_lrclib(http: &reqwest::Client, track: &Track) -> Option<LyricsData> {
    let clean_title = clean_track_title(&track.title);
    let artist = track.primary_artist();

    // 1a. Exact match via /api/get
    let mut get_url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        urlencoding::encode(&clean_title),
        urlencoding::encode(artist)
    );
    if let Some(dur) = track.duration_secs {
        get_url.push_str(&format!("&duration={dur}"));
    }

    if let Ok(resp) = http
        .get(&get_url)
        .timeout(std::time::Duration::from_secs(6))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(entry) = resp.json::<LrclibEntry>().await {
                if let Some(data) = lrclib_entry_to_lyrics(entry) {
                    return Some(data);
                }
            }
        }
    }

    // 1b. Fuzzy search via /api/search
    let search_url = format!(
        "https://lrclib.net/api/search?q={}",
        urlencoding::encode(&format!("{clean_title} {artist}"))
    );
    let resp = http
        .get(&search_url)
        .timeout(std::time::Duration::from_secs(6))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let entries: Vec<LrclibEntry> = resp.json().await.ok()?;
    if entries.is_empty() {
        return None;
    }

    let target_dur = track.duration_secs.map(|d| d as f64);
    let best = entries
        .into_iter()
        .filter(|e| {
            e.instrumental.unwrap_or(false)
                || e.synced_lyrics
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                || e.plain_lyrics
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
        })
        .min_by(|a, b| {
            let score = |e: &LrclibEntry| -> f64 {
                let synced_bonus = if e
                    .synced_lyrics
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                {
                    0.0
                } else {
                    15.0
                };
                let dur_penalty = match (target_dur, e.duration) {
                    (Some(t), Some(d)) => (t - d).abs(),
                    _ => 8.0,
                };
                synced_bonus + dur_penalty
            };
            score(a).total_cmp(&score(b))
        })?;

    lrclib_entry_to_lyrics(best)
}

fn lrclib_entry_to_lyrics(entry: LrclibEntry) -> Option<LyricsData> {
    if entry.instrumental.unwrap_or(false) {
        return Some(LyricsData {
            synced: None,
            plain: None,
            source: "LRCLIB · Instrumental".to_string(),
            instrumental: true,
        });
    }

    let synced = entry
        .synced_lyrics
        .as_deref()
        .map(parse_lrc)
        .filter(|v| !v.is_empty());

    let plain = entry
        .plain_lyrics
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if synced.is_none() && plain.is_none() {
        return None;
    }

    let source = if synced.is_some() {
        "Sincronizada · LRCLIB".to_string()
    } else {
        "LRCLIB".to_string()
    };

    Some(LyricsData {
        synced,
        plain,
        source,
        instrumental: false,
    })
}

/// Parses optional Enhanced LRC inline word timestamps (`<mm:ss.xx>word <mm:ss.xx>word2`).
/// Returns `(plain_line_text, Some(words))` if at least 2 word tags exist; otherwise `(raw, None)`.
fn parse_enhanced_lrc_words(raw: &str) -> (String, Option<Vec<SyncedLyricWord>>) {
    if !raw.contains('<') || !raw.contains('>') {
        return (raw.to_string(), None);
    }

    let mut words: Vec<SyncedLyricWord> = Vec::new();
    let mut rest = raw;

    while let Some(open) = rest.find('<') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('>') else {
            break;
        };
        let tag = &after_open[..close];
        if let Some(ts) = parse_lrc_timestamp(tag) {
            let content_start = &after_open[close + 1..];
            let next_open = content_start.find('<').unwrap_or(content_start.len());
            let word_text = content_start[..next_open].trim();
            if !word_text.is_empty() {
                if let Some(prev) = words.last_mut() {
                    if prev.end_secs <= prev.start_secs {
                        prev.end_secs = ts.max(prev.start_secs + 0.08);
                    }
                }
                words.push(SyncedLyricWord {
                    start_secs: ts,
                    end_secs: ts,
                    text: word_text.to_string(),
                });
            }
            rest = &content_start[next_open..];
        } else {
            rest = &after_open[close + 1..];
        }
    }

    if words.len() >= 2 {
        let joined = words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        (joined, Some(words))
    } else {
        (raw.to_string(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_multi_timestamp_lrc() {
        let sample = r#"
[ti:Test Song]
[00:05.50]First line
[00:10.00][01:02.25]Repeated chorus
[00:15.125]Second line
"#;
        let parsed = parse_lrc(sample);
        assert_eq!(parsed.len(), 4);
        assert!((parsed[0].time_secs - 5.5).abs() < 0.01);
        assert_eq!(parsed[0].text, "First line");
        assert!(parsed[0].words.is_none());
        assert!((parsed[1].time_secs - 10.0).abs() < 0.01);
        assert_eq!(parsed[1].text, "Repeated chorus");
        assert!((parsed[2].time_secs - 15.125).abs() < 0.01);
        assert!((parsed[3].time_secs - 62.25).abs() < 0.01);
        assert_eq!(parsed[3].text, "Repeated chorus");
    }

    #[test]
    fn parses_enhanced_word_level_lrc() {
        let sample = "[00:19.40]<00:19.40>You're <00:19.85>squawking <00:20.40>like <00:20.75>a <00:20.90>bird\n[00:22.00]Next line";
        let parsed = parse_lrc(sample);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].text, "You're squawking like a bird");
        let words = parsed[0].words.as_ref().expect("expected word timestamps");
        assert_eq!(words.len(), 5);
        assert_eq!(words[0].text, "You're");
        assert!((words[0].start_secs - 19.40).abs() < 0.01);
        assert!((words[0].end_secs - 19.85).abs() < 0.01);
        assert_eq!(words[4].text, "bird");
        assert!((words[4].end_secs - 22.00).abs() < 0.01);
    }

    #[test]
    fn cleans_youtube_title_suffixes() {
        assert_eq!(
            clean_track_title("Instant Crush (feat. Julian Casablancas) [Official Video]"),
            "Instant Crush"
        );
        assert_eq!(
            clean_track_title("Bohemian Rhapsody (Remastered 2011)"),
            "Bohemian Rhapsody"
        );
        assert_eq!(
            clean_track_title("Digital Love (Daft Punk)"),
            "Digital Love (Daft Punk)"
        );
    }
}
