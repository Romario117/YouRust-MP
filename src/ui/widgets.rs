use crate::audio::AUDIO_BANDS;
use crate::icons::{Icon, paint_icon};
use crate::models::{AlbumSummary, PlaylistSummary, TimelineStyle, Track, format_time};
use crate::offline::OfflineStatus;
use crate::theme::{MaterialPalette, with_alpha};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Image, Layout, Mesh,
    Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2,
    epaint::Vertex, load::SizedTexture, pos2, vec2,
};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy)]
pub struct TimelineAudio<'a> {
    pub is_playing: bool,
    pub level: f32,
    pub bass: f32,
    pub treble: f32,
    pub bands: &'a [f32; AUDIO_BANDS],
}

pub fn semibold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn regular_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Material Design 3 Play/Pause FAB (morphs between circular when paused & rounded-squircle when playing).
pub fn m3_play_fab(
    ui: &mut Ui,
    palette: &MaterialPalette,
    size: f32,
    is_playing: bool,
    is_loading: bool,
    enabled: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if response.hovered() && enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let painter = ui.painter();
    let corner_radius = if is_playing {
        (size * 0.30).round() as u8
    } else {
        (size * 0.50).round() as u8
    };

    let bg = if !enabled {
        palette.surface_container_highest
    } else {
        palette.primary
    };
    let fg = if !enabled {
        palette.on_surface_variant
    } else {
        palette.on_primary
    };

    // Subtle elevation halo
    if enabled {
        let shadow_rect = rect.expand(2.5).translate(vec2(0.0, 2.0));
        painter.rect_filled(
            shadow_rect,
            CornerRadius::same(corner_radius.saturating_add(2)),
            with_alpha(palette.primary, if palette.dark { 42 } else { 52 }),
        );
    }

    painter.rect_filled(rect, CornerRadius::same(corner_radius), bg);

    // M3 State layer on hover / press
    if enabled && response.is_pointer_button_down_on() {
        painter.rect_filled(
            rect,
            CornerRadius::same(corner_radius),
            with_alpha(fg, 34),
        );
    } else if enabled && response.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(corner_radius),
            with_alpha(fg, 22),
        );
    }

    if is_loading {
        let t = ui.ctx().input(|i| i.time) as f32;
        ui.ctx().request_repaint();
        let center = rect.center();
        let radius = size * 0.25;
        let start = t * 5.2;
        let sweep = TAU * 0.68;
        let steps = 20;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = start + sweep * (i as f32 / steps as f32);
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        painter.add(Shape::line(pts, Stroke::new(2.6, fg)));
    } else {
        let icon = if is_playing { Icon::Pause } else { Icon::Play };
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.50));
        paint_icon(painter, icon_rect, icon, fg);
    }

    response
}

/// Material Design 3 Icon Button (standard or active tonal pill).
pub fn m3_icon_button(
    ui: &mut Ui,
    palette: &MaterialPalette,
    icon: Icon,
    size: f32,
    active: bool,
    tonal: bool,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let painter = ui.painter();
    let radius = (size * 0.5).round() as u8;

    let (base_bg, fg) = if active {
        (Some(palette.secondary_container), palette.primary)
    } else if tonal {
        (
            Some(palette.surface_container_high),
            palette.on_surface,
        )
    } else {
        (None, palette.on_surface_variant)
    };

    if let Some(bg) = base_bg {
        painter.rect_filled(rect, CornerRadius::same(radius), bg);
    }

    if response.is_pointer_button_down_on() {
        painter.rect_filled(
            rect,
            CornerRadius::same(radius),
            with_alpha(palette.on_surface, 28),
        );
    } else if response.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(radius),
            with_alpha(palette.on_surface, 16),
        );
    }

    let icon_color = if response.hovered() && !active {
        palette.on_surface
    } else {
        fg
    };

    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.54));
    paint_icon(painter, icon_rect, icon, icon_color);

    if active {
        // Subtle active dot underneath (classic M3 shuffle/repeat active cue)
        let dot_pos = pos2(rect.center().x, rect.bottom() - 4.0);
        painter.circle_filled(dot_pos, 2.0, palette.primary);
    }

    if !tooltip.is_empty() {
        response.on_hover_text(tooltip)
    } else {
        response
    }
}

/// Material Design 3 Tonal / Filled Pill Button with optional icon and text.
pub fn m3_pill_button(
    ui: &mut Ui,
    palette: &MaterialPalette,
    icon: Option<Icon>,
    label: &str,
    filled: bool,
) -> Response {
    let font = semibold_font(13.5);
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::WHITE);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        7.0
    } else {
        0.0
    };
    let width = (text_galley.size().x + icon_w + gap + 30.0).max(40.0);
    let height = 36.0;

    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (bg, fg) = if filled {
        (palette.primary, palette.on_primary)
    } else {
        (palette.secondary_container, palette.on_secondary_container)
    };

    let painter = ui.painter();
    let cr = CornerRadius::same(18);
    painter.rect_filled(rect, cr, bg);
    if response.is_pointer_button_down_on() {
        painter.rect_filled(rect, cr, with_alpha(fg, 30));
    } else if response.hovered() {
        painter.rect_filled(rect, cr, with_alpha(fg, 18));
    }

    let content_w = icon_w + gap + text_galley.size().x;
    let mut x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(pos2(x + 9.0, rect.center().y), Vec2::splat(17.0));
        paint_icon(painter, ir, ic, fg);
        x += icon_w + gap;
    }

    if !label.is_empty() {
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            semibold_font(13.5),
            fg,
        );
    }

    response
}

/// Material Design 3 Filter / Suggestion Chip.
pub fn m3_chip(
    ui: &mut Ui,
    palette: &MaterialPalette,
    label: &str,
    selected: bool,
    icon: Option<Icon>,
) -> Response {
    let font = if selected {
        semibold_font(13.0)
    } else {
        regular_font(13.0)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let gap = if icon.is_some() { 6.0 } else { 0.0 };
    let width = galley.size().x + icon_w + gap + 26.0;
    let height = 32.0;

    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let painter = ui.painter();
    let cr = CornerRadius::same(10);

    let (bg, fg, stroke) = if selected {
        (
            palette.secondary_container,
            palette.on_secondary_container,
            Stroke::NONE,
        )
    } else {
        (
            palette.surface_container_low,
            palette.on_surface_variant,
            Stroke::new(1.0, palette.outline_variant),
        )
    };

    painter.rect_filled(rect, cr, bg);
    if stroke != Stroke::NONE {
        painter.rect_stroke(rect, cr, stroke, StrokeKind::Inside);
    }
    if response.hovered() {
        painter.rect_filled(rect, cr, with_alpha(palette.on_surface, 16));
    }

    let mut x = rect.left() + 13.0;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(pos2(x + 7.5, rect.center().y), Vec2::splat(15.0));
        paint_icon(painter, ir, ic, fg);
        x += icon_w + gap;
    }
    painter.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );

    response
}

