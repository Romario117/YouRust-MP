use crate::audio::AudioSnapshot;
use crate::icons::{Icon, paint_icon};
use crate::models::{LyricsData, PlayerViewMode, RepeatMode, TimelineStyle, Track, format_time};
use crate::theme::{MaterialPalette, with_alpha};
use crate::ui::lyrics_panel::{LyricsAction, LyricsViewState, render_lyrics_canvas};
use crate::ui::widgets::{
    TimelineAudio, m3_chip, m3_icon_button, m3_pill_button, m3_play_fab, m3_seek_bar,
    m3_volume_slider, paint_cover_art, regular_font, semibold_font, truncate_to_width,
};
use egui::{
    Align, Align2, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, RichText, ScrollArea,
    Sense, Stroke, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2,
};
use std::collections::HashMap;

pub enum CompactPlayerAction {
    None,
    TogglePlay,
    Prev,
    Next,
    Seek(f32),
    ToggleShuffle,
    CycleRepeat,
    ToggleFavorite(Track),
    SetVolume(f32),
    ToggleMute,
    ToggleLyrics,
    ToggleQueue,
    PlayQueueIndex(usize),
    RemoveQueueIndex(usize),
    ClearQueue,
    ReloadLyrics,
    ToggleAlwaysOnTop,
    SwitchMode(PlayerViewMode),
}

