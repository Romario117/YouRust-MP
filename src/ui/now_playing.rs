use crate::audio::AudioSnapshot;
use crate::icons::{Icon, paint_icon};
use crate::models::{LyricsData, PlayerViewMode, Track};
use crate::offline::OfflineStatus;
use crate::theme::{MaterialPalette, with_alpha};
use crate::ui::lyrics_panel::{LyricsAction, LyricsViewState, render_lyrics_canvas};
use crate::ui::widgets::{
    m3_chip, m3_pill_button, paint_cover_art, regular_font, semibold_font,
};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, RichText, Sense,
    Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2,
};

pub enum NowPlayingAction {
    None,
    Seek(f32),
    ToggleFavorite(Track),
    ToggleOffline(Track),
    OpenAlbum(String),
    GenerateRadio(Track),
    RetryPlayback,
    ReloadLyrics,
    GoExplore,
    SetPlayerMode(PlayerViewMode),
}

/// Flagship Material Design 3 Now Playing canvas displaying HD album artwork with dynamic
/// Material You ambient glow, quick Mini/Widget switches on the cover, action badges,
/// and interactive synced lyrics side-by-side (playback controls live exclusively in the bottom dock).
#[allow(clippy::too_many_arguments)]
pub fn render_now_playing(
    ui: &mut Ui,
    palette: &MaterialPalette,
    track: Option<&Track>,
    cover_hd: Option<&TextureHandle>,
    audio: &AudioSnapshot,
    is_favorite: bool,
    offline_status: OfflineStatus,
    lyrics: Option<&LyricsData>,
    lyrics_loading: bool,
    karaoke_lyrics_beta: bool,
    lyrics_state: &mut LyricsViewState,
) -> NowPlayingAction {
    let mut action = NowPlayingAction::None;

    let Some(track) = track else {
        ui.centered_and_justified(|ui| {
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(28))
                .stroke(Stroke::new(1.0, palette.outline_variant))
                .inner_margin(Margin::same(36))
                .show(ui, |ui| {
                    ui.set_max_width(460.0);
                    ui.vertical_centered(|ui| {
                        let (art_r, _) = ui.allocate_exact_size(Vec2::splat(130.0), Sense::hover());
                        paint_cover_art(ui, art_r, None, palette, 24, true);
                        ui.add_space(20.0);
                        ui.label(
                            RichText::new("YouRust MP — Tu música de escritorio, sin navegador")
                                .font(semibold_font(20.0))
                                .color(palette.on_surface),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Usa la barra de búsqueda superior o explora tendencias para reproducir cualquier canción con carátula HD, controles nativos y letra sincronizada.")
                                .font(regular_font(14.0))
                                .color(palette.on_surface_variant),
                        );
                        ui.add_space(22.0);
                        if m3_pill_button(ui, palette, Some(Icon::Explore), "Explorar música", true).clicked() {
                            action = NowPlayingAction::GoExplore;
                        }
                    });
                });
        });
        return action;
    };

    let avail = ui.available_size();
    let side_by_side = avail.x >= 760.0;

    if side_by_side {
        let left_w = (avail.x * 0.45).clamp(320.0, 470.0);
        let gap = 22.0;
        let right_w = (avail.x - left_w - gap).max(280.0);
        let full_h = avail.y.max(420.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // LEFT COLUMN: HD Cover Art + Quick Compact Mode Pills + Metadata & Badges
            ui.allocate_ui_with_layout(
                vec2(left_w, full_h),
                Layout::top_down(Align::Center),
                |ui| {
                    let act = render_artwork_and_badges(
                        ui,
                        palette,
                        track,
                        cover_hd,
                        audio,
                        is_favorite,
                        offline_status,
                        left_w,
                        full_h,
                    );
                    if !matches!(act, NowPlayingAction::None) {
                        action = act;
                    }
                },
            );

            // RIGHT COLUMN: Elevated Material 3 Lyrics Card
            ui.allocate_ui_with_layout(
                vec2(right_w, full_h),
                Layout::top_down(Align::Min),
                |ui| {
                    Frame::new()
                        .fill(palette.surface_container_low)
                        .corner_radius(CornerRadius::same(26))
                        .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 130)))
                        .inner_margin(Margin::symmetric(24, 20))
                        .show(ui, |ui| {
                            ui.set_min_size(vec2(right_w - 48.0, (full_h - 40.0).max(200.0)));
                            match render_lyrics_canvas(
                                ui,
                                palette,
                                Some(track),
                                lyrics,
                                lyrics_loading,
                                audio.position_secs,
                                karaoke_lyrics_beta,
                                lyrics_state,
                                "hero_lyrics_scroll",
                                true,
                            ) {
                                LyricsAction::Seek(secs) => action = NowPlayingAction::Seek(secs),
                                LyricsAction::ReloadLyrics => {
                                    action = NowPlayingAction::ReloadLyrics
                                }
                                LyricsAction::None => {}
                            }
                        });
                },
            );
        });
    } else {
        // Compact stacked layout for narrow windows
        egui::ScrollArea::vertical()
            .id_salt("now_playing_compact")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let act = render_artwork_and_badges(
                        ui,
                        palette,
                        track,
                        cover_hd,
                        audio,
                        is_favorite,
                        offline_status,
                        avail.x - 20.0,
                        460.0,
                    );
                    if !matches!(act, NowPlayingAction::None) {
                        action = act;
                    }
                });
                ui.add_space(18.0);
                Frame::new()
                    .fill(palette.surface_container_low)
                    .corner_radius(CornerRadius::same(24))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_min_height(320.0);
                        match render_lyrics_canvas(
                            ui,
                            palette,
                            Some(track),
                            lyrics,
                            lyrics_loading,
                            audio.position_secs,
                            karaoke_lyrics_beta,
                            lyrics_state,
                            "hero_lyrics_compact",
                            true,
                        ) {
                            LyricsAction::Seek(secs) => action = NowPlayingAction::Seek(secs),
                            LyricsAction::ReloadLyrics => action = NowPlayingAction::ReloadLyrics,
                            LyricsAction::None => {}
                        }
                    });
            });
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn render_artwork_and_badges(
    ui: &mut Ui,
    palette: &MaterialPalette,
    track: &Track,
    cover_hd: Option<&TextureHandle>,
    audio: &AudioSnapshot,
    is_favorite: bool,
    offline_status: OfflineStatus,
    col_w: f32,
    col_h: f32,
) -> NowPlayingAction {
    let mut action = NowPlayingAction::None;

    // Without duplicated transport controls below, the HD cover art gets more breathing room & optical balance
    let art_sz = ((col_w - 40.0).min(col_h - 190.0)).clamp(200.0, 385.0);
    let content_est_h = art_sz + 175.0;
    let top_pad = ((col_h - content_est_h) * 0.40).clamp(10.0, 56.0);
    ui.add_space(top_pad);

    // HD Album Cover with dynamic Material You ambient glow
    let (art_rect, _) = ui.allocate_exact_size(Vec2::splat(art_sz), Sense::hover());
    paint_cover_art(ui, art_rect, cover_hd, palette, 24, true);

    // Translucent floating quick-switch pills on top-right of the album cover (Mini · Widget)
    let pill_h = 26.0;
    let widget_w = 72.0;
    let mini_w = 58.0;
    let pad = 10.0;
    let gap = 6.0;
    let widget_rect = egui::Rect::from_min_size(
        pos2(art_rect.right() - pad - widget_w, art_rect.top() + pad),
        vec2(widget_w, pill_h),
    );
    let mini_rect = egui::Rect::from_min_size(
        pos2(widget_rect.left() - gap - mini_w, art_rect.top() + pad),
        vec2(mini_w, pill_h),
    );

    if paint_cover_overlay_pill(
        ui,
        mini_rect,
        palette,
        Icon::MiniPlayer,
        "Mini",
        "Activar Mini reproductor (Ctrl+M)",
    )
    .clicked()
    {
        action = NowPlayingAction::SetPlayerMode(PlayerViewMode::Mini);
    }
    if paint_cover_overlay_pill(
        ui,
        widget_rect,
        palette,
        Icon::MicroWidget,
        "Widget",
        "Activar Micro reproductor tipo widget (Ctrl+Shift+M)",
    )
    .clicked()
    {
        action = NowPlayingAction::SetPlayerMode(PlayerViewMode::Micro);
    }

    ui.add_space(20.0);

    // Song title
    ui.label(
        RichText::new(&track.title)
            .font(semibold_font(22.0))
            .color(palette.on_surface),
    );
    ui.add_space(4.0);

    // Artist
    ui.label(
        RichText::new(&track.artist)
            .font(regular_font(15.5))
            .color(palette.primary),
    );

    ui.add_space(14.0);

    // Quick Material chips row (symmetrically centered, never squeezes into vertical wrapping)
    let fav_icon = if is_favorite {
        Icon::HeartFilled
    } else {
        Icon::HeartOutline
    };
    let fav_label = if is_favorite { "En favoritos" } else { "Me gusta" };
    let album_chip_info: Option<(String, String)> = match (&track.album, &track.album_id) {
        (Some(alb_name), Some(alb_id)) => {
            let max_chars = if col_w >= 430.0 { 18 } else { 14 };
            let short = if alb_name.chars().count() > max_chars {
                format!(
                    "{}…",
                    alb_name
                        .chars()
                        .take(max_chars.saturating_sub(1))
                        .collect::<String>()
                )
            } else {
                alb_name.clone()
            };
            Some((short, alb_id.clone()))
        }
        _ => None,
    };
    let album_on_row1 = album_chip_info.is_some() && col_w >= 390.0;

    // Row 1: Action chips (Favorite · Radio Mix · optional Album)
    let row1_id = ui.make_persistent_id("np_action_chips_row1");
    let row1_w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(row1_id))
        .unwrap_or(220.0)
        .min((col_w - 16.0).max(180.0));
    let r1 = ui.allocate_ui_with_layout(
        vec2(row1_w, 34.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if m3_chip(ui, palette, fav_label, is_favorite, Some(fav_icon)).clicked() {
                action = NowPlayingAction::ToggleFavorite(track.clone());
            }
            if m3_chip(ui, palette, "Radio Mix", false, Some(Icon::Radio)).clicked() {
                action = NowPlayingAction::GenerateRadio(track.clone());
            }
            if album_on_row1 {
                if let Some((short, alb_id)) = &album_chip_info {
                    if m3_chip(ui, palette, short, false, Some(Icon::Album)).clicked() {
                        action = NowPlayingAction::OpenAlbum(alb_id.clone());
                    }
                }
            }
        },
    );
    let measured_r1 = r1.response.rect.width();
    if (measured_r1 - row1_w).abs() > 1.0 {
        ui.ctx().data_mut(|d| d.insert_temp(row1_id, measured_r1));
        ui.ctx().request_repaint();
    }

    // Row 2: Dedicated centered metadata row (Album if narrow + Offline action chip + audio codec pill)
    ui.add_space(8.0);
    let row2_id = ui.make_persistent_id("np_meta_chips_row2");
    let row2_w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(row2_id))
        .unwrap_or(240.0)
        .min((col_w - 16.0).max(160.0));
    let r2 = ui.allocate_ui_with_layout(
        vec2(row2_w, 34.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !album_on_row1 {
                if let Some((short, alb_id)) = &album_chip_info {
                    if m3_chip(ui, palette, short, false, Some(Icon::Album)).clicked() {
                        action = NowPlayingAction::OpenAlbum(alb_id.clone());
                    }
                }
            }

            let (off_label, off_selected, off_icon) = match offline_status {
                OfflineStatus::NotSaved => ("Guardar offline".to_string(), false, Icon::Download),
                OfflineStatus::Queued => ("En cola…".to_string(), false, Icon::Download),
                OfflineStatus::Downloading(p) => (
                    format!("Descargando {}%", (p * 100.0).round() as u32),
                    true,
                    Icon::Download,
                ),
                OfflineStatus::Saved => ("Offline".to_string(), true, Icon::OfflinePin),
            };
            let off_resp = m3_chip(ui, palette, &off_label, off_selected, Some(off_icon));
            if off_resp.clicked()
                && matches!(
                    offline_status,
                    OfflineStatus::NotSaved | OfflineStatus::Saved
                )
            {
                action = NowPlayingAction::ToggleOffline(track.clone());
            }

            if !audio.codec_label.is_empty() {
                paint_audio_quality_badge(ui, palette, &audio.codec_label);
            }
        },
    );
    let measured_r2 = r2.response.rect.width();
    if (measured_r2 - row2_w).abs() > 1.0 {
        ui.ctx().data_mut(|d| d.insert_temp(row2_id, measured_r2));
        ui.ctx().request_repaint();
    }

    // Error banner if playback failed
    if let Some(err) = &audio.error {
        ui.add_space(14.0);
        Frame::new()
            .fill(palette.error_container)
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_max_width((col_w - 24.0).max(220.0));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(err)
                            .font(regular_font(12.5))
                            .color(palette.on_error_container),
                    );
                    if m3_chip(ui, palette, "Reintentar", true, Some(Icon::Refresh)).clicked() {
                        action = NowPlayingAction::RetryPlayback;
                    }
                });
            });
    }

    // Subtle status pill when buffering
    if audio.is_loading {
        ui.add_space(12.0);
        Frame::new()
            .fill(palette.surface_container_high)
            .corner_radius(CornerRadius::same(12))
            .stroke(Stroke::new(1.0, palette.outline_variant))
            .inner_margin(Margin::symmetric(12, 5))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Conectando flujo de audio de YouTube Music…")
                        .font(regular_font(12.0))
                        .color(palette.on_surface_variant),
                );
            });
    }

    action
}