/// Material Design 3 Interactive Seek Bar supporting 4 selectable visual styles:
/// Classic, Expressive Audio-Reactive Wave, Equalizer Waveform Bars, and Liquid Glass Reflections.
/// Returns `Some(target_seconds)` when the user clicks or finishes scrubbing.
#[allow(clippy::too_many_arguments)]
pub fn m3_seek_bar(
    ui: &mut Ui,
    palette: &MaterialPalette,
    position_secs: f32,
    duration_secs: f32,
    buffered_fraction: f32,
    scrubbing_value: &mut Option<f32>,
    enabled: bool,
    style: TimelineStyle,
    audio: TimelineAudio<'_>,
) -> Option<f32> {
    let desired = vec2(ui.available_width().max(80.0), 24.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());

    let track_left = rect.left() + 8.0;
    let track_right = rect.right() - 8.0;
    let track_w = (track_right - track_left).max(1.0);

    let mut committed_seek = None;

    if enabled && duration_secs > 0.5 {
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        if let Some(pointer) = response.interact_pointer_pos() {
            let frac = ((pointer.x - track_left) / track_w).clamp(0.0, 1.0);
            let target = frac * duration_secs;
            if response.dragged() {
                *scrubbing_value = Some(target);
            } else if response.clicked() {
                *scrubbing_value = None;
                committed_seek = Some(target);
            }
        }

        if response.drag_stopped() {
            if let Some(target) = scrubbing_value.take() {
                committed_seek = Some(target);
            }
        }
    } else {
        *scrubbing_value = None;
    }

    let display_pos = scrubbing_value.unwrap_or(position_secs);
    let frac = if duration_secs > 0.5 {
        (display_pos / duration_secs).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let t = ui.ctx().input(|i| i.time) as f32;
    let is_hot = response.hovered() || response.dragged();
    let is_dragged = response.dragged();

    paint_timeline_visual(
        ui.painter(),
        rect,
        palette,
        frac,
        buffered_fraction,
        enabled,
        is_hot,
        is_dragged,
        style,
        audio,
        t,
    );

    // Floating hover timestamp pill
    if enabled && duration_secs > 0.5 && is_hot {
        if let Some(hover_pos) = ui.ctx().pointer_hover_pos() {
            let h_frac = ((hover_pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let h_secs = h_frac * duration_secs;
            let label = format_time(h_secs);
            let tip_center = pos2(
                hover_pos.x.clamp(track_left + 20.0, track_right - 20.0),
                rect.top() - 12.0,
            );
            let tip_rect = Rect::from_center_size(tip_center, vec2(44.0, 20.0));
            ui.painter().rect_filled(
                tip_rect,
                CornerRadius::same(6),
                palette.surface_container_highest,
            );
            ui.painter().text(
                tip_center,
                Align2::CENTER_CENTER,
                label,
                semibold_font(11.0),
                palette.on_surface,
            );
        }
    }

    committed_seek
}

/// Renders a live animated mini-preview of any `TimelineStyle` (used in Settings cards).
pub fn paint_timeline_preview(
    ui: &mut Ui,
    palette: &MaterialPalette,
    style: TimelineStyle,
    audio: TimelineAudio<'_>,
    width: f32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(120.0), 26.0), Sense::hover());
    let t = ui.ctx().input(|i| i.time) as f32;

    // If nothing is currently playing, feed a gentle synthetic musical envelope so the user
    // can immediately see how each style moves when choosing in Settings.
    let mut demo_bands = [0.0f32; AUDIO_BANDS];
    let effective_audio = if audio.is_playing && audio.level > 0.03 {
        audio
    } else {
        for (i, slot) in demo_bands.iter_mut().enumerate() {
            let p = i as f32 * 0.42;
            let v = 0.42
                + 0.28 * (t * 3.1 + p).sin()
                + 0.18 * (t * 5.3 - p * 1.6).cos()
                + 0.10 * (t * 1.7 + p * 0.7).sin();
            *slot = v.clamp(0.12, 0.92);
        }
        TimelineAudio {
            is_playing: true,
            level: 0.56 + 0.20 * (t * 2.6).sin(),
            bass: 0.52 + 0.25 * (t * 2.1).cos(),
            treble: 0.48 + 0.22 * (t * 4.2).sin(),
            bands: &demo_bands,
        }
    };

    paint_timeline_visual(
        ui.painter(),
        rect,
        palette,
        0.54,
        0.82,
        true,
        false,
        false,
        style,
        effective_audio,
        t,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_timeline_visual(
    painter: &egui::Painter,
    rect: Rect,
    palette: &MaterialPalette,
    frac: f32,
    buffered_fraction: f32,
    enabled: bool,
    is_hot: bool,
    is_dragged: bool,
    style: TimelineStyle,
    audio: TimelineAudio<'_>,
    t: f32,
) {
    let track_left = rect.left() + 8.0;
    let track_right = rect.right() - 8.0;
    let track_w = (track_right - track_left).max(1.0);
    let cy = rect.center().y;
    let active_x = track_left + track_w * frac.clamp(0.0, 1.0);

    match style {
        TimelineStyle::Classic => paint_timeline_classic(
            painter,
            palette,
            track_left,
            track_right,
            track_w,
            cy,
            active_x,
            buffered_fraction,
            enabled,
            is_hot,
            is_dragged,
        ),
        TimelineStyle::Wave => paint_timeline_wave(
            painter,
            palette,
            track_left,
            track_right,
            track_w,
            cy,
            active_x,
            buffered_fraction,
            enabled,
            is_hot,
            is_dragged,
            audio,
            t,
        ),
        TimelineStyle::Equalizer => paint_timeline_equalizer(
            painter,
            palette,
            track_left,
            track_right,
            track_w,
            cy,
            active_x,
            buffered_fraction,
            enabled,
            is_hot,
            is_dragged,
            audio,
            t,
        ),
        TimelineStyle::LiquidGlass => paint_timeline_liquid_glass(
            painter,
            palette,
            track_left,
            track_right,
            track_w,
            cy,
            active_x,
            buffered_fraction,
            enabled,
            is_hot,
            is_dragged,
            audio,
            t,
        ),
    }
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

fn sample_band(bands: &[f32; AUDIO_BANDS], u: f32) -> f32 {
    let pos = u.clamp(0.0, 1.0) * (AUDIO_BANDS - 1) as f32;
    let i0 = (pos.floor() as usize).min(AUDIO_BANDS - 1);
    let i1 = (i0 + 1).min(AUDIO_BANDS - 1);
    let f = pos - i0 as f32;
    bands[i0] * (1.0 - f) + bands[i1] * f
}

#[allow(clippy::too_many_arguments)]
fn paint_timeline_classic(
    painter: &egui::Painter,
    palette: &MaterialPalette,
    track_left: f32,
    track_right: f32,
    track_w: f32,
    cy: f32,
    active_x: f32,
    buffered_fraction: f32,
    enabled: bool,
    is_hot: bool,
    is_dragged: bool,
) {
    let track_h = if is_hot { 5.5 } else { 4.0 };
    let track_cr = CornerRadius::same(3);

    let full_track = Rect::from_min_max(
        pos2(track_left, cy - track_h * 0.5),
        pos2(track_right, cy + track_h * 0.5),
    );
    painter.rect_filled(full_track, track_cr, palette.surface_container_highest);

    if enabled && buffered_fraction > 0.01 {
        let buf_x = track_left + track_w * buffered_fraction.clamp(0.0, 1.0);
        let buf_rect = Rect::from_min_max(
            pos2(track_left, cy - track_h * 0.5),
            pos2(buf_x, cy + track_h * 0.5),
        );
        painter.rect_filled(buf_rect, track_cr, with_alpha(palette.primary, 52));
    }

    if enabled && active_x > track_left + 1.0 {
        let active_rect = Rect::from_min_max(
            pos2(track_left, cy - track_h * 0.5),
            pos2(active_x, cy + track_h * 0.5),
        );
        painter.rect_filled(active_rect, track_cr, palette.primary);
    }

    if enabled {
        let thumb_center = pos2(active_x, cy);
        if is_hot {
            painter.circle_filled(thumb_center, 11.0, with_alpha(palette.primary, 42));
        }
        let thumb_r = if is_dragged {
            7.5
        } else if is_hot {
            6.5
        } else {
            5.0
        };
        painter.circle_filled(thumb_center, thumb_r, palette.primary);
        painter.circle_filled(thumb_center, (thumb_r - 2.2).max(1.5), palette.on_primary);
    }
}

/// Option A — Material 3 Expressive audio-reactive glowing wave + vertical pill scrubber.
#[allow(clippy::too_many_arguments)]
fn paint_timeline_wave(
    painter: &egui::Painter,
    palette: &MaterialPalette,
    track_left: f32,
    track_right: f32,
    track_w: f32,
    cy: f32,
    active_x: f32,
    buffered_fraction: f32,
    enabled: bool,
    is_hot: bool,
    is_dragged: bool,
    audio: TimelineAudio<'_>,
    t: f32,
) {
    let right_start = if enabled {
        (active_x + 5.0).min(track_right)
    } else {
        track_left
    };

    // Unplayed straight clean track
    let track_h = if is_hot { 4.2 } else { 3.4 };
    if right_start < track_right {
        let right_rect = Rect::from_min_max(
            pos2(right_start, cy - track_h * 0.5),
            pos2(track_right, cy + track_h * 0.5),
        );
        painter.rect_filled(
            right_rect,
            CornerRadius::same(2),
            palette.surface_container_highest,
        );

        // Buffered indicator on unplayed side
        if enabled && buffered_fraction > 0.01 {
            let buf_x = (track_left + track_w * buffered_fraction.clamp(0.0, 1.0)).max(right_start);
            if buf_x > right_start + 1.0 {
                let buf_rect = Rect::from_min_max(
                    pos2(right_start, cy - track_h * 0.5),
                    pos2(buf_x, cy + track_h * 0.5),
                );
                painter.rect_filled(
                    buf_rect,
                    CornerRadius::same(2),
                    with_alpha(palette.primary, 52),
                );
            }
        }
    }

    // Played luminous audio-reactive wave
    let wave_end = (active_x - 3.5).max(track_left);
    let span = wave_end - track_left;
    if enabled && span > 2.0 {
        let steps = ((span / 2.6).ceil() as usize).clamp(10, 260);
        let energy = if audio.is_playing {
            (0.24 + audio.level * 0.76).clamp(0.22, 1.0)
        } else {
            audio.level.clamp(0.0, 0.35)
        };
        let speed = 5.6 + audio.bass * 2.8;

        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let x = track_left + span * u;

            // Smooth taper at left start & right playhead
            let edge_fade = (u * 14.0).min(1.0) * ((1.0 - u) * 14.0).min(1.0);
            // Boost slightly near the playhead like a live trailing wave
            let tail_boost = 0.68 + 0.42 * u.powf(1.3);
            let local_band = sample_band(audio.bands, u);
            let amp = (1.6 + 6.8 * (local_band * 0.65 + audio.bass * 0.35))
                * energy
                * edge_fade
                * tail_boost;

            let phase1 = x * 0.22 - t * speed;
            let phase2 = x * 0.115 + t * 3.1;
            let y = cy + (phase1.sin() * 0.72 + phase2.sin() * 0.28) * amp.min(8.6);
            pts.push(pos2(x, y));
        }

        // Layered bloom + crisp luminous core
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new(8.2, with_alpha(palette.primary, 32)),
        ));
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new(4.8, with_alpha(palette.primary, 85)),
        ));
        let core_color = mix_color(palette.primary, Color32::WHITE, 0.16 * energy);
        painter.add(Shape::line(pts, Stroke::new(2.6, core_color)));
    }

    // Material 3 Expressive vertical pill scrubber handle
    if enabled {
        let pill_w = if is_dragged {
            6.0
        } else if is_hot {
            5.2
        } else {
            4.5
        };
        let pill_h = if is_dragged {
            20.0
        } else if is_hot {
            18.5
        } else {
            16.5
        };
        let handle = Rect::from_center_size(pos2(active_x, cy), vec2(pill_w, pill_h));
        painter.rect_filled(
            handle.expand(3.5),
            CornerRadius::same(6),
            with_alpha(palette.primary, if is_hot { 68 } else { 42 }),
        );
        painter.rect_filled(handle, CornerRadius::same(3), palette.primary);
    }
}

