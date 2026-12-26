use crate::icons::{Icon, paint_icon};
use crate::models::{
    AccountLibrary, AlbumDetail, AlbumSummary, DiscoverFeed, PlaylistDetail, PlaylistSummary,
    SearchFilter, Track,
};
use crate::offline::{OfflineStatus, format_bytes};
use crate::theme::{MaterialPalette, with_alpha};
use crate::ui::widgets::{
    TrackRowAction, album_card, m3_chip, m3_icon_button, m3_pill_button, paint_cover_art,
    playlist_card, regular_font, semibold_font, track_row,
};
use egui::{
    Align, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit,
    TextureHandle, Ui, Vec2, vec2,
};
use std::collections::HashMap;

pub const MOOD_QUERIES: &[(&str, &str)] = &[
    ("Éxitos Globales", "Top Global Hits 2026"),
    ("Pop Latino", "Éxitos Pop Latino"),
    ("Rock Clásico", "Classic Rock Greatest Hits"),
    ("Electrónica", "Electronic Dance Music Mix"),
    ("Lo-Fi Chill", "Lofi Hip Hop Beats Study"),
    ("Indie", "Indie Rock Essentials"),
    ("Jazz & Soul", "Chill Jazz Soul Classics"),
];

pub enum ExploreAction {
    None,
    QuickSearch(String),
    ChangeFilter(SearchFilter),
    ClearSearch,
    PlayTrackFromList { tracks: Vec<Track>, index: usize },
    AddToQueue(Track),
    ToggleFavorite(Track),
    ToggleOffline(Track),
    DownloadTracks(Vec<Track>),
    OpenAlbum(String),
    CloseAlbum,
    ReloadDiscover,
}