/// Sleek frosted dark Material 3 overlay button placed on the album artwork corner to switch modes.
fn paint_cover_overlay_pill(
    ui: &mut Ui,
    rect: egui::Rect,
    palette: &MaterialPalette,
    icon: Icon,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let id = ui.make_persistent_id(("cover_overlay_pill", label));
    let resp = ui.interact(rect, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let bg = if resp.hovered() {
        with_alpha(palette.primary_container, 230)
    } else {
        Color32::from_black_alpha(158)
    };
    let fg = if resp.hovered() {
        palette.on_primary_container
    } else {
        Color32::from_rgba_unmultiplied(245, 243, 236, 240)
    };
    let border = if resp.hovered() {
        with_alpha(palette.primary, 180)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 42)
    };

    let painter = ui.painter();
    let cr = CornerRadius::same(13);
    painter.rect_filled(rect, cr, bg);
    painter.rect_stroke(rect, cr, Stroke::new(1.0, border), StrokeKind::Inside);

    let icon_rect = egui::Rect::from_center_size(
        pos2(rect.left() + 14.0, rect.center().y),
        Vec2::splat(13.0),
    );
    paint_icon(painter, icon_rect, icon, fg);

    painter.text(
        pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        semibold_font(11.5),
        fg,
    );

    resp.on_hover_text(tooltip)
}

/// Atomic single-line Material 3 tonal pill displaying audio codec & bitrate (e.g. `AAC · 131 kbps`).
/// Always reserves its full single-line width so it can never wrap letter-by-letter.
fn paint_audio_quality_badge(ui: &mut Ui, palette: &MaterialPalette, label: &str) {
    let font = semibold_font(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), palette.on_surface_variant);
    let icon_w = 14.0;
    let gap = 5.0;
    let width = (galley.size().x + icon_w + gap + 22.0).ceil();
    let height = 26.0;

    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    let cr = CornerRadius::same(13);

    painter.rect_filled(rect, cr, palette.surface_container_high);
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, with_alpha(palette.outline_variant, 140)),
        StrokeKind::Inside,
    );

    let icon_center = pos2(rect.left() + 11.0 + icon_w * 0.5, rect.center().y);
    let icon_rect = egui::Rect::from_center_size(icon_center, Vec2::splat(icon_w));
    paint_icon(painter, icon_rect, Icon::MusicNote, palette.primary);

    painter.text(
        pos2(rect.left() + 11.0 + icon_w + gap, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        palette.on_surface_variant,
    );
}