/// Option B — Equalizer waveform bars along the timeline reacting to live PCM energy.
#[allow(clippy::too_many_arguments)]
fn paint_timeline_equalizer(
    painter: &egui::Painter,
    palette: &MaterialPalette,
    track_left: f32,
    _track_right: f32,
    track_w: f32,
    cy: f32,
    active_x: f32,
    buffered_fraction: f32,
    enabled: bool,
    is_hot: bool,
    is_dragged: bool,
    audio: TimelineAudio<'_>,
    t: f32,
) {
    let pitch = 6.0_f32;
    let bar_w = 3.0_f32;
    let count = ((track_w / pitch).floor() as usize).clamp(16, 260);
    let actual_pitch = track_w / count as f32;
    let buf_x = track_left + track_w * buffered_fraction.clamp(0.0, 1.0);
    let active_frac = ((active_x - track_left) / track_w).clamp(0.0, 1.0);

    let live_drive = if audio.is_playing {
        (0.28 + audio.level * 0.72).clamp(0.25, 1.0)
    } else {
        audio.level.clamp(0.0, 0.25)
    };

    for i in 0..count {
        let u = (i as f32 + 0.5) / count as f32;
        let x = track_left + u * track_w;

        // Deterministic organic musical silhouette per bar
        let seed_h = 0.34
            + 0.24 * (i as f32 * 0.73).sin().abs()
            + 0.22 * (i as f32 * 1.41 + 0.8).cos().abs()
            + 0.14 * (i as f32 * 0.29).sin().abs();

        let is_played = enabled && x <= active_x;

        if is_played {
            let local_u = if active_frac > 0.01 {
                (u / active_frac).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let band = sample_band(audio.bands, local_u);
            // Bars nearest the playhead pulse most lively with bass/treble hits
            let near_head = 0.65 + 0.50 * local_u.powf(1.5);
            let shimmer = 0.82
                + 0.18 * (t * (6.2 + audio.treble * 4.0) - i as f32 * 0.55).sin();
            let h_norm = (seed_h * 0.45 + band * 0.62 * near_head)
                * shimmer
                * live_drive
                + 0.16;
            let bar_h = (h_norm.clamp(0.16, 1.0) * 19.0).max(3.5);

            let bar_rect = Rect::from_center_size(pos2(x, cy), vec2(bar_w, bar_h));
            if bar_h > 9.0 {
                painter.rect_filled(
                    bar_rect.expand2(vec2(1.4, 1.8)),
                    CornerRadius::same(3),
                    with_alpha(palette.primary, 40),
                );
            }
            let c = mix_color(
                palette.primary,
                Color32::WHITE,
                ((bar_h - 10.0) / 14.0).clamp(0.0, 0.24),
            );
            painter.rect_filled(bar_rect, CornerRadius::same(2), c);
        } else {
            let calm_h = (3.5 + seed_h * 5.2).min(9.0);
            let bar_rect = Rect::from_center_size(pos2(x, cy), vec2(bar_w, calm_h));
            let col = if enabled && x <= buf_x {
                with_alpha(palette.primary, 66)
            } else {
                palette.surface_container_highest
            };
            painter.rect_filled(bar_rect, CornerRadius::same(2), col);
        }
    }

    // Glowing vertical equalizer playhead
    if enabled && actual_pitch > 0.0 {
        let head_w = if is_dragged {
            5.8
        } else if is_hot {
            5.0
        } else {
            4.4
        };
        let head_h = if is_dragged { 22.0 } else { 20.0 };
        let head = Rect::from_center_size(pos2(active_x, cy), vec2(head_w, head_h));
        painter.rect_filled(
            head.expand(3.5),
            CornerRadius::same(6),
            with_alpha(palette.primary, if is_hot { 80 } else { 52 }),
        );
        painter.rect_filled(head, CornerRadius::same(3), palette.primary);
        painter.rect_filled(
            head.shrink2(vec2(1.4, 3.0)),
            CornerRadius::same(2),
            with_alpha(Color32::WHITE, 140),
        );
    }
}

/// Option C — Liquid Glass & Crystal Reflections timeline with translucent frosted capsule,
/// undulating GPU vertex-colored liquid-crystal ribbon, internal caustics, specular highlights,
/// and a luminous crystal-glass capsule playhead.
#[allow(clippy::too_many_arguments)]
fn paint_timeline_liquid_glass(
    painter: &egui::Painter,
    palette: &MaterialPalette,
    track_left: f32,
    track_right: f32,
    track_w: f32,
    cy: f32,
    active_x: f32,
    buffered_fraction: f32,
    enabled: bool,
    is_hot: bool,
    is_dragged: bool,
    audio: TimelineAudio<'_>,
    t: f32,
) {
    let tube_h: f32 = if is_hot { 11.5 } else { 10.5 };
    let tube_cr = CornerRadius::same((tube_h * 0.5).round() as u8);
    let tube_rect = Rect::from_min_max(
        pos2(track_left, cy - tube_h * 0.5),
        pos2(track_right, cy + tube_h * 0.5),
    );

    // 1. Frosted translucent glass capsule background
    let glass_bg = if palette.dark {
        with_alpha(palette.surface_container_highest, 115)
    } else {
        with_alpha(palette.surface_container_highest, 155)
    };
    painter.rect_filled(tube_rect, tube_cr, glass_bg);

    // Subtle buffered liquid tint inside glass capsule
    if enabled && buffered_fraction > 0.01 {
        let buf_x = track_left + track_w * buffered_fraction.clamp(0.0, 1.0);
        let buf_rect = Rect::from_min_max(
            pos2(track_left, cy - tube_h * 0.5 + 1.0),
            pos2(buf_x, cy + tube_h * 0.5 - 1.0),
        );
        painter.rect_filled(
            buf_rect,
            tube_cr,
            with_alpha(palette.primary, if palette.dark { 26 } else { 36 }),
        );
    }

    // Soft glass interior specular sheen band gliding across the unplayed crystal capsule
    let sheen_left = if enabled { active_x } else { track_left };
    let sheen_span = (track_right - sheen_left).max(0.0);
    if sheen_span > 24.0 {
        let sheen_y = cy - tube_h * 0.24;
        let drift = ((t * 0.14).fract()) * sheen_span;
        let s_center = sheen_left + drift;
        let half_len = (sheen_span * 0.28).clamp(28.0, 140.0);
        let x0 = (s_center - half_len).max(sheen_left + 4.0);
        let x1 = (s_center + half_len).min(track_right - 4.0);
        if x1 > x0 + 6.0 {
            let mut sheen = Mesh::default();
            let xm = (x0 + x1) * 0.5;
            let clear = Color32::TRANSPARENT;
            let bright = with_alpha(Color32::WHITE, if palette.dark { 46 } else { 95 });
            let h = 1.6;
            let verts = [
                (pos2(x0, sheen_y - h), clear),
                (pos2(x0, sheen_y + h), clear),
                (pos2(xm, sheen_y - h), bright),
                (pos2(xm, sheen_y + h), bright),
                (pos2(x1, sheen_y - h), clear),
                (pos2(x1, sheen_y + h), clear),
            ];
            for (p, c) in verts {
                sheen.vertices.push(Vertex {
                    pos: p,
                    uv: egui::epaint::WHITE_UV,
                    color: c,
                });
            }
            sheen.indices.extend_from_slice(&[0, 1, 2, 1, 2, 3, 2, 3, 4, 3, 4, 5]);
            painter.add(Shape::mesh(sheen));
        }
    }

    // Crisp outer glass rim border
    painter.rect_stroke(
        tube_rect,
        tube_cr,
        Stroke::new(
            1.0,
            with_alpha(
                mix_color(palette.outline_variant, Color32::WHITE, 0.35),
                if palette.dark { 135 } else { 180 },
            ),
        ),
        StrokeKind::Inside,
    );

    // 2. Undulating translucent liquid-crystal wave ribbon on the played portion
    let span = (active_x - track_left).max(0.0);
    if enabled && span > 4.0 {
        let steps = ((span / 3.2).ceil() as usize).clamp(12, 220);
        let energy = if audio.is_playing {
            (0.28 + audio.level * 0.72).clamp(0.25, 1.0)
        } else {
            (0.14 + audio.level * 0.45).clamp(0.14, 0.45)
        };

        let pearl = mix_color(palette.primary, Color32::WHITE, 0.58);
        let crystal_rim = mix_color(palette.primary, Color32::WHITE, 0.78);
        let core_tint = with_alpha(palette.primary, 92);
        let glow_tint = with_alpha(palette.primary, 40);
        let lower_caustic =
            with_alpha(mix_color(palette.primary, palette.primary_container, 0.32), 195);
        let upper_caustic = with_alpha(pearl, 215);

        let mut bloom_mesh = Mesh::default();
        let mut body_mesh = Mesh::default();
        let mut top_ridge = Vec::with_capacity(steps + 1);
        let mut inner_caustic = Vec::with_capacity(steps + 1);
        let mut bot_ridge = Vec::with_capacity(steps + 1);

        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let x = track_left + span * u;

            // Smooth entry from left cap and gentle swell approaching the crystal playhead
            let edge_in = (u * 10.0).min(1.0);
            let edge_out = ((1.0 - u) * 14.0).min(1.0);
            let swell = 0.55 + 0.55 * u.powf(1.2);
            let band = sample_band(audio.bands, u);

            let wave_y = ((x * 0.085 - t * (3.6 + audio.bass * 1.8)).sin() * 0.65
                + (x * 0.145 + t * 2.2).cos() * 0.35)
                * (1.0 + 4.4 * (band * 0.6 + audio.level * 0.4))
                * energy
                * edge_in
                * edge_out
                * swell;

            let thickness = (3.4
                + 3.6 * (0.5 + 0.5 * (x * 0.065 - t * 2.7 + 1.1).sin()) * (0.45 + band * 0.75) * energy * swell)
                .clamp(2.8, 7.8)
                * (0.72 + 0.28 * edge_in);

            let y_mid = cy + wave_y.clamp(-4.6, 4.6);
            let y_top = (y_mid - thickness).max(cy - 10.8);
            let y_bot = (y_mid + thickness).min(cy + 10.8);

            // Soft refractive ambient glow mesh
            let bloom_pad = 3.5;
            bloom_mesh.vertices.push(Vertex {
                pos: pos2(x, y_top - bloom_pad),
                uv: egui::epaint::WHITE_UV,
                color: Color32::TRANSPARENT,
            });
            bloom_mesh.vertices.push(Vertex {
                pos: pos2(x, y_mid),
                uv: egui::epaint::WHITE_UV,
                color: glow_tint,
            });
            bloom_mesh.vertices.push(Vertex {
                pos: pos2(x, y_bot + bloom_pad),
                uv: egui::epaint::WHITE_UV,
                color: Color32::TRANSPARENT,
            });

            // 3-row translucent liquid crystal mesh: bright pearl top -> clear tinted glass center -> warm rose caustic bottom
            body_mesh.vertices.push(Vertex {
                pos: pos2(x, y_top),
                uv: egui::epaint::WHITE_UV,
                color: upper_caustic,
            });
            body_mesh.vertices.push(Vertex {
                pos: pos2(x, y_mid),
                uv: egui::epaint::WHITE_UV,
                color: core_tint,
            });
            body_mesh.vertices.push(Vertex {
                pos: pos2(x, y_bot),
                uv: egui::epaint::WHITE_UV,
                color: lower_caustic,
            });

            if i > 0 {
                let base = ((i - 1) * 3) as u32;
                let next = (i * 3) as u32;
                for m in [&mut bloom_mesh, &mut body_mesh] {
                    // Upper strip
                    m.indices.extend_from_slice(&[
                        base,
                        base + 1,
                        next,
                        base + 1,
                        next,
                        next + 1,
                    ]);
                    // Lower strip
                    m.indices.extend_from_slice(&[
                        base + 1,
                        base + 2,
                        next + 1,
                        base + 2,
                        next + 1,
                        next + 2,
                    ]);
                }
            }

            top_ridge.push(pos2(x, y_top + 0.6));
            bot_ridge.push(pos2(x, y_bot - 0.6));

            // Internal counter-flowing liquid caustic filament
            let caustic_off = (x * 0.12 + t * 4.4).sin() * (thickness * 0.48);
            inner_caustic.push(pos2(x, y_mid + caustic_off));
        }

        painter.add(Shape::mesh(bloom_mesh));
        painter.add(Shape::mesh(body_mesh));

        // Internal luminous caustic ribbon
        painter.add(Shape::line(
            inner_caustic,
            Stroke::new(1.8, with_alpha(crystal_rim, 145)),
        ));
        // Lower tinted glass refraction edge
        painter.add(Shape::line(
            bot_ridge,
            Stroke::new(1.3, with_alpha(palette.primary, 210)),
        ));
        // Crisp bright white specular glass highlight along the upper crest
        painter.add(Shape::line(
            top_ridge,
            Stroke::new(1.6, with_alpha(Color32::WHITE, 215)),
        ));
    }

    // 3. Luminous crystal-glass capsule playhead with specular highlight rim
    if enabled {
        let cap_w: f32 = if is_dragged {
            9.5
        } else if is_hot {
            8.5
        } else {
            7.5
        };
        let cap_h = if is_dragged { 22.0 } else { 20.0 };
        let cap_cr = CornerRadius::same((cap_w * 0.5).round() as u8);
        let cap = Rect::from_center_size(pos2(active_x, cy), vec2(cap_w, cap_h));

        // Soft rose refractive bloom around crystal handle
        painter.rect_filled(
            cap.expand(4.0),
            CornerRadius::same(8),
            with_alpha(palette.primary, if is_hot { 88 } else { 54 }),
        );
        // Translucent frosted crystal fill
        painter.rect_filled(cap, cap_cr, with_alpha(palette.primary, 138));
        // Inner vertical specular glint on left side of crystal handle
        let glint_x = cap.left() + 2.1;
        painter.line_segment(
            [pos2(glint_x, cap.top() + 3.5), pos2(glint_x, cap.bottom() - 4.5)],
            Stroke::new(1.3, with_alpha(Color32::WHITE, 185)),
        );
        // Bright white glass rim
        painter.rect_stroke(
            cap,
            cap_cr,
            Stroke::new(1.3, with_alpha(Color32::WHITE, 225)),
            StrokeKind::Inside,
        );
    }
}