#[allow(clippy::too_many_arguments)]
pub fn render_explore_view(
    ui: &mut Ui,
    palette: &MaterialPalette,
    active_query: &str,
    search_filter: SearchFilter,
    search_loading: bool,
    search_error: Option<&str>,
    search_tracks: &[Track],
    search_albums: &[AlbumSummary],
    discover: Option<&DiscoverFeed>,
    discover_loading: bool,
    album_detail: Option<&AlbumDetail>,
    album_loading: bool,
    current_track_id: Option<&str>,
    is_playing: bool,
    favorites_check: &dyn Fn(&str) -> bool,
    offline_check: &dyn Fn(&str) -> OfflineStatus,
    covers: &HashMap<String, TextureHandle>,
) -> ExploreAction {
    // If inspecting an Album Detail, render that cleanly with a Back button
    if album_loading {
        ui.vertical_centered(|ui| {
            ui.add_space(80.0);
            ui.spinner();
            ui.add_space(10.0);
            ui.label(
                RichText::new("Cargando álbum de YouTube Music…")
                    .font(regular_font(14.0))
                    .color(palette.on_surface_variant),
            );
        });
        return ExploreAction::None;
    }

    if let Some(detail) = album_detail {
        return render_album_detail(
            ui,
            palette,
            detail,
            current_track_id,
            is_playing,
            favorites_check,
            offline_check,
            covers,
        );
    }

    let mut action = ExploreAction::None;

    ScrollArea::vertical()
        .id_salt("explore_main_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Mood / Genre quick chips
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (label, query) in MOOD_QUERIES {
                    let selected = active_query.eq_ignore_ascii_case(query);
                    if m3_chip(ui, palette, label, selected, None).clicked() {
                        action = ExploreAction::QuickSearch((*query).to_string());
                    }
                }
            });

            ui.add_space(16.0);

            if !active_query.is_empty() {
                // Search Results header + Filter chips
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Resultados para «{active_query}»"))
                            .font(semibold_font(19.0))
                            .color(palette.on_surface),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if m3_chip(ui, palette, "Limpiar", false, Some(Icon::Close)).clicked() {
                            action = ExploreAction::ClearSearch;
                        }
                    });
                });
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    for filter in [SearchFilter::Songs, SearchFilter::Videos, SearchFilter::Albums] {
                        if m3_chip(ui, palette, filter.label(), search_filter == filter, None).clicked() {
                            action = ExploreAction::ChangeFilter(filter);
                        }
                    }
                });
                ui.add_space(14.0);

                if search_loading {
                    ui.vertical_centered(|ui| {
                        ui.add_space(48.0);
                        ui.spinner();
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Buscando en YouTube Music…")
                                .font(regular_font(14.0))
                                .color(palette.on_surface_variant),
                        );
                    });
                } else if let Some(err) = search_error {
                    render_error_box(ui, palette, err);
                } else if search_filter == SearchFilter::Albums {
                    if search_albums.is_empty() {
                        ui.label(
                            RichText::new("No se encontraron álbumes para esa búsqueda.")
                                .color(palette.on_surface_variant),
                        );
                    } else if let Some(id) = render_album_grid(ui, palette, search_albums, covers) {
                        action = ExploreAction::OpenAlbum(id);
                    }
                } else if search_tracks.is_empty() {
                    ui.label(
                        RichText::new("No se encontraron canciones para esa búsqueda.")
                            .color(palette.on_surface_variant),
                    );
                } else {
                    for (idx, track) in search_tracks.iter().enumerate() {
                        let is_curr = current_track_id == Some(track.id.as_str());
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
                            is_curr && is_playing,
                            is_fav,
                            off_st,
                            false,
                            None,
                        ) {
                            TrackRowAction::Play => {
                                action = ExploreAction::PlayTrackFromList {
                                    tracks: search_tracks.to_vec(),
                                    index: idx,
                                };
                            }
                            TrackRowAction::AddToQueue => {
                                action = ExploreAction::AddToQueue(track.clone());
                            }
                            TrackRowAction::ToggleFavorite => {
                                action = ExploreAction::ToggleFavorite(track.clone());
                            }
                            TrackRowAction::ToggleOffline => {
                                action = ExploreAction::ToggleOffline(track.clone());
                            }
                            _ => {}
                        }
                        ui.add_space(3.0);
                    }
                }
            } else {
                // Discover / Trending Home Feed
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Explorar en YouTube Music")
                            .font(semibold_font(21.0))
                            .color(palette.on_surface),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if m3_icon_button(ui, palette, Icon::Refresh, 34.0, false, false, "Actualizar novedades")
                            .clicked()
                        {
                            action = ExploreAction::ReloadDiscover;
                        }
                    });
                });
                ui.add_space(12.0);

                if discover_loading && discover.is_none() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(60.0);
                        ui.spinner();
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Cargando recomendaciones de YouTube Music…")
                                .font(regular_font(14.0))
                                .color(palette.on_surface_variant),
                        );
                    });
                } else if let Some(feed) = discover {
                    if !feed.albums.is_empty() {
                        ui.label(
                            RichText::new("Nuevos lanzamientos y álbumes")
                                .font(semibold_font(16.0))
                                .color(palette.on_surface),
                        );
                        ui.add_space(10.0);
                        if let Some(id) = render_album_grid(ui, palette, &feed.albums, covers) {
                            action = ExploreAction::OpenAlbum(id);
                        }
                        ui.add_space(22.0);
                    }

                    if !feed.tracks.is_empty() {
                        ui.label(
                            RichText::new("Tendencias y novedades musicales")
                                .font(semibold_font(16.0))
                                .color(palette.on_surface),
                        );
                        ui.add_space(10.0);
                        for (idx, track) in feed.tracks.iter().enumerate() {
                            let is_curr = current_track_id == Some(track.id.as_str());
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
                                is_curr && is_playing,
                                is_fav,
                                off_st,
                                false,
                                Some(idx + 1),
                            ) {
                                TrackRowAction::Play => {
                                    action = ExploreAction::PlayTrackFromList {
                                        tracks: feed.tracks.clone(),
                                        index: idx,
                                    };
                                }
                                TrackRowAction::AddToQueue => {
                                    action = ExploreAction::AddToQueue(track.clone());
                                }
                                TrackRowAction::ToggleFavorite => {
                                    action = ExploreAction::ToggleFavorite(track.clone());
                                }
                                TrackRowAction::ToggleOffline => {
                                    action = ExploreAction::ToggleOffline(track.clone());
                                }
                                _ => {}
                            }
                            ui.add_space(3.0);
                        }
                    }
                } else {
                    render_error_box(
                        ui,
                        palette,
                        "No se pudieron cargar las novedades. Verifica tu conexión o usa la barra de búsqueda.",
                    );
                }
            }

            ui.add_space(28.0);
        });

    action
}

fn render_album_grid(
    ui: &mut Ui,
    palette: &MaterialPalette,
    albums: &[AlbumSummary],
    covers: &HashMap<String, TextureHandle>,
) -> Option<String> {
    let mut clicked_id = None;
    let avail_w = ui.available_width().max(200.0);
    let gap = 12.0;
    let cols = ((avail_w + gap) / 172.0).floor().clamp(2.0, 6.0) as usize;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(135.0, 210.0);

    for row in albums.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for album in row {
                let cover = covers.get(&album.cover_url);
                if album_card(ui, palette, album, cover, card_w).clicked() {
                    clicked_id = Some(album.id.clone());
                }
            }
        });
        ui.add_space(gap);
    }

    clicked_id
}

