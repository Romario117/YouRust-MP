use crate::icons::{Icon, paint_icon};
use crate::models::{LyricsData, SyncedLyricLine, SyncedLyricWord, Track, format_time};
use crate::offline::OfflineStatus;
use crate::theme::{MaterialPalette, with_alpha};
use crate::ui::widgets::{
    TrackRowAction, m3_chip, m3_pill_button, regular_font, semibold_font, track_row,
};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, TextureHandle, Ui, Vec2, pos2, vec2,
};
use std::collections::HashMap;
use std::f32::consts::PI;

#[derive(Debug, Default)]
pub struct LyricsViewState {
    pub last_track_id: Option<String>,
    pub last_active_line: Option<usize>,
    pub auto_scroll: bool,
    /// Smoothly animated 0..1 per-line focus weights for Apple Music karaoke transitions.
    pub line_focus: Vec<f32>,
    /// Per-scroll-area spring-eased vertical scroll offset.
    pub smooth_scroll_y: HashMap<String, f32>,
}

impl LyricsViewState {
    pub fn new() -> Self {
        Self {
            last_track_id: None,
            last_active_line: None,
            auto_scroll: true,
            line_focus: Vec::new(),
            smooth_scroll_y: HashMap::new(),
        }
    }

    pub fn reset_for_track(&mut self, track_id: &str) {
        if self.last_track_id.as_deref() != Some(track_id) {
            self.last_track_id = Some(track_id.to_string());
            self.last_active_line = None;
            self.auto_scroll = true;
            self.line_focus.clear();
            self.smooth_scroll_y.clear();
        }
    }
}

pub enum LyricsAction {
    None,
    Seek(f32),
    ReloadLyrics,
}