/// Material Design 3 Volume Slider. Returns `Some(new_volume)` when changed.
pub fn m3_volume_slider(
    ui: &mut Ui,
    palette: &MaterialPalette,
    volume: f32,
    muted: bool,
    width: f32,
) -> Option<f32> {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let left = rect.left() + 6.0;
    let right = rect.right() - 6.0;
    let w = (right - left).max(1.0);
    let cy = rect.center().y;

    let mut changed = None;
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let v = ((pos.x - left) / w).clamp(0.0, 1.0);
        changed = Some(v);
    }

    // Allow scrolling the mouse wheel over the volume bar!
    if response.hovered() {
        let scroll_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.5 {
            let delta = (scroll_y / 300.0).clamp(-0.08, 0.08);
            changed = Some((volume + delta).clamp(0.0, 1.0));
        }
    }

    let shown = if muted {
        0.0
    } else {
        changed.unwrap_or(volume).clamp(0.0, 1.0)
    };
    let fill_x = left + w * shown;
    let painter = ui.painter();

    let h = 4.0;
    painter.rect_filled(
        Rect::from_min_max(pos2(left, cy - h * 0.5), pos2(right, cy + h * 0.5)),
        CornerRadius::same(2),
        palette.surface_container_highest,
    );
    if shown > 0.005 {
        painter.rect_filled(
            Rect::from_min_max(pos2(left, cy - h * 0.5), pos2(fill_x, cy + h * 0.5)),
            CornerRadius::same(2),
            palette.primary,
        );
    }
    let thumb_r = if response.hovered() || response.dragged() {
        6.0
    } else {
        4.5
    };
    painter.circle_filled(pos2(fill_x, cy), thumb_r, palette.primary);

    changed
}