/// Compact vertical Material Design 3 Mini Player:
/// Large square HD cover art, ALL 5 transport controls, audio-reactive seek bar,
/// volume slider, Pin/Widget/Expand window controls, and an expandable synced Lyrics panel underneath.
#[allow(clippy::too_many_arguments)]
pub fn render_mini_player(
    ui: &mut Ui,
    palette: &MaterialPalette,
    track: Option<&Track>,
    cover_hd: Option<&TextureHandle>,
    audio: &AudioSnapshot,
    timeline_style: TimelineStyle,
    scrubbing: &mut Option<f32>,
    shuffle: bool,
    repeat: RepeatMode,
    is_favorite: bool,
    always_on_top: bool,
    show_lyrics: bool,
    lyrics: Option<&LyricsData>,
    lyrics_loading: bool,
    karaoke_lyrics_beta: bool,
    lyrics_state: &mut LyricsViewState,
) -> CompactPlayerAction {
    let mut action = CompactPlayerAction::None;
    ui.spacing_mut().item_spacing.y = 4.0;
    let avail_w = ui.available_width().max(260.0);
    let avail_h = ui.available_height().max(420.0);

    // 1. Minimal top header: brand badge + Pin / Micro Widget / Expand to Classic
    ui.horizontal(|ui| {
        let (logo_r, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
        ui.painter().rect_filled(logo_r, CornerRadius::same(7), palette.primary_container);
        let ir = Rect::from_center_size(logo_r.center(), Vec2::splat(13.0));
        paint_icon(ui.painter(), ir, Icon::NowPlaying, palette.on_primary_container);
        ui.add_space(4.0);
        ui.label(
            RichText::new("YouRust MP")
                .font(semibold_font(12.5))
                .color(palette.on_surface_variant),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if m3_icon_button(
                ui,
                palette,
                Icon::ExpandFull,
                28.0,
                false,
                false,
                "Volver al modo clásico (Ctrl+M)",
            )
            .clicked()
            {
                action = CompactPlayerAction::SwitchMode(PlayerViewMode::Classic);
            }
            if m3_icon_button(
                ui,
                palette,
                Icon::MicroWidget,
                28.0,
                false,
                false,
                "Cambiar a Micro reproductor (Widget)",
            )
            .clicked()
            {
                action = CompactPlayerAction::SwitchMode(PlayerViewMode::Micro);
            }
            if m3_icon_button(
                ui,
                palette,
                Icon::Pin,
                28.0,
                always_on_top,
                false,
                if always_on_top {
                    "Siempre encima: Activado"
                } else {
                    "Siempre encima: Desactivado"
                },
            )
            .clicked()
            {
                action = CompactPlayerAction::ToggleAlwaysOnTop;
            }
        });
    });

    ui.add_space(6.0);

    // 2. Centered square HD album cover with Material You glow (height-aware so bottom controls never clip)
    let max_art_by_h = if show_lyrics {
        210.0
    } else {
        (avail_h - 275.0).max(150.0)
    };
    let art_sz = (avail_w - 56.0).min(max_art_by_h).clamp(150.0, 218.0);
    ui.vertical_centered(|ui| {
        let (art_rect, _) = ui.allocate_exact_size(Vec2::splat(art_sz), Sense::hover());
        paint_cover_art(ui, art_rect, cover_hd, palette, 20, true);
    });

    ui.add_space(10.0);

    // 3. Title + Artist + Favorite heart
    ui.horizontal(|ui| {
        let text_w = (avail_w - 44.0).max(140.0);
        ui.allocate_ui_with_layout(
            vec2(text_w, 42.0),
            Layout::top_down(Align::Min),
            |ui| {
                let (title, artist) = match track {
                    Some(t) => (t.title.as_str(), t.artist.as_str()),
                    None => ("Sin reproducción", "Abre el modo clásico para elegir música"),
                };
                let t_clip = truncate_to_width(ui.painter(), title, semibold_font(16.5), text_w);
                let a_clip = truncate_to_width(ui.painter(), artist, regular_font(13.0), text_w);
                ui.label(
                    RichText::new(t_clip)
                        .font(semibold_font(16.5))
                        .color(palette.on_surface),
                );
                ui.label(
                    RichText::new(a_clip)
                        .font(regular_font(13.0))
                        .color(palette.primary),
                );
            },
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(tr) = track {
                if m3_icon_button(
                    ui,
                    palette,
                    if is_favorite {
                        Icon::HeartFilled
                    } else {
                        Icon::HeartOutline
                    },
                    34.0,
                    is_favorite,
                    false,
                    if is_favorite {
                        "Quitar de favoritos"
                    } else {
                        "Guardar en favoritos"
                    },
                )
                .clicked()
                {
                    action = CompactPlayerAction::ToggleFavorite(tr.clone());
                }
            }
        });
    });

    ui.add_space(4.0);

    // 4. Audio-reactive Timeline + Timestamps
    let dur = audio.duration_secs.max(
        track
            .and_then(|t| t.duration_secs)
            .unwrap_or(0) as f32,
    );
    let live_audio = TimelineAudio {
        is_playing: audio.is_playing,
        level: audio.audio_level,
        bass: audio.audio_bass,
        treble: audio.audio_treble,
        bands: &audio.audio_bands,
    };
    ui.allocate_ui(vec2(avail_w, 24.0), |ui| {
        if let Some(target) = m3_seek_bar(
            ui,
            palette,
            audio.position_secs,
            dur,
            audio.buffered_fraction,
            scrubbing,
            audio.has_track && !audio.is_loading,
            timeline_style,
            live_audio,
        ) {
            action = CompactPlayerAction::Seek(target);
        }
    });
    let shown_pos = scrubbing.unwrap_or(audio.position_secs);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format_time(shown_pos))
                .font(regular_font(11.0))
                .color(palette.on_surface_variant),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format_time(dur))
                    .font(regular_font(11.0))
                    .color(palette.on_surface_variant),
            );
        });
    });

    ui.add_space(4.0);

    // 5. ALL 5 Transport Controls centered (Shuffle · Prev · Play FAB · Next · Repeat)
    let controls_w = 34.0 + 38.0 + 50.0 + 38.0 + 34.0 + 10.0 * 4.0;
    let pad = ((avail_w - controls_w) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        if pad > 0.0 {
            ui.add_space(pad);
        }
        ui.spacing_mut().item_spacing.x = 10.0;

        if m3_icon_button(ui, palette, Icon::Shuffle, 34.0, shuffle, false, "Aleatorio").clicked() {
            action = CompactPlayerAction::ToggleShuffle;
        }
        if m3_icon_button(ui, palette, Icon::SkipPrevious, 38.0, false, false, "Anterior").clicked()
        {
            action = CompactPlayerAction::Prev;
        }
        if m3_play_fab(
            ui,
            palette,
            50.0,
            audio.is_playing,
            audio.is_loading,
            audio.has_track,
        )
        .clicked()
        {
            action = CompactPlayerAction::TogglePlay;
        }
        if m3_icon_button(ui, palette, Icon::SkipNext, 38.0, false, false, "Siguiente").clicked() {
            action = CompactPlayerAction::Next;
        }
        let rep_icon = if repeat == RepeatMode::One {
            Icon::RepeatOne
        } else {
            Icon::Repeat
        };
        if m3_icon_button(
            ui,
            palette,
            rep_icon,
            34.0,
            repeat != RepeatMode::Off,
            false,
            repeat.label(),
        )
        .clicked()
        {
            action = CompactPlayerAction::CycleRepeat;
        }
    });

    ui.add_space(8.0);

    // 6. Bottom Utility Row: Lyrics Drawer Toggle on Left | Mute + Volume Slider on Right
    ui.horizontal(|ui| {
        if m3_chip(ui, palette, "Letra", show_lyrics, Some(Icon::Lyrics)).clicked() {
            action = CompactPlayerAction::ToggleLyrics;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(new_vol) = m3_volume_slider(ui, palette, audio.volume, audio.muted, 84.0) {
                action = CompactPlayerAction::SetVolume(new_vol);
            }
            let vol_icon = if audio.muted || audio.volume <= 0.005 {
                Icon::VolumeMute
            } else if audio.volume < 0.5 {
                Icon::VolumeLow
            } else {
                Icon::VolumeHigh
            };
            if m3_icon_button(ui, palette, vol_icon, 30.0, audio.muted, false, "Silenciar (M)")
                .clicked()
            {
                action = CompactPlayerAction::ToggleMute;
            }
        });
    });

    // 7. Collapsible Synced Lyrics Drawer directly underneath
    if show_lyrics {
        ui.add_space(10.0);
        let rem_h = ui.available_height().max(180.0);
        Frame::new()
            .fill(palette.surface_container_low)
            .corner_radius(CornerRadius::same(18))
            .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 130)))
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_min_size(vec2((avail_w - 28.0).max(200.0), (rem_h - 24.0).max(140.0)));
                match render_lyrics_canvas(
                    ui,
                    palette,
                    track,
                    lyrics,
                    lyrics_loading,
                    audio.position_secs,
                    karaoke_lyrics_beta,
                    lyrics_state,
                    "mini_lyrics_scroll",
                    false,
                ) {
                    LyricsAction::Seek(s) => action = CompactPlayerAction::Seek(s),
                    LyricsAction::ReloadLyrics => action = CompactPlayerAction::ReloadLyrics,
                    LyricsAction::None => {}
                }
            });
    }

    action
}