#[allow(clippy::too_many_arguments)]
fn render_album_detail(
    ui: &mut Ui,
    palette: &MaterialPalette,
    detail: &AlbumDetail,
    current_track_id: Option<&str>,
    is_playing: bool,
    favorites_check: &dyn Fn(&str) -> bool,
    offline_check: &dyn Fn(&str) -> OfflineStatus,
    covers: &HashMap<String, TextureHandle>,
) -> ExploreAction {
    let mut action = ExploreAction::None;

    ScrollArea::vertical()
        .id_salt("album_detail_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if m3_chip(ui, palette, "Volver", false, Some(Icon::Back)).clicked() {
                action = ExploreAction::CloseAlbum;
            }
            ui.add_space(14.0);

            // Album hero card
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (art_r, _) = ui.allocate_exact_size(Vec2::splat(146.0), Sense::hover());
                        paint_cover_art(
                            ui,
                            art_r,
                            covers.get(&detail.summary.cover_url),
                            palette,
                            16,
                            true,
                        );
                        ui.add_space(18.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("ÁLBUM")
                                    .font(semibold_font(11.0))
                                    .color(palette.primary),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&detail.summary.title)
                                    .font(semibold_font(22.0))
                                    .color(palette.on_surface),
                            );
                            ui.add_space(4.0);
                            let meta = match detail.summary.year {
                                Some(y) => format!(
                                    "{} · {} · {} canciones",
                                    detail.summary.artist,
                                    y,
                                    detail.tracks.len()
                                ),
                                None => format!(
                                    "{} · {} canciones",
                                    detail.summary.artist,
                                    detail.tracks.len()
                                ),
                            };
                            ui.label(
                                RichText::new(meta)
                                    .font(regular_font(13.5))
                                    .color(palette.on_surface_variant),
                            );
                            ui.add_space(16.0);
                            ui.horizontal_wrapped(|ui| {
                                if !detail.tracks.is_empty()
                                    && m3_pill_button(
                                        ui,
                                        palette,
                                        Some(Icon::Play),
                                        "Reproducir álbum",
                                        true,
                                    )
                                    .clicked()
                                {
                                    action = ExploreAction::PlayTrackFromList {
                                        tracks: detail.tracks.clone(),
                                        index: 0,
                                    };
                                }
                                if !detail.tracks.is_empty()
                                    && m3_pill_button(
                                        ui,
                                        palette,
                                        Some(Icon::Download),
                                        "Descargar álbum offline",
                                        false,
                                    )
                                    .clicked()
                                {
                                    action = ExploreAction::DownloadTracks(detail.tracks.clone());
                                }
                            });
                        });
                    });
                });

            ui.add_space(16.0);

            for (idx, track) in detail.tracks.iter().enumerate() {
                let is_curr = current_track_id == Some(track.id.as_str());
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
                    is_curr && is_playing,
                    is_fav,
                    off_st,
                    false,
                    Some(idx + 1),
                ) {
                    TrackRowAction::Play => {
                        action = ExploreAction::PlayTrackFromList {
                            tracks: detail.tracks.clone(),
                            index: idx,
                        };
                    }
                    TrackRowAction::AddToQueue => {
                        action = ExploreAction::AddToQueue(track.clone());
                    }
                    TrackRowAction::ToggleFavorite => {
                        action = ExploreAction::ToggleFavorite(track.clone());
                    }
                    TrackRowAction::ToggleOffline => {
                        action = ExploreAction::ToggleOffline(track.clone());
                    }
                    _ => {}
                }
                ui.add_space(3.0);
            }
            ui.add_space(28.0);
        });

    action
}