/// Paints high-resolution square album art with automatic center-cropping (fixes 16:9 YouTube
/// thumbnails cleanly!), rounded M3 corners, optional dynamic ambient glow, and crisp fallback art.
pub fn paint_cover_art(
    ui: &mut Ui,
    rect: Rect,
    texture: Option<&TextureHandle>,
    palette: &MaterialPalette,
    corner_radius: u8,
    ambient_glow: bool,
) {
    let painter = ui.painter();

    if ambient_glow {
        // Multi-layer soft ambient glow inspired by Material You media cards
        let glow_layers = [
            (26.0, if palette.dark { 18 } else { 14 }),
            (16.0, if palette.dark { 28 } else { 20 }),
            (8.0, if palette.dark { 40 } else { 28 }),
        ];
        for (expand, alpha) in glow_layers {
            let gr = rect.expand(expand).translate(vec2(0.0, expand * 0.22));
            painter.rect_filled(
                gr,
                CornerRadius::same(corner_radius.saturating_add(10)),
                with_alpha(palette.ambient_glow, alpha),
            );
        }
    }

    let cr = CornerRadius::same(corner_radius);
    if let Some(tex) = texture {
        let [w, h] = tex.resolution();
        let uv = center_square_uv(w as f32, h as f32);
        Image::from_texture(SizedTexture::new(tex.id(), rect.size()))
            .uv(uv)
            .corner_radius(cr)
            .paint_at(ui, rect);
        painter.rect_stroke(
            rect,
            cr,
            Stroke::new(1.0, with_alpha(palette.on_surface, if palette.dark { 22 } else { 18 })),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_filled(rect, cr, palette.surface_container_high);
        painter.rect_stroke(
            rect,
            cr,
            Stroke::new(1.0, palette.outline_variant),
            StrokeKind::Inside,
        );
        let icon_sz = (rect.width().min(rect.height()) * 0.36).clamp(18.0, 64.0);
        let ir = Rect::from_center_size(rect.center(), Vec2::splat(icon_sz));
        paint_icon(painter, ir, Icon::MusicNote, palette.on_surface_variant);
    }
}

fn center_square_uv(w: f32, h: f32) -> Rect {
    if w <= 1.0 || h <= 1.0 || (w - h).abs() < 2.0 {
        return Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    }
    if w > h {
        let frac = h / w;
        let pad = (1.0 - frac) * 0.5;
        Rect::from_min_max(pos2(pad, 0.0), pos2(1.0 - pad, 1.0))
    } else {
        let frac = w / h;
        let pad = (1.0 - frac) * 0.5;
        Rect::from_min_max(pos2(0.0, pad), pos2(1.0, 1.0 - pad))
    }
}

/// Animated 3-bar audio equalizer badge painted on the active track row.
pub fn paint_equalizer_bars(ui: &mut Ui, rect: Rect, color: Color32, animated: bool) {
    let t = if animated {
        ui.ctx().request_repaint();
        ui.ctx().input(|i| i.time) as f32
    } else {
        0.0
    };
    let painter = ui.painter();
    let bar_w = (rect.width() / 5.0).max(2.5);
    let gap = bar_w * 0.7;
    let total_w = bar_w * 3.0 + gap * 2.0;
    let start_x = rect.center().x - total_w * 0.5;
    let phases = [0.0f32, 2.1, 4.0];
    let speeds = [5.4f32, 7.1, 6.2];

    for i in 0..3 {
        let h_frac = if animated {
            0.28 + 0.68 * ((t * speeds[i] + phases[i]).sin() * 0.5 + 0.5)
        } else {
            0.35 + (i as f32) * 0.12
        };
        let bh = rect.height() * h_frac;
        let bx = start_x + i as f32 * (bar_w + gap);
        let br = Rect::from_min_max(pos2(bx, rect.bottom() - bh), pos2(bx + bar_w, rect.bottom()));
        painter.rect_filled(br, CornerRadius::same(1), color);
    }
}

pub enum TrackRowAction {
    None,
    Play,
    AddToQueue,
    ToggleFavorite,
    ToggleOffline,
    RemoveFromQueue,
}

/// Material Design 3 Track List Item with cover thumbnail, title/artist, duration, and quick actions.
#[allow(clippy::too_many_arguments)]
pub fn track_row(
    ui: &mut Ui,
    palette: &MaterialPalette,
    track: &Track,
    cover: Option<&TextureHandle>,
    is_current: bool,
    is_playing: bool,
    is_favorite: bool,
    offline_status: OfflineStatus,
    show_remove: bool,
    index_badge: Option<usize>,
) -> TrackRowAction {
    let row_h = 62.0;
    let full_w = ui.available_width().max(240.0);
    let (rect, response) = ui.allocate_exact_size(vec2(full_w, row_h), Sense::click());

    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let cr = CornerRadius::same(14);
    if is_current {
        ui.painter()
            .rect_filled(rect, cr, with_alpha(palette.primary_container, if palette.dark { 170 } else { 150 }));
        ui.painter().rect_stroke(
            rect,
            cr,
            Stroke::new(1.0, with_alpha(palette.primary, 90)),
            StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, cr, palette.surface_container_high);
    }

    let mut action = TrackRowAction::None;

    let mut x = rect.left() + 10.0;
    if let Some(num) = index_badge {
        let num_rect = Rect::from_center_size(pos2(x + 12.0, rect.center().y), vec2(24.0, 20.0));
        if is_current {
            paint_equalizer_bars(ui, Rect::from_center_size(num_rect.center(), vec2(14.0, 14.0)), palette.primary, is_playing);
        } else {
            ui.painter().text(
                num_rect.center(),
                Align2::CENTER_CENTER,
                format!("{num}"),
                regular_font(12.5),
                palette.on_surface_variant,
            );
        }
        x += 28.0;
    }

    // Cover art thumbnail
    let cover_rect = Rect::from_center_size(pos2(x + 23.0, rect.center().y), Vec2::splat(46.0));
    paint_cover_art(ui, cover_rect, cover, palette, 10, false);
    if is_current && index_badge.is_none() {
        ui.painter()
            .rect_filled(cover_rect, CornerRadius::same(10), Color32::from_black_alpha(120));
        paint_equalizer_bars(
            ui,
            Rect::from_center_size(cover_rect.center(), vec2(18.0, 16.0)),
            Color32::WHITE,
            is_playing,
        );
    }
    x = cover_rect.right() + 12.0;

    // Reserve right side for action buttons (Queue/Remove, Offline, Favorite) + duration
    let right_reserved = 176.0;
    let text_right = (rect.right() - right_reserved).max(x + 60.0);
    let text_max_w = (text_right - x).max(40.0);

    // Title + Subtitle (clipped cleanly)
    let title_color = if is_current {
        palette.primary
    } else {
        palette.on_surface
    };
    let subtitle = match &track.album {
        Some(alb) if !alb.is_empty() && alb != &track.title => {
            format!("{} · {}", track.artist, alb)
        }
        _ => track.artist.clone(),
    };

    let clip_rect = Rect::from_min_max(pos2(x, rect.top() + 6.0), pos2(text_right, rect.bottom() - 6.0));
    let clipped_painter = ui.painter().with_clip_rect(clip_rect);
    let title_text = truncate_to_width(&clipped_painter, &track.title, semibold_font(14.0), text_max_w);
    let sub_text = truncate_to_width(&clipped_painter, &subtitle, regular_font(12.5), text_max_w);

    clipped_painter.text(
        pos2(x, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        title_text,
        semibold_font(14.0),
        title_color,
    );
    clipped_painter.text(
        pos2(x, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        sub_text,
        regular_font(12.5),
        palette.on_surface_variant,
    );

    // Right controls area (Duration + Favorite + Queue/Remove)
    let actions_rect = Rect::from_min_max(pos2(text_right + 4.0, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
    let mut clicked_sub_button = false;

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(actions_rect)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            if show_remove {
                let rm = m3_icon_button(ui, palette, Icon::Trash, 32.0, false, false, "Quitar de la cola");
                if rm.clicked() {
                    action = TrackRowAction::RemoveFromQueue;
                    clicked_sub_button = true;
                }
            } else {
                let add = m3_icon_button(ui, palette, Icon::AddToQueue, 32.0, false, false, "Añadir a la cola");
                if add.clicked() {
                    action = TrackRowAction::AddToQueue;
                    clicked_sub_button = true;
                }
            }

            let fav_icon = if is_favorite {
                Icon::HeartFilled
            } else {
                Icon::HeartOutline
            };
            let fav_btn = m3_icon_button(
                ui,
                palette,
                fav_icon,
                32.0,
                is_favorite,
                false,
                if is_favorite {
                    "Quitar de favoritos"
                } else {
                    "Guardar en favoritos"
                },
            );
            if fav_btn.clicked() {
                action = TrackRowAction::ToggleFavorite;
                clicked_sub_button = true;
            }

            if paint_offline_icon_button(ui, palette, offline_status) {
                action = TrackRowAction::ToggleOffline;
                clicked_sub_button = true;
            }

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(track.formatted_duration())
                    .font(regular_font(12.0))
                    .color(palette.on_surface_variant),
            );
        },
    );

    if response.clicked() && !clicked_sub_button {
        action = TrackRowAction::Play;
    }

    action
}

/// Compact 32x32 Material 3 offline button showing Download icon, circular progress ring,
/// or active OfflinePin badge. Returns `true` when clicked.
fn paint_offline_icon_button(
    ui: &mut Ui,
    palette: &MaterialPalette,
    status: OfflineStatus,
) -> bool {
    match status {
        OfflineStatus::NotSaved => m3_icon_button(
            ui,
            palette,
            Icon::Download,
            32.0,
            false,
            false,
            "Descargar para escuchar offline",
        )
        .clicked(),
        OfflineStatus::Saved => m3_icon_button(
            ui,
            palette,
            Icon::OfflinePin,
            32.0,
            true,
            false,
            "Guardada offline · Clic para eliminar",
        )
        .clicked(),
        OfflineStatus::Queued | OfflineStatus::Downloading(_) => {
            let size = 32.0;
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
            let painter = ui.painter();
            let center = rect.center();
            let r = 10.5;
            painter.circle_stroke(
                center,
                r,
                Stroke::new(2.2, with_alpha(palette.outline_variant, 160)),
            );

            let (frac, tooltip) = match status {
                OfflineStatus::Downloading(p) => (
                    p.clamp(0.05, 1.0),
                    format!("Descargando offline ({}%)…", (p * 100.0).round() as u32),
                ),
                _ => {
                    ui.ctx().request_repaint();
                    (0.25, "En cola de descarga offline…".to_string())
                }
            };

            let start = if matches!(status, OfflineStatus::Queued) {
                (ui.ctx().input(|i| i.time) as f32) * 4.5
            } else {
                -std::f32::consts::FRAC_PI_2
            };
            let sweep = TAU * frac;
            let steps = 20;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = start + sweep * (i as f32 / steps as f32);
                    center + vec2(a.cos(), a.sin()) * r
                })
                .collect();
            painter.add(Shape::line(pts, Stroke::new(2.4, palette.primary)));

            let ir = Rect::from_center_size(center, Vec2::splat(13.0));
            paint_icon(painter, ir, Icon::Download, palette.primary);

            let _ = resp.on_hover_text(tooltip);
            false
        }
    }
}