/// Ultra-compact horizontal Desktop Widget ("Micro Reproductor"):
/// Miniature cover art, slim progress bar, essential controls WITHOUT Repeat and WITHOUT Lyrics,
/// plus a "Cola" toggle button that reveals the upcoming playlist drawer directly underneath.
#[allow(clippy::too_many_arguments)]
pub fn render_micro_widget(
    ui: &mut Ui,
    palette: &MaterialPalette,
    track: Option<&Track>,
    cover_thumb: Option<&TextureHandle>,
    audio: &AudioSnapshot,
    timeline_style: TimelineStyle,
    scrubbing: &mut Option<f32>,
    shuffle: bool,
    is_favorite: bool,
    always_on_top: bool,
    show_queue: bool,
    queue: &[Track],
    queue_index: Option<usize>,
    covers: &HashMap<String, TextureHandle>,
    lazy_covers: &mut Vec<String>,
) -> CompactPlayerAction {
    let mut action = CompactPlayerAction::None;
    ui.spacing_mut().item_spacing.y = 4.0;
    let avail_w = ui.available_width().max(280.0);

    // 1. Top Row: 56px Artwork + Title/Artist + Pin/Mini/Expand chrome icons
    ui.horizontal(|ui| {
        let (art_rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
        paint_cover_art(ui, art_rect, cover_thumb, palette, 12, false);

        ui.add_space(6.0);

        let chrome_w = 26.0 * 3.0 + 4.0 * 2.0 + 8.0;
        let text_w = (avail_w - 56.0 - 12.0 - chrome_w).max(96.0);
        ui.allocate_ui_with_layout(
            vec2(text_w, 52.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.add_space(6.0);
                let (title, artist) = match track {
                    Some(t) => (t.title.as_str(), t.artist.as_str()),
                    None => ("YouRust MP", "Sin reproducción"),
                };
                let t_clip = truncate_to_width(ui.painter(), title, semibold_font(14.5), text_w);
                let a_clip = truncate_to_width(ui.painter(), artist, regular_font(12.0), text_w);
                ui.label(
                    RichText::new(t_clip)
                        .font(semibold_font(14.5))
                        .color(palette.on_surface),
                );
                ui.label(
                    RichText::new(a_clip)
                        .font(regular_font(12.0))
                        .color(palette.primary),
                );
            },
        );

        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if m3_icon_button(
                ui,
                palette,
                Icon::ExpandFull,
                26.0,
                false,
                false,
                "Volver al modo clásico (Ctrl+Shift+M)",
            )
            .clicked()
            {
                action = CompactPlayerAction::SwitchMode(PlayerViewMode::Classic);
            }
            if m3_icon_button(
                ui,
                palette,
                Icon::MiniPlayer,
                26.0,
                false,
                false,
                "Cambiar a Mini reproductor",
            )
            .clicked()
            {
                action = CompactPlayerAction::SwitchMode(PlayerViewMode::Mini);
            }
            if m3_icon_button(
                ui,
                palette,
                Icon::Pin,
                26.0,
                always_on_top,
                false,
                if always_on_top {
                    "Siempre encima: Activado"
                } else {
                    "Siempre encima: Desactivado"
                },
            )
            .clicked()
            {
                action = CompactPlayerAction::ToggleAlwaysOnTop;
            }
        });
    });

    ui.add_space(4.0);

    // 2. Slim Seek Bar + tiny Timestamps
    let dur = audio.duration_secs.max(
        track
            .and_then(|t| t.duration_secs)
            .unwrap_or(0) as f32,
    );
    let live_audio = TimelineAudio {
        is_playing: audio.is_playing,
        level: audio.audio_level,
        bass: audio.audio_bass,
        treble: audio.audio_treble,
        bands: &audio.audio_bands,
    };
    let shown_pos = scrubbing.unwrap_or(audio.position_secs);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format_time(shown_pos))
                .font(regular_font(10.5))
                .color(palette.on_surface_variant),
        );
        let bar_w = (ui.available_width() - 42.0).max(110.0);
        ui.allocate_ui(vec2(bar_w, 18.0), |ui| {
            if let Some(target) = m3_seek_bar(
                ui,
                palette,
                audio.position_secs,
                dur,
                audio.buffered_fraction,
                scrubbing,
                audio.has_track && !audio.is_loading,
                timeline_style,
                live_audio,
            ) {
                action = CompactPlayerAction::Seek(target);
            }
        });
        ui.label(
            RichText::new(format_time(dur))
                .font(regular_font(10.5))
                .color(palette.on_surface_variant),
        );
    });

    ui.add_space(6.0);

    // 3. Compact Control Row — NO Repeat & NO Lyrics:
    //    Shuffle · Prev · Play/Pause FAB · Next · Heart · Volume | Queue ("Cola") button on right
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;

        if m3_icon_button(ui, palette, Icon::Shuffle, 30.0, shuffle, false, "Aleatorio").clicked() {
            action = CompactPlayerAction::ToggleShuffle;
        }
        if m3_icon_button(ui, palette, Icon::SkipPrevious, 30.0, false, false, "Anterior").clicked()
        {
            action = CompactPlayerAction::Prev;
        }
        if m3_play_fab(
            ui,
            palette,
            40.0,
            audio.is_playing,
            audio.is_loading,
            audio.has_track,
        )
        .clicked()
        {
            action = CompactPlayerAction::TogglePlay;
        }
        if m3_icon_button(ui, palette, Icon::SkipNext, 30.0, false, false, "Siguiente").clicked() {
            action = CompactPlayerAction::Next;
        }
        if let Some(tr) = track {
            if m3_icon_button(
                ui,
                palette,
                if is_favorite {
                    Icon::HeartFilled
                } else {
                    Icon::HeartOutline
                },
                30.0,
                is_favorite,
                false,
                if is_favorite {
                    "Quitar de favoritos"
                } else {
                    "Guardar en favoritos"
                },
            )
            .clicked()
            {
                action = CompactPlayerAction::ToggleFavorite(tr.clone());
            }
        }

        let vol_icon = if audio.muted || audio.volume <= 0.005 {
            Icon::VolumeMute
        } else if audio.volume < 0.5 {
            Icon::VolumeLow
        } else {
            Icon::VolumeHigh
        };
        let vol_resp = m3_icon_button(
            ui,
            palette,
            vol_icon,
            30.0,
            audio.muted,
            false,
            "Silenciar (clic) o rueda para volumen",
        );
        if vol_resp.clicked() {
            action = CompactPlayerAction::ToggleMute;
        } else if vol_resp.hovered() {
            let scroll_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.5 {
                let delta = if scroll_y > 0.0 { 0.05 } else { -0.05 };
                action = CompactPlayerAction::SetVolume((audio.volume + delta).clamp(0.0, 1.0));
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if m3_chip(ui, palette, "Cola", show_queue, Some(Icon::Queue)).clicked() {
                action = CompactPlayerAction::ToggleQueue;
            }
        });
    });

    // 4. Collapsible Queue / Playlist Drawer directly underneath
    if show_queue {
        ui.add_space(8.0);
        let (div_r, _) = ui.allocate_exact_size(vec2(avail_w, 1.0), Sense::hover());
        ui.painter().line_segment(
            [
                pos2(div_r.left() + 2.0, div_r.center().y),
                pos2(div_r.right() - 2.0, div_r.center().y),
            ],
            Stroke::new(1.0, with_alpha(palette.outline_variant, 130)),
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let heading = if queue.is_empty() {
                "Lista de reproducción vacía".to_string()
            } else {
                format!("A continuación · {} canciones", queue.len())
            };
            ui.label(
                RichText::new(heading)
                    .font(semibold_font(12.5))
                    .color(palette.on_surface),
            );
            if !queue.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if m3_icon_button(ui, palette, Icon::Trash, 24.0, false, false, "Limpiar cola")
                        .clicked()
                    {
                        action = CompactPlayerAction::ClearQueue;
                    }
                });
            }
        });

        ui.add_space(6.0);

        let rem_h = ui.available_height().max(140.0);
        Frame::new()
            .fill(palette.surface_container_low)
            .corner_radius(CornerRadius::same(16))
            .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 120)))
            .inner_margin(Margin::symmetric(6, 6))
            .show(ui, |ui| {
                ui.set_min_size(vec2((avail_w - 12.0).max(200.0), (rem_h - 14.0).max(120.0)));
                if queue.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("No hay canciones en la cola.")
                                    .font(regular_font(12.5))
                                    .color(palette.on_surface_variant),
                            );
                            ui.add_space(8.0);
                            if m3_pill_button(
                                ui,
                                palette,
                                Some(Icon::Explore),
                                "Abrir modo clásico",
                                false,
                            )
                            .clicked()
                            {
                                action = CompactPlayerAction::SwitchMode(PlayerViewMode::Classic);
                            }
                        });
                    });
                } else {
                    let row_h = 44.0;
                    ScrollArea::vertical()
                        .id_salt("micro_widget_queue_scroll")
                        .auto_shrink([false, false])
                        .show_rows(ui, row_h, queue.len(), |ui, range| {
                            for idx in range {
                                let tr = &queue[idx];
                                let is_curr = queue_index == Some(idx);
                                let cover = covers
                                    .get(&tr.cover_url_thumb)
                                    .or_else(|| covers.get(&tr.cover_url_hd));
                                if cover.is_none() && !tr.cover_url_thumb.is_empty() {
                                    lazy_covers.push(tr.cover_url_thumb.clone());
                                }

                                let rw = ui.available_width().max(180.0);
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(rw, row_h - 2.0), Sense::click());
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }

                                let bg = if is_curr {
                                    with_alpha(palette.primary_container, 170)
                                } else if resp.hovered() {
                                    with_alpha(palette.on_surface, 14)
                                } else {
                                    egui::Color32::TRANSPARENT
                                };
                                if bg != egui::Color32::TRANSPARENT {
                                    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
                                }

                                // 32x32 thumbnail
                                let art_r = Rect::from_center_size(
                                    pos2(rect.left() + 22.0, rect.center().y),
                                    Vec2::splat(32.0),
                                );
                                paint_cover_art(ui, art_r, cover, palette, 7, false);

                                let right_w = if resp.hovered() { 34.0 } else { 42.0 };
                                let text_left = art_r.right() + 9.0;
                                let text_max_w = (rect.right() - right_w - text_left).max(60.0);
                                let t_clip = truncate_to_width(
                                    ui.painter(),
                                    &tr.title,
                                    semibold_font(12.5),
                                    text_max_w,
                                );
                                let a_clip = truncate_to_width(
                                    ui.painter(),
                                    &tr.artist,
                                    regular_font(11.0),
                                    text_max_w,
                                );

                                ui.painter().text(
                                    pos2(text_left, rect.center().y - 7.5),
                                    Align2::LEFT_CENTER,
                                    t_clip,
                                    semibold_font(12.5),
                                    if is_curr {
                                        palette.on_primary_container
                                    } else {
                                        palette.on_surface
                                    },
                                );
                                ui.painter().text(
                                    pos2(text_left, rect.center().y + 8.0),
                                    Align2::LEFT_CENTER,
                                    a_clip,
                                    regular_font(11.0),
                                    if is_curr {
                                        with_alpha(palette.on_primary_container, 200)
                                    } else {
                                        palette.on_surface_variant
                                    },
                                );

                                let mut remove_clicked = false;
                                if resp.hovered() {
                                    let btn_r = Rect::from_center_size(
                                        pos2(rect.right() - 16.0, rect.center().y),
                                        Vec2::splat(24.0),
                                    );
                                    ui.scope_builder(
                                        UiBuilder::new()
                                            .max_rect(btn_r)
                                            .layout(Layout::centered_and_justified(
                                                egui::Direction::LeftToRight,
                                            )),
                                        |ui| {
                                            if m3_icon_button(
                                                ui,
                                                palette,
                                                Icon::Close,
                                                24.0,
                                                false,
                                                false,
                                                "Quitar de la cola",
                                            )
                                            .clicked()
                                            {
                                                action = CompactPlayerAction::RemoveQueueIndex(idx);
                                                remove_clicked = true;
                                            }
                                        },
                                    );
                                } else if is_curr && audio.is_playing {
                                    let ind_r = Rect::from_center_size(
                                        pos2(rect.right() - 18.0, rect.center().y),
                                        Vec2::splat(16.0),
                                    );
                                    paint_icon(
                                        ui.painter(),
                                        ind_r,
                                        Icon::MusicNote,
                                        palette.primary,
                                    );
                                } else if let Some(d) = tr.duration_secs {
                                    ui.painter().text(
                                        pos2(rect.right() - 10.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        format_time(d as f32),
                                        regular_font(11.0),
                                        palette.on_surface_variant,
                                    );
                                }

                                if resp.clicked() && !remove_clicked {
                                    action = CompactPlayerAction::PlayQueueIndex(idx);
                                }
                            }
                        });
                }
            });
    }

    action
}