pub enum LibraryAction {
    None,
    PlayTrackFromList { tracks: Vec<Track>, index: usize, shuffle: bool },
    AddToQueue(Track),
    ToggleFavorite(Track),
    ToggleOffline(Track),
    DownloadTracks(Vec<Track>),
    CancelDownloads,
    OpenOfflineFolder,
    OpenPlaylist(String),
    RetryPlaylist,
    ClosePlaylist,
    OpenAlbum(String),
    RefreshAccountLibrary,
    GoToSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryTab {
    YtLiked,
    YtPlaylists,
    YtAlbums,
    YtHistory,
    Offline,
    Favorites,
    Recent,
}

#[allow(clippy::too_many_arguments)]
pub fn render_library_view(
    ui: &mut Ui,
    palette: &MaterialPalette,
    tab: &mut LibraryTab,
    yt_logged_in: bool,
    account_library: Option<&AccountLibrary>,
    library_loading: bool,
    playlist_detail: Option<&PlaylistDetail>,
    playlist_loading: bool,
    playlist_error: Option<&str>,
    library_filter: &mut String,
    playlist_filter: &mut String,
    offline_tracks: &[Track],
    offline_total_bytes: u64,
    active_downloads_summary: Option<&str>,
    favorites: &[Track],
    recent: &[Track],
    current_track_id: Option<&str>,
    is_playing: bool,
    favorites_check: &dyn Fn(&str) -> bool,
    offline_check: &dyn Fn(&str) -> OfflineStatus,
    covers: &HashMap<String, TextureHandle>,
    needed_covers: &mut Vec<String>,
) -> LibraryAction {
    if playlist_loading && playlist_detail.is_none() {
        ui.vertical_centered(|ui| {
            ui.add_space(80.0);
            ui.spinner();
            ui.add_space(10.0);
            ui.label(
                RichText::new("Cargando playlist de YouTube Music…")
                    .font(regular_font(14.0))
                    .color(palette.on_surface_variant),
            );
        });
        return LibraryAction::None;
    }

    if let Some(err) = playlist_error {
        if playlist_detail.is_none() {
            let mut err_act = LibraryAction::None;
            if m3_chip(ui, palette, "Volver a Mi Biblioteca", false, Some(Icon::Back)).clicked() {
                err_act = LibraryAction::ClosePlaylist;
            }
            ui.add_space(18.0);
            render_error_box(ui, palette, err);
            ui.add_space(14.0);
            if m3_pill_button(ui, palette, Some(Icon::Refresh), "Reintentar", true).clicked() {
                err_act = LibraryAction::RetryPlaylist;
            }
            return err_act;
        }
    }

    if let Some(detail) = playlist_detail {
        return render_playlist_detail(
            ui,
            palette,
            detail,
            playlist_loading,
            playlist_filter,
            active_downloads_summary,
            current_track_id,
            is_playing,
            favorites_check,
            offline_check,
            covers,
            needed_covers,
        );
    }

    let mut action = LibraryAction::None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Mi Biblioteca")
                .font(semibold_font(21.0))
                .color(palette.on_surface),
        );
        if yt_logged_in && library_loading {
            ui.add_space(8.0);
            ui.spinner();
            ui.label(
                RichText::new("Cargando más canciones…")
                    .font(regular_font(12.5))
                    .color(palette.primary),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if yt_logged_in {
                if m3_icon_button(
                    ui,
                    palette,
                    Icon::Refresh,
                    34.0,
                    false,
                    false,
                    "Actualizar biblioteca de YouTube Music",
                )
                .clicked()
                {
                    action = LibraryAction::RefreshAccountLibrary;
                }
            } else if m3_chip(
                ui,
                palette,
                "Conectar cuenta de YouTube",
                true,
                Some(Icon::Account),
            )
            .clicked()
            {
                action = LibraryAction::GoToSettings;
            }
        });
    });

    ui.add_space(10.0);

    // Sub-navigation chips
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if yt_logged_in {
            let liked_n = account_library.map(|l| l.liked_tracks.len()).unwrap_or(0);
            let pl_n = account_library.map(|l| l.playlists.len()).unwrap_or(0);
            let alb_n = account_library.map(|l| l.saved_albums.len()).unwrap_or(0);
            let hist_n = account_library.map(|l| l.history.len()).unwrap_or(0);

            if m3_chip(
                ui,
                palette,
                &format!("YT Me gusta ({liked_n})"),
                *tab == LibraryTab::YtLiked,
                Some(Icon::HeartFilled),
            )
            .clicked()
            {
                *tab = LibraryTab::YtLiked;
            }
            if m3_chip(
                ui,
                palette,
                &format!("Playlists ({pl_n})"),
                *tab == LibraryTab::YtPlaylists,
                Some(Icon::Playlist),
            )
            .clicked()
            {
                *tab = LibraryTab::YtPlaylists;
            }
            if m3_chip(
                ui,
                palette,
                &format!("Álbumes ({alb_n})"),
                *tab == LibraryTab::YtAlbums,
                Some(Icon::Album),
            )
            .clicked()
            {
                *tab = LibraryTab::YtAlbums;
            }
            if m3_chip(
                ui,
                palette,
                &format!("Historial YT ({hist_n})"),
                *tab == LibraryTab::YtHistory,
                Some(Icon::NowPlaying),
            )
            .clicked()
            {
                *tab = LibraryTab::YtHistory;
            }
        }

        if m3_chip(
            ui,
            palette,
            &format!("Offline ({})", offline_tracks.len()),
            *tab == LibraryTab::Offline,
            Some(Icon::OfflinePin),
        )
        .clicked()
        {
            *tab = LibraryTab::Offline;
        }
        if m3_chip(
            ui,
            palette,
            &format!("Locales ({})", favorites.len()),
            *tab == LibraryTab::Favorites,
            Some(Icon::HeartOutline),
        )
        .clicked()
        {
            *tab = LibraryTab::Favorites;
        }
        if m3_chip(
            ui,
            palette,
            &format!("Recientes ({})", recent.len()),
            *tab == LibraryTab::Recent,
            Some(Icon::Queue),
        )
        .clicked()
        {
            *tab = LibraryTab::Recent;
        }
    });

    if let Some(dl_summary) = active_downloads_summary {
        ui.add_space(10.0);
        if render_active_downloads_banner(ui, palette, dl_summary) {
            action = LibraryAction::CancelDownloads;
        }
    }

    ui.add_space(12.0);

    // If user is on a YouTube tab while not logged in, fall back cleanly
    if !yt_logged_in
        && matches!(
            *tab,
            LibraryTab::YtLiked
                | LibraryTab::YtPlaylists
                | LibraryTab::YtAlbums
                | LibraryTab::YtHistory
        )
    {
        *tab = LibraryTab::Favorites;
    }

    // Loading state for authenticated cloud library tabs
    let is_yt_tab = matches!(
        *tab,
        LibraryTab::YtLiked
            | LibraryTab::YtPlaylists
            | LibraryTab::YtAlbums
            | LibraryTab::YtHistory
    );
    if is_yt_tab && library_loading && account_library.is_none() {
        ui.vertical_centered(|ui| {
            ui.add_space(64.0);
            ui.spinner();
            ui.add_space(10.0);
            ui.label(
                RichText::new("Cargando tu biblioteca de YouTube Music…")
                    .font(regular_font(14.0))
                    .color(palette.on_surface_variant),
            );
        });
        return action;
    }

    match *tab {
        LibraryTab::YtPlaylists => {
            let playlists = account_library
                .map(|l| l.playlists.as_slice())
                .unwrap_or(&[]);
            if playlists.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(56.0);
                    ui.label(
                        RichText::new("No se encontraron playlists guardadas en tu cuenta de YouTube Music.")
                            .font(regular_font(14.0))
                            .color(palette.on_surface_variant),
                    );
                });
            } else {
                ScrollArea::vertical()
                    .id_salt("library_playlists_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(pid) = render_playlist_grid(ui, palette, playlists, covers) {
                            action = LibraryAction::OpenPlaylist(pid);
                        }
                        ui.add_space(28.0);
                    });
            }
            return action;
        }
        LibraryTab::YtAlbums => {
            let albums = account_library
                .map(|l| l.saved_albums.as_slice())
                .unwrap_or(&[]);
            if albums.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(56.0);
                    ui.label(
                        RichText::new("No se encontraron álbumes guardados en tu biblioteca de YouTube Music.")
                            .font(regular_font(14.0))
                            .color(palette.on_surface_variant),
                    );
                });
            } else {
                ScrollArea::vertical()
                    .id_salt("library_albums_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(aid) = render_album_grid(ui, palette, albums, covers) {
                            action = LibraryAction::OpenAlbum(aid);
                        }
                        ui.add_space(28.0);
                    });
            }
            return action;
        }
        _ => {}
    }

    let list: &[Track] = match *tab {
        LibraryTab::YtLiked => account_library
            .map(|l| l.liked_tracks.as_slice())
            .unwrap_or(&[]),
        LibraryTab::YtHistory => account_library
            .map(|l| l.history.as_slice())
            .unwrap_or(&[]),
        LibraryTab::Offline => offline_tracks,
        LibraryTab::Favorites => favorites,
        LibraryTab::Recent => recent,
        _ => &[],
    };

    if list.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(56.0);
            let msg = match *tab {
                LibraryTab::YtLiked => "No se encontraron canciones con Me gusta en tu cuenta.",
                LibraryTab::YtHistory => "Tu historial de YouTube Music está vacío.",
                LibraryTab::Offline => {
                    "Aún no tienes canciones guardadas sin conexión. Pulsa el icono de descarga en cualquier canción, álbum o playlist para escucharlas sin internet."
                }
                LibraryTab::Favorites => {
                    "Aún no tienes favoritos locales. Toca el corazón en cualquier canción o conecta tu cuenta de YouTube Music."
                }
                LibraryTab::Recent => "Aquí aparecerán las canciones que reproduzcas recientemente.",
                _ => "",
            };
            ui.label(
                RichText::new(msg)
                    .font(regular_font(14.0))
                    .color(palette.on_surface_variant),
            );
        });
        return action;
    }

    // Action bar + instant in-list filter bar (handles 1,000+ songs effortlessly)
    ui.horizontal_wrapped(|ui| {
        if m3_pill_button(ui, palette, Some(Icon::Play), "Reproducir todo", true).clicked() {
            action = LibraryAction::PlayTrackFromList {
                tracks: list.to_vec(),
                index: 0,
                shuffle: false,
            };
        }
        if m3_pill_button(ui, palette, Some(Icon::Shuffle), "Aleatorio", false).clicked() {
            action = LibraryAction::PlayTrackFromList {
                tracks: list.to_vec(),
                index: 0,
                shuffle: true,
            };
        }

        if *tab == LibraryTab::Offline {
            if m3_chip(
                ui,
                palette,
                &format!("Carpeta ({})", format_bytes(offline_total_bytes)),
                false,
                Some(Icon::Folder),
            )
            .clicked()
            {
                action = LibraryAction::OpenOfflineFolder;
            }
        } else if *tab == LibraryTab::Favorites && list.len() <= 80 {
            if m3_chip(
                ui,
                palette,
                "Descargar todo offline",
                false,
                Some(Icon::Download),
            )
            .clicked()
            {
                action = LibraryAction::DownloadTracks(list.to_vec());
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            render_inline_filter_box(ui, palette, library_filter, "Filtrar canciones o artistas…");
        });
    });

    ui.add_space(10.0);

    let needle = library_filter.trim().to_lowercase();
    let filtered_indices: Vec<usize> = if needle.is_empty() {
        (0..list.len()).collect()
    } else {
        list.iter()
            .enumerate()
            .filter(|(_, t)| track_matches_filter(t, &needle))
            .map(|(i, _)| i)
            .collect()
    };

    if filtered_indices.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(44.0);
            ui.label(
                RichText::new(format!("No hay canciones que coincidan con «{}».", library_filter.trim()))
                    .font(regular_font(14.0))
                    .color(palette.on_surface_variant),
            );
        });
        return action;
    }

    // Virtualized 60 FPS scrolling for 1,000+ tracks with on-demand lazy cover prefetching
    let row_h = 62.0;
    ScrollArea::vertical()
        .id_salt(("library_scroll", *tab))
        .auto_shrink([false, false])
        .show_rows(ui, row_h, filtered_indices.len(), |ui, row_range| {
            ui.spacing_mut().item_spacing.y = 3.0;

            let prefetch_end = (row_range.end + 6).min(filtered_indices.len());
            for vis_pos in row_range.start..prefetch_end {
                let track = &list[filtered_indices[vis_pos]];
                if !covers.contains_key(&track.cover_url_thumb) {
                    needed_covers.push(track.cover_url_thumb.clone());
                }
            }

            for vis_pos in row_range {
                let orig_idx = filtered_indices[vis_pos];
                let track = &list[orig_idx];
                let is_curr = current_track_id == Some(track.id.as_str());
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
                    is_curr && is_playing,
                    is_fav,
                    off_st,
                    false,
                    Some(orig_idx + 1),
                ) {
                    TrackRowAction::Play => {
                        if needle.is_empty() {
                            action = LibraryAction::PlayTrackFromList {
                                tracks: list.to_vec(),
                                index: orig_idx,
                                shuffle: false,
                            };
                        } else {
                            let filtered_tracks: Vec<Track> =
                                filtered_indices.iter().map(|&i| list[i].clone()).collect();
                            action = LibraryAction::PlayTrackFromList {
                                tracks: filtered_tracks,
                                index: vis_pos,
                                shuffle: false,
                            };
                        }
                    }
                    TrackRowAction::AddToQueue => {
                        action = LibraryAction::AddToQueue(track.clone());
                    }
                    TrackRowAction::ToggleFavorite => {
                        action = LibraryAction::ToggleFavorite(track.clone());
                    }
                    TrackRowAction::ToggleOffline => {
                        action = LibraryAction::ToggleOffline(track.clone());
                    }
                    _ => {}
                }
            }
        });

    action
}