/// Renders the rich Material Design 3 Lyrics canvas (supports Classic synced mode,
/// Beta Apple Music word-sweep Karaoke mode, and plain-text YouTube Music fallback).
#[allow(clippy::too_many_arguments)]
pub fn render_lyrics_canvas(
    ui: &mut Ui,
    palette: &MaterialPalette,
    track: Option<&Track>,
    lyrics: Option<&LyricsData>,
    is_loading: bool,
    position_secs: f32,
    karaoke_beta: bool,
    state: &mut LyricsViewState,
    id_salt: &str,
    hero_scale: bool,
) -> LyricsAction {
    let mut action = LyricsAction::None;

    if let Some(t) = track {
        state.reset_for_track(&t.id);
    }

    // Header row inside the lyrics surface
    ui.horizontal(|ui| {
        let heading_sz = if hero_scale { 18.0 } else { 15.5 };
        ui.label(
            RichText::new("Letra")
                .font(semibold_font(heading_sz))
                .color(palette.on_surface),
        );

        if let Some(data) = lyrics {
            if !data.source.is_empty() {
                ui.add_space(6.0);
                Frame::new()
                    .fill(palette.surface_container_high)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&data.source)
                                .font(regular_font(11.0))
                                .color(palette.on_surface_variant),
                        );
                    });
            }
            if karaoke_beta && data.synced.is_some() {
                ui.add_space(4.0);
                Frame::new()
                    .fill(palette.secondary_container)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Karaoke · BETA")
                                .font(semibold_font(10.5))
                                .color(palette.on_secondary_container),
                        );
                    });
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(data) = lyrics {
                if data.synced.is_some() && !state.auto_scroll {
                    if m3_chip(ui, palette, "Sincronizar", true, Some(Icon::Refresh)).clicked() {
                        state.auto_scroll = true;
                        state.last_active_line = None;
                    }
                }
            }
        });
    });

    ui.add_space(8.0);

    let Some(_track) = track else {
        render_empty_lyrics_state(
            ui,
            palette,
            Icon::Lyrics,
            "Sin canción en reproducción",
            "Busca y reproduce cualquier canción de YouTube Music para ver su letra aquí.",
        );
        return action;
    };

    if is_loading {
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.spinner();
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Buscando letra sincronizada…")
                        .font(regular_font(14.0))
                        .color(palette.on_surface_variant),
                );
            });
        });
        return action;
    }

    let Some(data) = lyrics else {
        render_empty_lyrics_state(
            ui,
            palette,
            Icon::Lyrics,
            "Letra no cargada",
            "Intenta recargar la letra para esta canción.",
        );
        return action;
    };

    if data.instrumental {
        render_empty_lyrics_state(
            ui,
            palette,
            Icon::MusicNote,
            "Pista instrumental",
            "Esta canción es instrumental y no contiene letra cantada.",
        );
        return action;
    }

    if data.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            let (ir, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            paint_icon(ui.painter(), ir, Icon::Lyrics, palette.outline);
            ui.add_space(12.0);
            ui.label(
                RichText::new("No encontramos la letra de esta canción")
                    .font(semibold_font(15.0))
                    .color(palette.on_surface),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Es posible que sea una pista instrumental, un remix o un video sin letra registrada.")
                    .font(regular_font(13.0))
                    .color(palette.on_surface_variant),
            );
            ui.add_space(14.0);
            if m3_pill_button(ui, palette, Some(Icon::Refresh), "Reintentar", false).clicked() {
                action = LyricsAction::ReloadLyrics;
            }
        });
        return action;
    }

    // Detect manual user wheel scrolling over the lyrics area so auto-scroll doesn't fight them
    let area_rect = ui.available_rect_before_wrap();
    if let Some(hover) = ui.ctx().pointer_hover_pos() {
        if area_rect.contains(hover) {
            let wheel = ui.ctx().input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 2.0 {
                state.auto_scroll = false;
            }
        }
    }

    // 1. Time-synced lyrics (Apple Music Karaoke Beta OR Classic synced)
    if let Some(lines) = &data.synced {
        if karaoke_beta {
            return render_karaoke_apple_music_lyrics(
                ui,
                palette,
                lines,
                data.active_synced_index(position_secs),
                position_secs,
                state,
                id_salt,
                hero_scale,
            );
        }

        let active_idx = data.active_synced_index(position_secs);
        let active_changed = active_idx != state.last_active_line;
        if active_changed {
            state.last_active_line = active_idx;
        }

        let active_font_sz = if hero_scale { 21.5 } else { 17.5 };
        let normal_font_sz = if hero_scale { 16.5 } else { 14.2 };

        ScrollArea::vertical()
            .id_salt(id_salt)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(18.0);
                let avail_w = (ui.available_width() - 12.0).max(160.0);

                for (idx, line) in lines.iter().enumerate() {
                    let is_active = active_idx == Some(idx);
                    let is_past = active_idx.is_some_and(|a| idx < a);

                    let display_text = if line.text.is_empty() {
                        "•  •  •"
                    } else {
                        line.text.as_str()
                    };

                    let font = if is_active {
                        semibold_font(active_font_sz)
                    } else {
                        regular_font(normal_font_sz)
                    };

                    let text_color = if is_active {
                        palette.primary
                    } else if is_past {
                        with_alpha(palette.on_surface_variant, 130)
                    } else {
                        with_alpha(palette.on_surface, 195)
                    };

                    let fill = if is_active {
                        with_alpha(palette.primary_container, if palette.dark { 155 } else { 175 })
                    } else {
                        Color32::TRANSPARENT
                    };

                    let frame_resp = Frame::new()
                        .fill(fill)
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(14, if is_active { 11 } else { 7 }))
                        .show(ui, |ui| {
                            ui.set_width(avail_w - 28.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(display_text)
                                        .font(font)
                                        .color(text_color),
                                );
                            });
                        });

                    let row_rect = frame_resp.response.rect;
                    let click_resp = ui.interact(
                        row_rect,
                        ui.scope_id().with(("lyric_line", id_salt, idx)),
                        Sense::click(),
                    );

                    if click_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        if !is_active {
                            ui.painter().rect_filled(
                                row_rect,
                                CornerRadius::same(14),
                                with_alpha(palette.on_surface, 14),
                            );
                        }
                        paint_hover_timestamp(ui.painter(), row_rect, palette, line.time_secs);
                    }

                    if click_resp.clicked() {
                        action = LyricsAction::Seek(line.time_secs);
                        state.auto_scroll = true;
                    }

                    if is_active && state.auto_scroll && active_changed {
                        ui.scroll_to_rect(row_rect, Some(Align::Center));
                    }

                    ui.add_space(if is_active { 6.0 } else { 2.0 });
                }

                ui.add_space(80.0);
            });

        return action;
    }

    // 2. Plain lyrics fallback (YouTube Music / Musixmatch / LRCLIB plain)
    if let Some(plain) = &data.plain {
        let font_sz = if hero_scale { 16.8 } else { 14.5 };
        ScrollArea::vertical()
            .id_salt(id_salt)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(10.0);
                for raw_line in plain.lines() {
                    let trimmed = raw_line.trim();
                    if trimmed.is_empty() {
                        ui.add_space(12.0);
                    } else {
                        ui.label(
                            RichText::new(trimmed)
                                .font(regular_font(font_sz))
                                .color(with_alpha(palette.on_surface, 232)),
                        );
                        ui.add_space(4.0);
                    }
                }
                ui.add_space(48.0);
            });
    }

    action
}