/// Material Design 3 Elevated Album Card for Discover & Album Search grids.
pub fn album_card(
    ui: &mut Ui,
    palette: &MaterialPalette,
    album: &AlbumSummary,
    cover: Option<&TextureHandle>,
    card_w: f32,
) -> Response {
    let art_sz = card_w - 20.0;
    let card_h = art_sz + 66.0;
    let (rect, response) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let painter = ui.painter();
    let cr = CornerRadius::same(18);
    let bg = if response.hovered() {
        palette.surface_container_high
    } else {
        palette.surface_container_low
    };
    painter.rect_filled(rect, cr, bg);
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, with_alpha(palette.outline_variant, 130)),
        StrokeKind::Inside,
    );

    let art_rect = Rect::from_min_size(rect.min + vec2(10.0, 10.0), Vec2::splat(art_sz));
    paint_cover_art(ui, art_rect, cover, palette, 12, false);

    let painter = ui.painter();
    let title_y = art_rect.bottom() + 18.0;
    let sub_y = art_rect.bottom() + 36.0;
    let text_w = art_sz;

    let title = truncate_to_width(painter, &album.title, semibold_font(13.5), text_w);
    let sub = match album.year {
        Some(y) => format!("{} · {y}", album.artist),
        None => album.artist.clone(),
    };
    let sub = truncate_to_width(painter, &sub, regular_font(12.0), text_w);

    painter.text(
        pos2(art_rect.left(), title_y),
        Align2::LEFT_CENTER,
        title,
        semibold_font(13.5),
        palette.on_surface,
    );
    painter.text(
        pos2(art_rect.left(), sub_y),
        Align2::LEFT_CENTER,
        sub,
        regular_font(12.0),
        palette.on_surface_variant,
    );

    response
}