fn render_playlist_grid(
    ui: &mut Ui,
    palette: &MaterialPalette,
    playlists: &[PlaylistSummary],
    covers: &HashMap<String, TextureHandle>,
) -> Option<String> {
    let mut clicked_id = None;
    let avail_w = ui.available_width().max(200.0);
    let gap = 12.0;
    let cols = ((avail_w + gap) / 172.0).floor().clamp(2.0, 6.0) as usize;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(135.0, 210.0);

    for row in playlists.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for pl in row {
                let cover = covers.get(&pl.cover_url);
                if playlist_card(ui, palette, pl, cover, card_w).clicked() {
                    clicked_id = Some(pl.id.clone());
                }
            }
        });
        ui.add_space(gap);
    }

    clicked_id
}

#[allow(clippy::too_many_arguments)]
fn render_playlist_detail(
    ui: &mut Ui,
    palette: &MaterialPalette,
    detail: &PlaylistDetail,
    still_loading: bool,
    playlist_filter: &mut String,
    active_downloads_summary: Option<&str>,
    current_track_id: Option<&str>,
    is_playing: bool,
    favorites_check: &dyn Fn(&str) -> bool,
    offline_check: &dyn Fn(&str) -> OfflineStatus,
    covers: &HashMap<String, TextureHandle>,
    needed_covers: &mut Vec<String>,
) -> LibraryAction {
    let mut action = LibraryAction::None;

    ui.horizontal(|ui| {
        if m3_chip(ui, palette, "Volver a Mi Biblioteca", false, Some(Icon::Back)).clicked() {
            action = LibraryAction::ClosePlaylist;
        }
        if still_loading {
            ui.add_space(8.0);
            ui.spinner();
            ui.label(
                RichText::new(format!("Cargando más pistas… ({})", detail.tracks.len()))
                    .font(regular_font(12.5))
                    .color(palette.primary),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            render_inline_filter_box(ui, palette, playlist_filter, "Filtrar en esta playlist…");
        });
    });
    ui.add_space(12.0);

    // Compact header card above virtualized track list
    Frame::new()
        .fill(palette.surface_container_low)
        .corner_radius(CornerRadius::same(22))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (art_r, _) = ui.allocate_exact_size(Vec2::splat(112.0), Sense::hover());
                paint_cover_art(
                    ui,
                    art_r,
                    covers.get(&detail.summary.cover_url),
                    palette,
                    14,
                    true,
                );
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("PLAYLIST DE YOUTUBE MUSIC")
                            .font(semibold_font(10.5))
                            .color(palette.primary),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&detail.summary.title)
                            .font(semibold_font(20.0))
                            .color(palette.on_surface),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!(
                            "{} · {} canciones",
                            detail.summary.author,
                            detail.tracks.len()
                        ))
                        .font(regular_font(13.0))
                        .color(palette.on_surface_variant),
                    );
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if !detail.tracks.is_empty()
                            && m3_pill_button(
                                ui,
                                palette,
                                Some(Icon::Play),
                                "Reproducir playlist",
                                true,
                            )
                            .clicked()
                        {
                            action = LibraryAction::PlayTrackFromList {
                                tracks: detail.tracks.clone(),
                                index: 0,
                                shuffle: false,
                            };
                        }
                        if !detail.tracks.is_empty()
                            && m3_pill_button(
                                ui,
                                palette,
                                Some(Icon::Shuffle),
                                "Aleatorio",
                                false,
                            )
                            .clicked()
                        {
                            action = LibraryAction::PlayTrackFromList {
                                tracks: detail.tracks.clone(),
                                index: 0,
                                shuffle: true,
                            };
                        }
                        if !detail.tracks.is_empty()
                            && m3_pill_button(
                                ui,
                                palette,
                                Some(Icon::Download),
                                "Descargar offline",
                                false,
                            )
                            .clicked()
                        {
                            action = LibraryAction::DownloadTracks(detail.tracks.clone());
                        }
                    });
                });
            });
        });

    if let Some(dl_summary) = active_downloads_summary {
        ui.add_space(10.0);
        if render_active_downloads_banner(ui, palette, dl_summary) {
            action = LibraryAction::CancelDownloads;
        }
    }

    ui.add_space(12.0);

    let needle = playlist_filter.trim().to_lowercase();
    let filtered_indices: Vec<usize> = if needle.is_empty() {
        (0..detail.tracks.len()).collect()
    } else {
        detail
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| track_matches_filter(t, &needle))
            .map(|(i, _)| i)
            .collect()
    };

    let row_h = 62.0;
    ScrollArea::vertical()
        .id_salt("playlist_detail_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, filtered_indices.len(), |ui, row_range| {
            ui.spacing_mut().item_spacing.y = 3.0;

            let prefetch_end = (row_range.end + 6).min(filtered_indices.len());
            for vis_pos in row_range.start..prefetch_end {
                let track = &detail.tracks[filtered_indices[vis_pos]];
                if !covers.contains_key(&track.cover_url_thumb) {
                    needed_covers.push(track.cover_url_thumb.clone());
                }
            }

            for vis_pos in row_range {
                let orig_idx = filtered_indices[vis_pos];
                let track = &detail.tracks[orig_idx];
                let is_curr = current_track_id == Some(track.id.as_str());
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
                    is_curr && is_playing,
                    is_fav,
                    off_st,
                    false,
                    Some(orig_idx + 1),
                ) {
                    TrackRowAction::Play => {
                        if needle.is_empty() {
                            action = LibraryAction::PlayTrackFromList {
                                tracks: detail.tracks.clone(),
                                index: orig_idx,
                                shuffle: false,
                            };
                        } else {
                            let filtered_tracks: Vec<Track> = filtered_indices
                                .iter()
                                .map(|&i| detail.tracks[i].clone())
                                .collect();
                            action = LibraryAction::PlayTrackFromList {
                                tracks: filtered_tracks,
                                index: vis_pos,
                                shuffle: false,
                            };
                        }
                    }
                    TrackRowAction::AddToQueue => {
                        action = LibraryAction::AddToQueue(track.clone());
                    }
                    TrackRowAction::ToggleFavorite => {
                        action = LibraryAction::ToggleFavorite(track.clone());
                    }
                    TrackRowAction::ToggleOffline => {
                        action = LibraryAction::ToggleOffline(track.clone());
                    }
                    _ => {}
                }
            }
        });

    action
}