/// Beta Apple Music Sing-inspired Karaoke renderer:
/// - Smoothly animated per-line scale & depth-of-field opacity
/// - Progressive sub-pixel left-to-right word karaoke fill with glow & vertical lift
/// - Animated pulsing 3-dot indicator during instrumental intros and breaks
/// - Elastic smooth scrolling centering the live phrase
#[allow(clippy::too_many_arguments)]
fn render_karaoke_apple_music_lyrics(
    ui: &mut Ui,
    palette: &MaterialPalette,
    lines: &[SyncedLyricLine],
    active_idx: Option<usize>,
    position_secs: f32,
    state: &mut LyricsViewState,
    id_salt: &str,
    hero_scale: bool,
) -> LyricsAction {
    let mut action = LyricsAction::None;

    let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.004, 0.05);
    if state.line_focus.len() != lines.len() {
        state.line_focus = vec![0.0; lines.len()];
        if let Some(a) = active_idx {
            if a < state.line_focus.len() {
                state.line_focus[a] = 1.0;
            }
        }
    }

    let mut animating = false;
    let lerp_k = (dt * 9.5).min(1.0);
    for (i, focus) in state.line_focus.iter_mut().enumerate() {
        let target = if active_idx == Some(i) { 1.0 } else { 0.0 };
        let diff = target - *focus;
        if diff.abs() > 0.004 {
            *focus += diff * lerp_k;
            animating = true;
        } else {
            *focus = target;
        }
    }

    if active_idx != state.last_active_line {
        state.last_active_line = active_idx;
    }

    let viewport_h = ui.available_height().max(180.0);
    let current_scroll_y = state.smooth_scroll_y.get(id_salt).copied();

    let mut scroll_area = ScrollArea::vertical()
        .id_salt((id_salt, "karaoke_beta"))
        .auto_shrink([false, false]);
    if state.auto_scroll {
        if let Some(y) = current_scroll_y {
            scroll_area = scroll_area.vertical_scroll_offset(y);
        }
    }

    let mut active_center_rel_y: Option<f32> = None;
    let mut content_origin_y = 0.0f32;

    let output = scroll_area.show(ui, |ui| {
        content_origin_y = ui.min_rect().top();
        let avail_w = (ui.available_width() - 16.0).max(160.0);
        let pad_x = 12.0;
        let inner_w = (avail_w - pad_x * 2.0).max(130.0);

        // Generous top padding so the very first line can center smoothly like Apple Music
        ui.add_space(if hero_scale { 36.0 } else { 22.0 });

        // Animated intro dots when waiting for the very first vocal line
        if let Some(first) = lines.first() {
            if first.time_secs > 2.5 && position_secs < first.time_secs {
                let prog = (position_secs / first.time_secs).clamp(0.0, 1.0);
                let dots_rect = paint_instrumental_dots(ui, palette, inner_w, prog, true, hero_scale);
                active_center_rel_y = Some(dots_rect.center().y - content_origin_y);
                ui.add_space(10.0);
            }
        }

        let base_sz = if hero_scale { 18.0 } else { 15.0 };
        let active_sz = if hero_scale { 25.0 } else { 19.2 };

        for (idx, line) in lines.iter().enumerate() {
            let focus = state.line_focus[idx];
            let is_active = active_idx == Some(idx);
            let is_past = active_idx.is_some_and(|a| idx < a);
            let next_start = lines.get(idx + 1).map(|l| l.time_secs);

            // Empty line -> animated instrumental break dots
            if line.text.trim().is_empty() {
                if is_active {
                    let end = next_start.unwrap_or(line.time_secs + 4.0);
                    let prog = ((position_secs - line.time_secs) / (end - line.time_secs).max(0.5))
                        .clamp(0.0, 1.0);
                    let r = paint_instrumental_dots(ui, palette, inner_w, prog, true, hero_scale);
                    active_center_rel_y = Some(r.center().y - content_origin_y);
                } else {
                    ui.add_space(10.0);
                }
                continue;
            }

            // Depth-of-field opacity (Apple Music progressive dimming by distance)
            let dist = match active_idx {
                Some(a) => (idx as isize - a as isize).unsigned_abs(),
                None => idx + 1,
            };
            let base_alpha: f32 = match dist {
                0 => 245.0,
                1 => if is_past { 105.0 } else { 165.0 },
                2 => if is_past { 78.0 } else { 118.0 },
                3 => if is_past { 62.0 } else { 86.0 },
                _ => if is_past { 48.0 } else { 64.0 },
            };

            // Quantize to 3 discrete font sizes so egui's permanent FontAtlas never bloats with
            // dozens of intermediate interpolated glyph sizes during Karaoke transitions.
            let font_sz: f32 = if focus >= 0.65 {
                active_sz
            } else if focus >= 0.25 {
                ((base_sz + active_sz) * 0.5_f32).round()
            } else {
                base_sz
            };
            let words = build_line_words(line, next_start);
            let singing_end = words
                .last()
                .map(|w| w.end_secs)
                .unwrap_or(line.time_secs + 3.0);

            let row_rect = paint_karaoke_word_row(
                ui,
                palette,
                &words,
                inner_w,
                pad_x,
                font_sz,
                focus,
                base_alpha,
                is_active || focus > 0.02,
                is_past,
                position_secs,
                (id_salt, idx),
            );

            let click_resp = ui.interact(
                row_rect,
                ui.scope_id().with(("karaoke_line", id_salt, idx)),
                Sense::click(),
            );

            if click_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                ui.painter().rect_filled(
                    row_rect,
                    CornerRadius::same(14),
                    with_alpha(palette.on_surface, if is_active { 10 } else { 18 }),
                );
                paint_hover_timestamp(ui.painter(), row_rect, palette, line.time_secs);
            }

            if click_resp.clicked() {
                action = LyricsAction::Seek(line.time_secs);
                state.auto_scroll = true;
            }

            if is_active {
                active_center_rel_y = Some(row_rect.center().y - content_origin_y);
            }

            // If this is the active line and there's a long instrumental break after singing finishes,
            // show live countdown dots before the next verse begins.
            if is_active {
                if let Some(nxt) = next_start {
                    let gap_after = nxt - singing_end;
                    if gap_after > 3.5 && position_secs > singing_end + 0.35 && position_secs < nxt {
                        let prog = ((position_secs - singing_end) / gap_after).clamp(0.0, 1.0);
                        ui.add_space(4.0);
                        let dr =
                            paint_instrumental_dots(ui, palette, inner_w, prog, true, hero_scale);
                        active_center_rel_y = Some(dr.center().y - content_origin_y);
                    }
                }
            }

            ui.add_space(if hero_scale {
                10.0 + focus * 6.0
            } else {
                6.0 + focus * 4.0
            });
        }

        ui.add_space(viewport_h * 0.45);
    });

    let actual_y = output.state.clamped_offset().y;

    // Smooth elastic spring scroll toward the active line
    if state.auto_scroll {
        if let Some(target_center) = active_center_rel_y {
            let max_scroll = (output.content_size.y - viewport_h).max(0.0);
            let desired_y = (target_center - viewport_h * 0.36).clamp(0.0, max_scroll);
            let prev_y = state.smooth_scroll_y.get(id_salt).copied().unwrap_or(actual_y);
            let diff = desired_y - prev_y;
            let next_y = if diff.abs() < 0.6 {
                desired_y
            } else {
                animating = true;
                prev_y + diff * (dt * 6.5).min(1.0)
            };
            state.smooth_scroll_y.insert(id_salt.to_string(), next_y);
        }
    } else {
        state.smooth_scroll_y.insert(id_salt.to_string(), actual_y);
    }

    if animating {
        ui.ctx().request_repaint();
    }

    action
}