/// Material Design 3 Elevated Playlist Card for YouTube Music personal library playlists.
pub fn playlist_card(
    ui: &mut Ui,
    palette: &MaterialPalette,
    playlist: &PlaylistSummary,
    cover: Option<&TextureHandle>,
    card_w: f32,
) -> Response {
    let art_sz = card_w - 20.0;
    let card_h = art_sz + 66.0;
    let (rect, response) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let cr = CornerRadius::same(18);
    let bg = if response.hovered() {
        palette.surface_container_high
    } else {
        palette.surface_container_low
    };
    ui.painter().rect_filled(rect, cr, bg);
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, with_alpha(palette.outline_variant, 130)),
        StrokeKind::Inside,
    );

    let art_rect = Rect::from_min_size(rect.min + vec2(10.0, 10.0), Vec2::splat(art_sz));
    paint_cover_art(ui, art_rect, cover, palette, 12, false);

    let painter = ui.painter();
    let title_y = art_rect.bottom() + 18.0;
    let sub_y = art_rect.bottom() + 36.0;
    let text_w = art_sz;

    let title = truncate_to_width(painter, &playlist.title, semibold_font(13.5), text_w);
    let sub = match playlist.track_count {
        Some(n) => format!("{} · {n} pistas", playlist.author),
        None => playlist.author.clone(),
    };
    let sub = truncate_to_width(painter, &sub, regular_font(12.0), text_w);

    painter.text(
        pos2(art_rect.left(), title_y),
        Align2::LEFT_CENTER,
        title,
        semibold_font(13.5),
        palette.on_surface,
    );
    painter.text(
        pos2(art_rect.left(), sub_y),
        Align2::LEFT_CENTER,
        sub,
        regular_font(12.0),
        palette.on_surface_variant,
    );

    response
}

pub fn truncate_to_width(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    max_width: f32,
) -> String {
    if max_width <= 12.0 {
        return String::new();
    }
    let full = painter.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    if full.size().x <= max_width {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let mut candidate: String = chars.iter().collect();
        candidate.push('…');
        let g = painter.layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE);
        if g.size().x <= max_width {
            return candidate;
        }
    }
    "…".to_string()
}