fn render_inline_filter_box(
    ui: &mut Ui,
    palette: &MaterialPalette,
    query: &mut String,
    hint: &str,
) {
    let box_w = ui.available_width().clamp(160.0, 270.0);
    Frame::new()
        .fill(palette.surface_container_high)
        .corner_radius(CornerRadius::same(18))
        .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 130)))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(box_w - 20.0);
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_icon(ui.painter(), ir, Icon::Search, palette.on_surface_variant);
                let input_w = (ui.available_width() - 24.0).max(80.0);
                ui.add(
                    TextEdit::singleline(query)
                        .hint_text(RichText::new(hint).color(palette.on_surface_variant))
                        .font(regular_font(12.5))
                        .frame(Frame::NONE)
                        .desired_width(input_w),
                );
                if !query.is_empty()
                    && m3_icon_button(ui, palette, Icon::Close, 22.0, false, false, "Limpiar filtro")
                        .clicked()
                {
                    query.clear();
                }
            });
        });
}

fn track_matches_filter(track: &Track, needle_lower: &str) -> bool {
    track.title.to_lowercase().contains(needle_lower)
        || track.artist.to_lowercase().contains(needle_lower)
        || track
            .album
            .as_deref()
            .is_some_and(|a| a.to_lowercase().contains(needle_lower))
}