/// Builds per-word time windows for a lyric line, using exact Enhanced LRC timestamps if present,
/// or estimating natural syllable/character + punctuation pacing between `line.time_secs` and `next_start`.
fn build_line_words(line: &SyncedLyricLine, next_start: Option<f32>) -> Vec<SyncedLyricWord> {
    if let Some(exact) = &line.words {
        if !exact.is_empty() {
            return exact.clone();
        }
    }

    let raw_words: Vec<&str> = line.text.split_whitespace().collect();
    if raw_words.is_empty() {
        return Vec::new();
    }

    let mut weights = Vec::with_capacity(raw_words.len());
    let mut total_w = 0.0f32;
    let mut total_chars = 0usize;

    for w in &raw_words {
        let alnum = w.chars().filter(|c| c.is_alphanumeric()).count().max(1);
        total_chars += alnum;
        let mut weight = (alnum as f32).powf(0.84) + 0.65;
        if w.ends_with(',') || w.ends_with(';') || w.ends_with(':') {
            weight += 1.3;
        } else if w.ends_with('.') || w.ends_with('!') || w.ends_with('?') || w.ends_with('—') {
            weight += 1.8;
        }
        weights.push(weight);
        total_w += weight;
    }

    let raw_gap = next_start
        .map(|n| (n - line.time_secs).max(0.6))
        .unwrap_or(4.2);
    // Cap singing duration realistically so a huge instrumental break doesn't crawl across 1 line
    let max_realistic = (total_chars as f32 * 0.145 + 1.25).clamp(1.6, 8.2);
    let singing_dur = (raw_gap * 0.94).min(max_realistic).max(0.5);

    let mut out = Vec::with_capacity(raw_words.len());
    let mut acc = 0.0f32;
    for (w, weight) in raw_words.into_iter().zip(weights) {
        let start = line.time_secs + (acc / total_w) * singing_dur;
        acc += weight;
        let end = line.time_secs + (acc / total_w) * singing_dur;
        out.push(SyncedLyricWord {
            start_secs: start,
            end_secs: end.max(start + 0.08),
            text: w.to_string(),
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn paint_karaoke_word_row(
    ui: &mut Ui,
    palette: &MaterialPalette,
    words: &[SyncedLyricWord],
    inner_w: f32,
    pad_x: f32,
    font_sz: f32,
    focus: f32,
    base_alpha: f32,
    karaoke_sweep: bool,
    is_past: bool,
    position_secs: f32,
    _key: (&str, usize),
) -> Rect {
    let font = semibold_font(font_sz);
    let painter = ui.painter();
    let space_w = (font_sz * 0.28).max(4.5);
    let line_h = font_sz * 1.28;

    // Pre-layout every word once to compute clean multi-line wrapping & exact height
    struct PlacedWord {
        x: f32,
        y: f32,
        w: f32,
        start_secs: f32,
        end_secs: f32,
        text: String,
    }

    let mut placed = Vec::with_capacity(words.len());
    let mut cursor_x = 0.0f32;
    let mut cursor_y = 0.0f32;

    for w in words {
        let g = painter.layout_no_wrap(w.text.clone(), font.clone(), Color32::WHITE);
        let ww = g.size().x;
        if cursor_x > 0.0 && cursor_x + ww > inner_w {
            cursor_x = 0.0;
            cursor_y += line_h;
        }
        placed.push(PlacedWord {
            x: cursor_x,
            y: cursor_y,
            w: ww,
            start_secs: w.start_secs,
            end_secs: w.end_secs,
            text: w.text.clone(),
        });
        cursor_x += ww + space_w;
    }

    let pad_y = 8.0 + focus * 3.0;
    let total_h = cursor_y + line_h + pad_y * 2.0;
    let total_w = inner_w + pad_x * 2.0;
    let (row_rect, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());

    // Subtle ambient Apple Music glow behind the active phrase (no hard box)
    if focus > 0.05 {
        let glow_alpha = ((if palette.dark { 36.0 } else { 42.0 }) * focus) as u8;
        ui.painter().rect_filled(
            row_rect,
            CornerRadius::same(16),
            with_alpha(palette.primary_container, glow_alpha),
        );
    }

    let clip_outer = ui.painter().clip_rect();
    let bright_sung = if palette.dark {
        mix_color(palette.primary, Color32::WHITE, 0.36)
    } else {
        palette.primary
    };
    let dim_unsung = with_alpha(
        palette.on_surface,
        (base_alpha * (1.0 - focus * 0.62)).round().clamp(40.0, 230.0) as u8,
    );
    let inactive_color = if is_past {
        with_alpha(palette.on_surface_variant, base_alpha.round() as u8)
    } else {
        with_alpha(palette.on_surface, base_alpha.round() as u8)
    };

    let origin = pos2(row_rect.left() + pad_x, row_rect.top() + pad_y);

    for pw in placed {
        let wx = origin.x + pw.x;
        let wy = origin.y + pw.y;

        if karaoke_sweep {
            let dur = (pw.end_secs - pw.start_secs).max(0.08);
            let prog = ((position_secs - pw.start_secs) / dur).clamp(0.0, 1.0);

            // Signature Apple Music gentle upward float while the word is actively being sung
            let active_wave = if prog > 0.0 && prog < 1.0 {
                (prog * PI).sin()
            } else {
                0.0
            };
            let lift = -2.8 * active_wave * focus;

            // Soft luminous halo behind the currently sung word
            if active_wave > 0.05 {
                let glow_r = Rect::from_min_size(
                    pos2(wx - 4.0, wy + lift - 2.0),
                    vec2(pw.w + 8.0, line_h + 2.0),
                );
                ui.painter().rect_filled(
                    glow_r,
                    CornerRadius::same(8),
                    with_alpha(palette.primary, (34.0 * active_wave * focus) as u8),
                );
            }

            // 1. Base unsung word
            let unsung_g =
                ui.painter()
                    .layout_no_wrap(pw.text.clone(), font.clone(), dim_unsung);
            ui.painter().galley(pos2(wx, wy + lift), unsung_g, dim_unsung);

            // 2. Progressive left-to-right clipped luminous karaoke fill
            if prog > 0.002 {
                let sung_col = mix_color(inactive_color, bright_sung, focus);
                let sung_g = ui
                    .painter()
                    .layout_no_wrap(pw.text, font.clone(), sung_col);

                if prog >= 0.998 {
                    ui.painter().galley(pos2(wx, wy + lift), sung_g, sung_col);
                } else {
                    let sweep_x = wx + pw.w * prog;
                    let word_clip = Rect::from_min_max(
                        pos2(wx - 2.0, wy + lift - 6.0),
                        pos2(sweep_x, wy + lift + line_h + 6.0),
                    )
                    .intersect(clip_outer);
                    if word_clip.width() > 0.0 && word_clip.height() > 0.0 {
                        let clipped = ui.painter().with_clip_rect(word_clip);
                        clipped.galley(pos2(wx, wy + lift), sung_g, sung_col);
                    }
                }
            }
        } else {
            let g = ui
                .painter()
                .layout_no_wrap(pw.text, font.clone(), inactive_color);
            ui.painter().galley(pos2(wx, wy), g, inactive_color);
        }
    }

    row_rect
}

/// Renders Apple Music-style 3 animated countdown dots during instrumental intros and pauses.
fn paint_instrumental_dots(
    ui: &mut Ui,
    palette: &MaterialPalette,
    inner_w: f32,
    progress: f32,
    active: bool,
    hero_scale: bool,
) -> Rect {
    let h = if hero_scale { 34.0 } else { 26.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(inner_w, h), Sense::hover());
    let painter = ui.painter();
    let t = ui.ctx().input(|i| i.time) as f32;
    let base_r = if hero_scale { 5.2 } else { 4.2 };
    let spacing = base_r * 3.4;
    let start_x = rect.left() + 18.0;
    let cy = rect.center().y;

    for i in 0..3 {
        let dot_start = i as f32 / 3.0;
        let dot_prog = ((progress - dot_start) * 3.0).clamp(0.0, 1.0);
        let pulse = if active {
            0.88 + 0.16 * (t * 4.2 - i as f32 * 0.9).sin()
        } else {
            1.0
        };
        let r = base_r * (0.78 + 0.30 * dot_prog) * pulse;
        let center = pos2(start_x + i as f32 * spacing, cy);

        if dot_prog > 0.05 {
            painter.circle_filled(
                center,
                r + 3.5,
                with_alpha(palette.primary, (48.0 * dot_prog) as u8),
            );
        }
        let col = mix_color(
            with_alpha(palette.on_surface_variant, 85),
            palette.primary,
            dot_prog,
        );
        painter.circle_filled(center, r, col);
    }

    rect
}

fn paint_hover_timestamp(
    painter: &egui::Painter,
    row_rect: Rect,
    palette: &MaterialPalette,
    time_secs: f32,
) {
    let ts_rect = Rect::from_min_max(
        pos2(row_rect.right() - 48.0, row_rect.top() + 6.0),
        pos2(row_rect.right() - 8.0, row_rect.top() + 22.0),
    );
    painter.rect_filled(ts_rect, CornerRadius::same(6), palette.surface_container_highest);
    painter.text(
        ts_rect.center(),
        Align2::CENTER_CENTER,
        format_time(time_secs),
        regular_font(10.5),
        palette.on_surface_variant,
    );
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let k = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * k).round() as u8 };
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

fn render_empty_lyrics_state(
    ui: &mut Ui,
    palette: &MaterialPalette,
    icon: Icon,
    title: &str,
    subtitle: &str,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(56.0);
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
        paint_icon(ui.painter(), ir, icon, palette.outline);
        ui.add_space(12.0);
        ui.label(
            RichText::new(title)
                .font(semibold_font(15.5))
                .color(palette.on_surface),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(subtitle)
                .font(regular_font(13.0))
                .color(palette.on_surface_variant),
        );
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidePanelTab {
    Lyrics,
    Queue,
}

pub enum SidePanelAction {
    None,
    Seek(f32),
    ReloadLyrics,
    PlayQueueIndex(usize),
    RemoveQueueIndex(usize),
    ToggleFavorite(Track),
    ToggleOffline(Track),
    GenerateRadio,
    ClearQueue,
}

/// Collapsible right-hand panel showing Lyrics or Up-Next Queue while browsing.
#[allow(clippy::too_many_arguments)]
pub fn render_side_panel(
    ui: &mut Ui,
    palette: &MaterialPalette,
    active_tab: &mut SidePanelTab,
    current_track: Option<&Track>,
    is_playing: bool,
    position_secs: f32,
    lyrics: Option<&LyricsData>,
    lyrics_loading: bool,
    karaoke_beta: bool,
    lyrics_state: &mut LyricsViewState,
    queue: &[Track],
    queue_index: Option<usize>,
    favorites_check: &dyn Fn(&str) -> bool,
    offline_check: &dyn Fn(&str) -> OfflineStatus,
    covers: &HashMap<String, TextureHandle>,
    needed_covers: &mut Vec<String>,
) -> SidePanelAction {
    let mut result = SidePanelAction::None;

    // Segmented M3 tab bar
    Frame::new()
        .fill(palette.surface_container_high)
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.columns(2, |cols| {
                for (col_idx, tab, label, icon) in [
                    (0usize, SidePanelTab::Lyrics, "Letra", Icon::Lyrics),
                    (1usize, SidePanelTab::Queue, "Cola", Icon::Queue),
                ] {
                    let col = &mut cols[col_idx];
                    let selected = *active_tab == tab;
                    let w = col.available_width();
                    let (rect, resp) = col.allocate_exact_size(vec2(w, 34.0), Sense::click());
                    if resp.hovered() {
                        col.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let bg = if selected {
                        palette.secondary_container
                    } else if resp.hovered() {
                        with_alpha(palette.on_surface, 14)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if selected {
                        palette.on_secondary_container
                    } else {
                        palette.on_surface_variant
                    };
                    col.painter().rect_filled(rect, CornerRadius::same(12), bg);
                    let ir = Rect::from_center_size(
                        pos2(rect.center().x - 26.0, rect.center().y),
                        Vec2::splat(16.0),
                    );
                    paint_icon(col.painter(), ir, icon, fg);
                    col.painter().text(
                        pos2(rect.center().x - 10.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        if selected {
                            semibold_font(13.0)
                        } else {
                            regular_font(13.0)
                        },
                        fg,
                    );
                    if resp.clicked() {
                        *active_tab = tab;
                    }
                }
            });
        });

    ui.add_space(12.0);

    match *active_tab {
        SidePanelTab::Lyrics => {
            match render_lyrics_canvas(
                ui,
                palette,
                current_track,
                lyrics,
                lyrics_loading,
                position_secs,
                karaoke_beta,
                lyrics_state,
                "side_lyrics_scroll",
                false,
            ) {
                LyricsAction::Seek(s) => result = SidePanelAction::Seek(s),
                LyricsAction::ReloadLyrics => result = SidePanelAction::ReloadLyrics,
                LyricsAction::None => {}
            }
        }
        SidePanelTab::Queue => {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Cola ({})", queue.len()))
                        .font(semibold_font(15.0))
                        .color(palette.on_surface),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !queue.is_empty()
                        && m3_chip(ui, palette, "Limpiar", false, Some(Icon::Trash)).clicked()
                    {
                        result = SidePanelAction::ClearQueue;
                    }
                    if current_track.is_some()
                        && m3_chip(ui, palette, "Radio", true, Some(Icon::Radio)).clicked()
                    {
                        result = SidePanelAction::GenerateRadio;
                    }
                });
            });
            ui.add_space(8.0);

            if queue.is_empty() {
                render_empty_lyrics_state(
                    ui,
                    palette,
                    Icon::Queue,
                    "Cola vacía",
                    "Añade canciones o reproduce una búsqueda para llenar tu cola.",
                );
            } else {
                ScrollArea::vertical()
                    .id_salt("side_queue_scroll")
                    .auto_shrink([false, false])
                    .show_rows(ui, 62.0, queue.len(), |ui, row_range| {
                        ui.spacing_mut().item_spacing.y = 2.0;

                        let prefetch_end = (row_range.end + 4).min(queue.len());
                        for idx in row_range.start..prefetch_end {
                            if !covers.contains_key(&queue[idx].cover_url_thumb) {
                                needed_covers.push(queue[idx].cover_url_thumb.clone());
                            }
                        }

                        for idx in row_range {
                            let track = &queue[idx];
                            let is_curr = queue_index == Some(idx);
                            let cover = covers
                                .get(&track.cover_url_thumb)
                                .or_else(|| covers.get(&track.cover_url_hd));
                            let is_fav = favorites_check(&track.id);
                            let off_st = offline_check(&track.id);
                            match track_row(
                                ui,
                                palette,
                                track,
                                cover,
                                is_curr,
                                is_playing && is_curr,
                                is_fav,
                                off_st,
                                true,
                                Some(idx + 1),
                            ) {
                                TrackRowAction::Play => {
                                    result = SidePanelAction::PlayQueueIndex(idx);
                                }
                                TrackRowAction::RemoveFromQueue => {
                                    result = SidePanelAction::RemoveQueueIndex(idx);
                                }
                                TrackRowAction::ToggleFavorite => {
                                    result = SidePanelAction::ToggleFavorite(track.clone());
                                }
                                TrackRowAction::ToggleOffline => {
                                    result = SidePanelAction::ToggleOffline(track.clone());
                                }
                                _ => {}
                            }
                        }
                    });
            }
        }
    }

    result
}