pub enum QueuePageAction {
    None,
    PlayIndex(usize),
    RemoveIndex(usize),
    ToggleFavorite(Track),
    ToggleOffline(Track),
    GenerateRadio,
    ClearQueue,
}

#[allow(clippy::too_many_arguments)]
pub fn render_queue_page(
    ui: &mut Ui,
    palette: &MaterialPalette,
    queue: &[Track],
    queue_index: Option<usize>,
    is_playing: bool,
    has_current: bool,
    favorites_check: &dyn Fn(&str) -> bool,
    offline_check: &dyn Fn(&str) -> OfflineStatus,
    covers: &HashMap<String, TextureHandle>,
    needed_covers: &mut Vec<String>,
) -> QueuePageAction {
    let mut action = QueuePageAction::None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Cola de reproducción ({})", queue.len()))
                .font(semibold_font(21.0))
                .color(palette.on_surface),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !queue.is_empty()
                && m3_pill_button(ui, palette, Some(Icon::Trash), "Limpiar", false).clicked()
            {
                action = QueuePageAction::ClearQueue;
            }
            if has_current
                && m3_pill_button(ui, palette, Some(Icon::Radio), "Generar Radio Mix", true).clicked()
            {
                action = QueuePageAction::GenerateRadio;
            }
        });
    });

    ui.add_space(12.0);

    if queue.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(64.0);
            ui.label(
                RichText::new("La cola está vacía. Reproduce una canción o busca música para comenzar.")
                    .font(regular_font(14.0))
                    .color(palette.on_surface_variant),
            );
        });
        return action;
    }

    let row_h = 62.0;
    ScrollArea::vertical()
        .id_salt("full_queue_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, queue.len(), |ui, row_range| {
            ui.spacing_mut().item_spacing.y = 3.0;

            let prefetch_end = (row_range.end + 6).min(queue.len());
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
                    is_curr && is_playing,
                    is_fav,
                    off_st,
                    true,
                    Some(idx + 1),
                ) {
                    TrackRowAction::Play => action = QueuePageAction::PlayIndex(idx),
                    TrackRowAction::RemoveFromQueue => action = QueuePageAction::RemoveIndex(idx),
                    TrackRowAction::ToggleFavorite => {
                        action = QueuePageAction::ToggleFavorite(track.clone())
                    }
                    TrackRowAction::ToggleOffline => {
                        action = QueuePageAction::ToggleOffline(track.clone())
                    }
                    _ => {}
                }
            }
        });

    action
}

fn render_active_downloads_banner(
    ui: &mut Ui,
    palette: &MaterialPalette,
    summary: &str,
) -> bool {
    let mut cancelled = false;
    Frame::new()
        .fill(with_alpha(palette.primary_container, 110))
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(1.0, with_alpha(palette.primary, 130)))
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                ui.label(
                    RichText::new(summary)
                        .font(semibold_font(12.5))
                        .color(palette.on_surface),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if m3_chip(ui, palette, "Cancelar descargas", false, Some(Icon::Close))
                        .clicked()
                    {
                        cancelled = true;
                    }
                });
            });
        });
    cancelled
}

fn render_error_box(ui: &mut Ui, palette: &MaterialPalette, err: &str) {
    Frame::new()
        .fill(palette.error_container)
        .corner_radius(CornerRadius::same(16))
        .stroke(Stroke::new(1.0, palette.error))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.label(
                RichText::new(err)
                    .font(regular_font(13.5))
                    .color(palette.on_error_container),
            );
        });
}
