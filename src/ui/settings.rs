use crate::audio::AudioSnapshot;
use crate::discord::DiscordStatus;
use crate::icons::{Icon, paint_icon};
use crate::models::{AccountLibrary, EqualizerSettings, PlayerViewMode, TimelineStyle, Track};
use crate::theme::{MaterialPalette, with_alpha};
use crate::ui::widgets::{
    TimelineAudio, m3_chip, m3_pill_button, paint_timeline_preview, regular_font, semibold_font,
};
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui, Vec2,
};

pub enum SettingsAction {
    None,
    StartBrowserBridge,
    StopBrowserBridge,
    OpenExtensionFolder,
    OpenYoutubeMusicWeb,
    ConnectYoutubeCookies(String),
    ImportCookiesFile(String),
    RefreshAccountLibrary,
    LogoutYoutube,
    GoToLibrary,
    SetDiscordEnabled(bool),
    SetTimelineStyle(TimelineStyle),
    SetStartupPlayerMode(PlayerViewMode),
    PreviewPlayerMode(PlayerViewMode),
    ToggleEqualizer(bool),
    OpenEqualizer,
    SetKaraokeLyricsBeta(bool),
    OpenAboutDialog,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_view(
    ui: &mut Ui,
    palette: &MaterialPalette,
    yt_logged_in: bool,
    yt_auth_busy: bool,
    yt_auth_error: Option<&str>,
    bridge_port: Option<u16>,
    bridge_remaining_secs: u64,
    show_manual_cookie: &mut bool,
    account_library: Option<&AccountLibrary>,
    library_loading: bool,
    cookie_input: &mut String,
    cookie_file_path: &mut String,
    discord_enabled: &mut bool,
    discord_status: &DiscordStatus,
    timeline_style: TimelineStyle,
    startup_player_mode: PlayerViewMode,
    equalizer: &EqualizerSettings,
    karaoke_lyrics_beta: &mut bool,
    audio: &AudioSnapshot,
    current_track: Option<&Track>,
    is_playing: bool,
) -> SettingsAction {
    let mut action = SettingsAction::None;

    ScrollArea::vertical()
        .id_salt("settings_main_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Cuenta y Conexiones")
                        .font(semibold_font(22.0))
                        .color(palette.on_surface),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ver_label = format!("v{} · Acerca de y Licencias", env!("CARGO_PKG_VERSION"));
                    if m3_chip(ui, palette, &ver_label, false, Some(Icon::Settings)).clicked() {
                        action = SettingsAction::OpenAboutDialog;
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Conecta tu sesión de YouTube Music en 1 clic con la extensión de navegador y controla tu actividad en Discord.")
                    .font(regular_font(13.5))
                    .color(palette.on_surface_variant),
            );

            ui.add_space(18.0);

            // ============================================================
            // CARD 1: YOUTUBE MUSIC SESSION & PERSONAL LIBRARY
            // ============================================================
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 140)))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 4.0).max(280.0));

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Account, palette.primary);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Sesión de YouTube Music (Tu Biblioteca)")
                                .font(semibold_font(17.0))
                                .color(palette.on_surface),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (pill_bg, pill_fg, pill_txt) = if yt_logged_in {
                                (
                                    palette.primary_container,
                                    palette.on_primary_container,
                                    "Sesión activa",
                                )
                            } else if bridge_port.is_some() {
                                (
                                    palette.secondary_container,
                                    palette.on_secondary_container,
                                    "Esperando extensión…",
                                )
                            } else {
                                (
                                    palette.surface_container_high,
                                    palette.on_surface_variant,
                                    "Modo anónimo",
                                )
                            };
                            Frame::new()
                                .fill(pill_bg)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(pill_txt)
                                            .font(semibold_font(11.5))
                                            .color(pill_fg),
                                    );
                                });
                        });
                    });

                    ui.add_space(10.0);

                    if yt_logged_in {
                        if let Some(lib) = account_library {
                            ui.label(
                                RichText::new(format!(
                                    "Biblioteca sincronizada: {} Me gusta · {} playlists · {} álbumes · {} en historial",
                                    lib.liked_tracks.len(),
                                    lib.playlists.len(),
                                    lib.saved_albums.len(),
                                    lib.history.len()
                                ))
                                .font(regular_font(13.5))
                                .color(palette.on_surface),
                            );
                        } else if library_loading {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Sincronizando tu biblioteca de YouTube Music…")
                                        .font(regular_font(13.5))
                                        .color(palette.on_surface_variant),
                                );
                            });
                        } else {
                            ui.label(
                                RichText::new("Tu sesión de YouTube Music está guardada localmente.")
                                    .font(regular_font(13.5))
                                    .color(palette.on_surface_variant),
                            );
                        }

                        ui.add_space(14.0);
                        ui.horizontal_wrapped(|ui| {
                            if m3_pill_button(ui, palette, Some(Icon::HeartFilled), "Abrir Mi Biblioteca", true).clicked() {
                                action = SettingsAction::GoToLibrary;
                            }
                            if m3_pill_button(ui, palette, Some(Icon::Refresh), "Sincronizar ahora", false).clicked() {
                                action = SettingsAction::RefreshAccountLibrary;
                            }
                            if bridge_port.is_none() {
                                if m3_chip(ui, palette, "Renovar con extensión", false, Some(Icon::Explore)).clicked() {
                                    action = SettingsAction::StartBrowserBridge;
                                }
                            }
                            if m3_chip(ui, palette, "Carpeta extensión", false, Some(Icon::Folder)).clicked() {
                                action = SettingsAction::OpenExtensionFolder;
                            }
                            if m3_chip(ui, palette, "Cerrar sesión", false, Some(Icon::Trash)).clicked() {
                                action = SettingsAction::LogoutYoutube;
                            }
                        });

                        if let Some(port) = bridge_port {
                            ui.add_space(12.0);
                            render_bridge_waiting_banner(
                                ui,
                                palette,
                                port,
                                bridge_remaining_secs,
                                yt_auth_busy,
                                &mut action,
                            );
                        }
                    } else {
                        ui.label(
                            RichText::new(
                                "Conecta tu cuenta automáticamente desde Chrome o Edge en 1 clic sin abrir DevTools ni copiar cookies manualmente.",
                            )
                            .font(regular_font(13.2))
                            .color(palette.on_surface_variant),
                        );

                        ui.add_space(12.0);

                        // Primary automated browser extension box
                        Frame::new()
                            .fill(palette.surface_container)
                            .corner_radius(CornerRadius::same(16))
                            .stroke(Stroke::new(
                                1.0,
                                with_alpha(
                                    if bridge_port.is_some() {
                                        palette.primary
                                    } else {
                                        palette.outline_variant
                                    },
                                    160,
                                ),
                            ))
                            .inner_margin(Margin::symmetric(16, 14))
                            .show(ui, |ui| {
                                ui.set_width((ui.available_width() - 4.0).max(240.0));
                                ui.label(
                                    RichText::new("Conexión automática en 1 clic (Extensión de Chrome / Edge)")
                                        .font(semibold_font(13.5))
                                        .color(palette.on_surface),
                                );
                                ui.add_space(5.0);
                                for step in [
                                    "1. Solo la primera vez: pulsa «Abrir carpeta extensión», abre chrome://extensions o edge://extensions, activa Modo de desarrollador y elige «Cargar descomprimida».",
                                    "2. Pulsa «Conectar con extensión» abajo para activar el puente local (solo 127.0.0.1).",
                                    "3. Haz clic en el icono «YouRust MP» en tu navegador (con sesión en music.youtube.com) y pulsa «Conectar sesión en 1 clic».",
                                ] {
                                    ui.label(
                                        RichText::new(step)
                                            .font(regular_font(12.2))
                                            .color(palette.on_surface_variant),
                                    );
                                }

                                ui.add_space(12.0);

                                if let Some(port) = bridge_port {
                                    render_bridge_waiting_banner(
                                        ui,
                                        palette,
                                        port,
                                        bridge_remaining_secs,
                                        yt_auth_busy,
                                        &mut action,
                                    );
                                } else {
                                    ui.horizontal_wrapped(|ui| {
                                        if m3_pill_button(
                                            ui,
                                            palette,
                                            Some(Icon::Check),
                                            "Conectar con extensión (1 clic)",
                                            true,
                                        )
                                        .clicked()
                                        {
                                            action = SettingsAction::StartBrowserBridge;
                                        }
                                        if m3_chip(
                                            ui,
                                            palette,
                                            "Abrir carpeta extensión",
                                            false,
                                            Some(Icon::Folder),
                                        )
                                        .clicked()
                                        {
                                            action = SettingsAction::OpenExtensionFolder;
                                        }
                                        if m3_chip(
                                            ui,
                                            palette,
                                            "Abrir music.youtube.com",
                                            false,
                                            Some(Icon::Explore),
                                        )
                                        .clicked()
                                        {
                                            action = SettingsAction::OpenYoutubeMusicWeb;
                                        }
                                    });
                                }
                            });

                        ui.add_space(12.0);

                        // Collapsible manual cookie fallback
                        if m3_chip(
                            ui,
                            palette,
                            if *show_manual_cookie {
                                "Ocultar método manual (Cookie / cookies.txt)"
                            } else {
                                "Método manual (pegar Cookie o cookies.txt)"
                            },
                            *show_manual_cookie,
                            None,
                        )
                        .clicked()
                        {
                            *show_manual_cookie = !*show_manual_cookie;
                        }

                        if *show_manual_cookie {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Pegar encabezado Cookie o contenido de cookies.txt:")
                                    .font(semibold_font(12.5))
                                    .color(palette.on_surface),
                            );
                            ui.add_space(4.0);

                            Frame::new()
                                .fill(palette.surface_container_high)
                                .corner_radius(CornerRadius::same(14))
                                .stroke(Stroke::new(1.0, palette.outline_variant))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.add(
                                        TextEdit::multiline(cookie_input)
                                            .hint_text("Pega aquí Cookie: HSID=...; SSID=...; SAPISID=... o el texto completo de cookies.txt")
                                            .desired_rows(3)
                                            .desired_width(f32::INFINITY)
                                            .frame(Frame::NONE)
                                            .font(regular_font(12.0)),
                                    );
                                });

                            ui.add_space(10.0);

                            ui.horizontal(|ui| {
                                let path_w = (ui.available_width() - 185.0).max(160.0);
                                Frame::new()
                                    .fill(palette.surface_container_high)
                                    .corner_radius(CornerRadius::same(12))
                                    .stroke(Stroke::new(1.0, palette.outline_variant))
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.add(
                                            TextEdit::singleline(cookie_file_path)
                                                .hint_text(r"O escribe la ruta a tu archivo cookies.txt (ej. C:\Users\...\cookies.txt)")
                                                .desired_width(path_w - 20.0)
                                                .frame(Frame::NONE)
                                                .font(regular_font(12.5)),
                                        );
                                    });
                                if m3_chip(ui, palette, "Cargar cookies.txt", false, Some(Icon::Folder)).clicked()
                                    && !cookie_file_path.trim().is_empty()
                                {
                                    action = SettingsAction::ImportCookiesFile(cookie_file_path.trim().to_string());
                                }
                            });

                            ui.add_space(10.0);

                            ui.horizontal(|ui| {
                                if yt_auth_busy {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Validando sesión con YouTube Music…")
                                            .font(regular_font(13.0))
                                            .color(palette.on_surface_variant),
                                    );
                                } else if m3_pill_button(
                                    ui,
                                    palette,
                                    Some(Icon::Check),
                                    "Conectar manualmente",
                                    false,
                                )
                                .clicked()
                                {
                                    action = SettingsAction::ConnectYoutubeCookies(cookie_input.clone());
                                }
                            });
                        }
                    }

                    if let Some(err) = yt_auth_error {
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(palette.error_container)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(err)
                                        .font(regular_font(12.5))
                                        .color(palette.on_error_container),
                                );
                            });
                    }
                });

            ui.add_space(18.0);

            // ============================================================
            // CARD 2: DISCORD RICH PRESENCE (LISTENING ACTIVITY)
            // ============================================================
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 140)))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 4.0).max(280.0));

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Discord, palette.primary);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Actividad de Discord (Rich Presence)")
                                .font(semibold_font(17.0))
                                .color(palette.on_surface),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (pill_bg, pill_fg) = match discord_status {
                                DiscordStatus::Connected => (
                                    palette.primary_container,
                                    palette.on_primary_container,
                                ),
                                DiscordStatus::Error(_) => (
                                    palette.error_container,
                                    palette.on_error_container,
                                ),
                                _ => (
                                    palette.surface_container_high,
                                    palette.on_surface_variant,
                                ),
                            };
                            Frame::new()
                                .fill(pill_bg)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(discord_status.label())
                                            .font(semibold_font(11.5))
                                            .color(pill_fg),
                                    );
                                });
                        });
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Muestra automáticamente en tu perfil de Discord «Escuchando YouTube Music» con el título, artista, carátula HD, barra de tiempo en vivo y botón para abrir la canción.",
                        )
                        .font(regular_font(13.0))
                        .color(palette.on_surface_variant),
                    );

                    ui.add_space(12.0);

                    ui.horizontal_wrapped(|ui| {
                        if m3_chip(
                            ui,
                            palette,
                            if *discord_enabled {
                                "Actividad en Discord: Activada"
                            } else {
                                "Actividad en Discord: Desactivada"
                            },
                            *discord_enabled,
                            Some(Icon::Discord),
                        )
                        .clicked()
                        {
                            *discord_enabled = !*discord_enabled;
                            action = SettingsAction::SetDiscordEnabled(*discord_enabled);
                        }
                    });

                    if let Some(track) = current_track {
                        ui.add_space(14.0);
                        Frame::new()
                            .fill(palette.surface_container)
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Vista previa de tu estado actual en Discord:")
                                        .font(semibold_font(11.5))
                                        .color(palette.primary),
                                );
                                ui.add_space(3.0);
                                let status_line = if is_playing {
                                    format!("Escuchando YouTube Music · {} — {}", track.title, track.artist)
                                } else {
                                    format!("En pausa · {} — {}", track.title, track.artist)
                                };
                                ui.label(
                                    RichText::new(status_line)
                                        .font(regular_font(13.0))
                                        .color(palette.on_surface),
                                );
                            });
                    }
                });

            ui.add_space(18.0);

            // ============================================================
            // CARD 3: TIMELINE VISUAL EFFECT (PERSISTED)
            // ============================================================
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 140)))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    let parent_w = (ui.available_width() - 4.0).max(280.0);
                    ui.set_width(parent_w);
                    ui.set_max_width(parent_w);

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Palette, palette.primary);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Estilo de la línea de tiempo (Efecto visual)")
                                .font(semibold_font(17.0))
                                .color(palette.on_surface),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            Frame::new()
                                .fill(palette.primary_container)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(timeline_style.label())
                                            .font(semibold_font(11.5))
                                            .color(palette.on_primary_container),
                                    );
                                });
                        });
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Elige el efecto animado reactivo al audio para la barra de progreso. Tu selección se guarda automáticamente.",
                        )
                        .font(regular_font(13.0))
                        .color(palette.on_surface_variant),
                    );
                    ui.add_space(14.0);

                    let live_audio = TimelineAudio {
                        is_playing: audio.is_playing,
                        level: audio.audio_level,
                        bass: audio.audio_bass,
                        treble: audio.audio_treble,
                        bands: &audio.audio_bands,
                    };

                    let two_cols = parent_w >= 620.0;
                    let gap = 14.0;
                    let col_w = if two_cols {
                        ((parent_w - gap) * 0.5).floor()
                    } else {
                        parent_w.floor()
                    };
                    let inner_pad_x = 14i8;
                    let content_w = (col_w - (inner_pad_x as f32 * 2.0) - 2.0).max(160.0);

                    let render_style_card =
                        |ui: &mut Ui, style: TimelineStyle, act: &mut SettingsAction| {
                            let selected = timeline_style == style;
                            let bg = if selected {
                                with_alpha(palette.primary_container, 82)
                            } else {
                                palette.surface_container
                            };
                            let border = if selected {
                                Stroke::new(1.8, palette.primary)
                            } else {
                                Stroke::new(1.0, with_alpha(palette.outline_variant, 145))
                            };

                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, 108.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_min_width(col_w);
                                    ui.set_max_width(col_w);

                                    let resp = Frame::new()
                                        .fill(bg)
                                        .corner_radius(CornerRadius::same(16))
                                        .stroke(border)
                                        .inner_margin(Margin::symmetric(inner_pad_x, 12))
                                        .show(ui, |ui| {
                                            ui.set_width(content_w);
                                            ui.set_max_width(content_w);

                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(style.label())
                                                        .font(semibold_font(13.5))
                                                        .color(palette.on_surface),
                                                );
                                                if selected {
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            let (cr, _) = ui.allocate_exact_size(
                                                                Vec2::splat(16.0),
                                                                Sense::hover(),
                                                            );
                                                            paint_icon(
                                                                ui.painter(),
                                                                cr,
                                                                Icon::Check,
                                                                palette.primary,
                                                            );
                                                            ui.label(
                                                                RichText::new("Activo")
                                                                    .font(semibold_font(11.0))
                                                                    .color(palette.primary),
                                                            );
                                                        },
                                                    );
                                                }
                                            });
                                            ui.add_space(3.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(style.description())
                                                        .font(regular_font(11.8))
                                                        .color(palette.on_surface_variant),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(10.0);
                                            paint_timeline_preview(
                                                ui,
                                                palette,
                                                style,
                                                live_audio,
                                                content_w,
                                            );
                                        })
                                        .response
                                        .interact(Sense::click());

                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    if resp.clicked() && !selected {
                                        *act = SettingsAction::SetTimelineStyle(style);
                                    }
                                },
                            );
                        };

                    if two_cols {
                        for (row_idx, row) in TimelineStyle::ALL.chunks(2).enumerate() {
                            if row_idx > 0 {
                                ui.add_space(gap);
                            }
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for &style in row {
                                    render_style_card(ui, style, &mut action);
                                }
                            });
                        }
                    } else {
                        for (idx, style) in TimelineStyle::ALL.into_iter().enumerate() {
                            if idx > 0 {
                                ui.add_space(10.0);
                            }
                            render_style_card(ui, style, &mut action);
                        }
                    }
                });

            ui.add_space(18.0);

            // ============================================================
            // CARD 3B: STARTUP PLAYER MODE (CLASSIC / MINI / MICRO WIDGET)
            // ============================================================
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 140)))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    let parent_w = (ui.available_width() - 4.0).max(280.0);
                    ui.set_width(parent_w);
                    ui.set_max_width(parent_w);

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::MiniPlayer, palette.primary);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Modo de inicio del reproductor")
                                .font(semibold_font(17.0))
                                .color(palette.on_surface),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            Frame::new()
                                .fill(palette.primary_container)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(startup_player_mode.short_label())
                                            .font(semibold_font(11.5))
                                            .color(palette.on_primary_container),
                                    );
                                });
                        });
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Elige con qué interfaz prefieres que se abra YouRust MP al iniciar (por defecto: Clásico). Tu preferencia se guarda automáticamente.",
                        )
                        .font(regular_font(13.0))
                        .color(palette.on_surface_variant),
                    );
                    ui.add_space(14.0);

                    let gap = 10.0;
                    let three_cols = parent_w >= 680.0;
                    let card_w = if three_cols {
                        ((parent_w - gap * 2.0) / 3.0).floor().max(180.0)
                    } else {
                        parent_w
                    };

                    let render_mode_card =
                        |ui: &mut Ui, mode: PlayerViewMode, action: &mut SettingsAction| {
                            let selected = startup_player_mode == mode;
                            let icon = match mode {
                                PlayerViewMode::Classic => Icon::NowPlaying,
                                PlayerViewMode::Mini => Icon::MiniPlayer,
                                PlayerViewMode::Micro => Icon::MicroWidget,
                            };
                            let fill = if selected {
                                with_alpha(palette.primary_container, 130)
                            } else {
                                palette.surface_container
                            };
                            let border = if selected {
                                Stroke::new(1.5, palette.primary)
                            } else {
                                Stroke::new(1.0, with_alpha(palette.outline_variant, 150))
                            };

                            let card_h = if three_cols { 108.0 } else { 88.0 };
                            let resp = ui.allocate_ui_with_layout(
                                egui::vec2(card_w, card_h),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_min_width(card_w);
                                    ui.set_max_width(card_w);
                                    Frame::new()
                                        .fill(fill)
                                        .corner_radius(CornerRadius::same(16))
                                        .stroke(border)
                                        .inner_margin(Margin::symmetric(14, 12))
                                        .show(ui, |ui| {
                                            ui.set_min_size(egui::vec2(
                                                (card_w - 28.0).max(120.0),
                                                (card_h - 24.0).max(58.0),
                                            ));
                                            ui.horizontal(|ui| {
                                                let (ir, _) = ui.allocate_exact_size(
                                                    Vec2::splat(18.0),
                                                    Sense::hover(),
                                                );
                                                paint_icon(
                                                    ui.painter(),
                                                    ir,
                                                    icon,
                                                    if selected {
                                                        palette.primary
                                                    } else {
                                                        palette.on_surface_variant
                                                    },
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(mode.label())
                                                        .font(semibold_font(13.5))
                                                        .color(if selected {
                                                            palette.on_primary_container
                                                        } else {
                                                            palette.on_surface
                                                        }),
                                                );
                                            });
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(mode.description())
                                                    .font(regular_font(12.0))
                                                    .color(if selected {
                                                        with_alpha(
                                                            palette.on_primary_container,
                                                            210,
                                                        )
                                                    } else {
                                                        palette.on_surface_variant
                                                    }),
                                            );
                                        });
                                },
                            );
                            let click = ui.interact(
                                resp.response.rect,
                                ui.make_persistent_id(("startup_player_mode", mode.short_label())),
                                Sense::click(),
                            );
                            if click.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if click.clicked() {
                                *action = SettingsAction::SetStartupPlayerMode(mode);
                            }
                        };

                    if three_cols {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for mode in PlayerViewMode::ALL {
                                render_mode_card(ui, mode, &mut action);
                            }
                        });
                    } else {
                        for (idx, mode) in PlayerViewMode::ALL.into_iter().enumerate() {
                            if idx > 0 {
                                ui.add_space(8.0);
                            }
                            render_mode_card(ui, mode, &mut action);
                        }
                    }

                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        if m3_chip(
                            ui,
                            palette,
                            "Probar Mini reproductor ahora",
                            false,
                            Some(Icon::MiniPlayer),
                        )
                        .clicked()
                        {
                            action = SettingsAction::PreviewPlayerMode(PlayerViewMode::Mini);
                        }
                        if m3_chip(
                            ui,
                            palette,
                            "Probar Micro (Widget) ahora",
                            false,
                            Some(Icon::MicroWidget),
                        )
                        .clicked()
                        {
                            action = SettingsAction::PreviewPlayerMode(PlayerViewMode::Micro);
                        }
                    });
                });

            ui.add_space(18.0);

            // ============================================================
            // CARD 3C: 10-BAND GRAPHIC EQUALIZER
            // ============================================================
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 140)))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    let parent_w = (ui.available_width() - 4.0).max(280.0);
                    ui.set_width(parent_w);
                    ui.set_max_width(parent_w);

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Equalizer, palette.primary);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Ecualizador de audio (10 bandas)")
                                .font(semibold_font(17.0))
                                .color(palette.on_surface),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let pill_txt = if equalizer.enabled {
                                format!("Activo · {}", equalizer.preset.label())
                            } else {
                                "Desactivado".to_string()
                            };
                            Frame::new()
                                .fill(if equalizer.enabled {
                                    palette.primary_container
                                } else {
                                    palette.surface_container_high
                                })
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(pill_txt)
                                            .font(semibold_font(11.5))
                                            .color(if equalizer.enabled {
                                                palette.on_primary_container
                                            } else {
                                                palette.on_surface_variant
                                            }),
                                    );
                                });
                        });
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Procesamiento DSP en tiempo real con 10 bandas ISO (31 Hz a 16 kHz), presets musicales, preamp y protección anti-clipping. También puedes abrirlo en cualquier momento desde la barra inferior o con Ctrl+E.",
                        )
                        .font(regular_font(13.0))
                        .color(palette.on_surface_variant),
                    );
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
                        if m3_pill_button(
                            ui,
                            palette,
                            Some(Icon::Equalizer),
                            "Abrir ecualizador (Ctrl+E)",
                            true,
                        )
                        .clicked()
                        {
                            action = SettingsAction::OpenEqualizer;
                        }
                        if m3_chip(
                            ui,
                            palette,
                            if equalizer.enabled {
                                "Ecualizador: Activado"
                            } else {
                                "Ecualizador: Desactivado"
                            },
                            equalizer.enabled,
                            Some(Icon::Check),
                        )
                        .clicked()
                        {
                            action = SettingsAction::ToggleEqualizer(!equalizer.enabled);
                        }
                    });
                });

            ui.add_space(18.0);

            // ============================================================
            // CARD 4: EXPERIMENTAL / BETA FEATURES (APPLE MUSIC KARAOKE)
            // ============================================================
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 140)))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    let parent_w = (ui.available_width() - 4.0).max(280.0);
                    ui.set_width(parent_w);
                    ui.set_max_width(parent_w);

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::Lyrics, palette.primary);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Funciones experimentales")
                                .font(semibold_font(17.0))
                                .color(palette.on_surface),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            Frame::new()
                                .fill(palette.secondary_container)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("BETA")
                                            .font(semibold_font(11.0))
                                            .color(palette.on_secondary_container),
                                    );
                                });
                        });
                    });

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Animación de letras tipo Karaoke (estilo Apple Music)")
                            .font(semibold_font(14.0))
                            .color(palette.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Ilumina progresivamente cada palabra de izquierda a derecha con elevación suave, efecto de profundidad por distancia, scroll elástico y puntos animados en pausas instrumentales. (Usa ritmo estimado por sílabas con LRCLIB o marcas exactas si la letra incluye Enhanced LRC).",
                        )
                        .font(regular_font(12.8))
                        .color(palette.on_surface_variant),
                    );

                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if m3_chip(
                            ui,
                            palette,
                            if *karaoke_lyrics_beta {
                                "Letras Karaoke (Beta): Activado"
                            } else {
                                "Letras Karaoke (Beta): Desactivado"
                            },
                            *karaoke_lyrics_beta,
                            Some(Icon::Lyrics),
                        )
                        .clicked()
                        {
                            *karaoke_lyrics_beta = !*karaoke_lyrics_beta;
                            action = SettingsAction::SetKaraokeLyricsBeta(*karaoke_lyrics_beta);
                        }
                    });
                });

            ui.add_space(18.0);

            // ============================================================
            // CARD 5: ABOUT & OPEN-SOURCE LICENSES
            // ============================================================
            Frame::new()
                .fill(palette.surface_container_low)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 140)))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    let parent_w = (ui.available_width() - 4.0).max(280.0);
                    ui.set_width(parent_w);
                    ui.set_max_width(parent_w);

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(ui.painter(), ir, Icon::NowPlaying, palette.primary);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Acerca de la aplicación")
                                .font(semibold_font(17.0))
                                .color(palette.on_surface),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            Frame::new()
                                .fill(palette.surface_container_high)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                            .font(semibold_font(11.5))
                                            .color(palette.primary),
                                    );
                                });
                        });
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "YouRust MP — Reproductor de música nativo en Rust para Windows x64 con Material Design 3. Consulta la versión exacta y las licencias de código abierto utilizadas.",
                        )
                        .font(regular_font(13.0))
                        .color(palette.on_surface_variant),
                    );
                    ui.add_space(12.0);
                    if m3_pill_button(
                        ui,
                        palette,
                        Some(Icon::Check),
                        "Ver versión y licencias",
                        false,
                    )
                    .clicked()
                    {
                        action = SettingsAction::OpenAboutDialog;
                    }
                });

            ui.add_space(28.0);
        });

    action
}

struct LicenseItem {
    name: &'static str,
    version: &'static str,
    license: &'static str,
    purpose: &'static str,
    url: &'static str,
}

const LICENSES: &[LicenseItem] = &[
    LicenseItem {
        name: "eframe / egui",
        version: "0.38.1",
        license: "MIT / Apache-2.0",
        purpose: "Motor de interfaz gráfica nativa y renderizado GPU.",
        url: "https://github.com/emilk/egui",
    },
    LicenseItem {
        name: "rustypipe",
        version: "0.11.4",
        license: "GPL-3.0",
        purpose: "Cliente InnerTube de YouTube Music y biblioteca personal.",
        url: "https://codeberg.org/ThetaDev/rustypipe",
    },
    LicenseItem {
        name: "rodio",
        version: "0.23.0",
        license: "MIT / Apache-2.0",
        purpose: "Reproducción de audio nativa sobre Windows WASAPI.",
        url: "https://github.com/RustAudio/rodio",
    },
    LicenseItem {
        name: "Symphonia",
        version: "0.5.5",
        license: "MPL-2.0",
        purpose: "Decodificador nativo de AAC/MP4, MP3, Vorbis, WAV y FLAC.",
        url: "https://github.com/pdeljanov/Symphonia",
    },
    LicenseItem {
        name: "Google Material Symbols Rounded",
        version: "v392",
        license: "Apache-2.0",
        purpose: "Fuente oficial de iconos redondeados Material Design 3.",
        url: "https://fonts.google.com/icons",
    },
    LicenseItem {
        name: "reqwest",
        version: "0.12.28",
        license: "MIT / Apache-2.0",
        purpose: "Cliente HTTP/TLS nativo (Windows Schannel) y streaming por rangos.",
        url: "https://github.com/seanmonstar/reqwest",
    },
    LicenseItem {
        name: "tokio",
        version: "1.55.0",
        license: "MIT",
        purpose: "Runtime asíncrono multihilo para red, descargas y caché.",
        url: "https://github.com/tokio-rs/tokio",
    },
    LicenseItem {
        name: "image",
        version: "0.25.10",
        license: "MIT / Apache-2.0",
        purpose: "Decodificación de carátulas JPEG, PNG y WebP.",
        url: "https://github.com/image-rs/image",
    },
    LicenseItem {
        name: "serde / serde_json",
        version: "1.0.230 / 1.0.157",
        license: "MIT / Apache-2.0",
        purpose: "Serialización JSON de biblioteca, ajustes, letras y Discord IPC.",
        url: "https://github.com/serde-rs/serde",
    },
    LicenseItem {
        name: "rquickjs",
        version: "0.9.0",
        license: "MIT",
        purpose: "Motor JavaScript embebido usado internamente por rustypipe.",
        url: "https://github.com/DelSkayn/rquickjs",
    },
    LicenseItem {
        name: "directories",
        version: "6.0.0",
        license: "MIT / Apache-2.0",
        purpose: "Resolución estándar de rutas en AppData local de Windows.",
        url: "https://github.com/soc/directories-rs",
    },
    LicenseItem {
        name: "rand",
        version: "0.9.5",
        license: "MIT / Apache-2.0",
        purpose: "Reproducción aleatoria (Shuffle).",
        url: "https://github.com/rust-random/rand",
    },
    LicenseItem {
        name: "anyhow",
        version: "1.0.105",
        license: "MIT / Apache-2.0",
        purpose: "Manejo estructurado de errores en Rust.",
        url: "https://github.com/dtolnay/anyhow",
    },
    LicenseItem {
        name: "urlencoding",
        version: "2.1.3",
        license: "MIT",
        purpose: "Codificación segura de parámetros de consulta HTTP.",
        url: "https://github.com/kornelski/rust_urlencoding",
    },
    LicenseItem {
        name: "LRCLIB",
        version: "API pública",
        license: "MIT",
        purpose: "Servicio abierto de letras sincronizadas LRC.",
        url: "https://lrclib.net",
    },
];

/// Material Design 3 Modal Dialog showing application version, build details, and open-source licenses.
/// Returns `Some(url)` if the user clicks a repository link inside the dialog.
pub fn render_about_licenses_dialog(
    ctx: &egui::Context,
    palette: &MaterialPalette,
    open: &mut bool,
) -> Option<String> {
    if !*open {
        return None;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return None;
    }

    let screen = ctx.content_rect();
    let mut open_url: Option<String> = None;
    let mut should_close = false;

    // 1. Translucent modal backdrop scrim (clicking outside closes dialog)
    egui::Area::new(egui::Id::new("ytm_about_scrim"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, egui::Color32::from_black_alpha(155));
            if resp.clicked() {
                should_close = true;
            }
        });

    // 2. Centered Material Design 3 Dialog Surface
    let dialog_w = (screen.width() - 64.0).clamp(380.0, 620.0);
    let dialog_max_h = (screen.height() - 84.0).clamp(340.0, 620.0);

    egui::Area::new(egui::Id::new("ytm_about_dialog"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            Frame::new()
                .fill(palette.surface_container_high)
                .corner_radius(CornerRadius::same(28))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline, 150)))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 2,
                    color: egui::Color32::from_black_alpha(130),
                })
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_width(dialog_w - 48.0);
                    ui.set_max_height(dialog_max_h - 48.0);

                    // Header: App Title, Version & Close button
                    ui.horizontal(|ui| {
                        let (logo_r, _) =
                            ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                        ui.painter().circle_filled(logo_r.center(), 20.0, palette.primary);
                        let play_r =
                            egui::Rect::from_center_size(logo_r.center(), Vec2::splat(22.0));
                        paint_icon(ui.painter(), play_r, Icon::Play, palette.on_primary);

                        ui.add_space(10.0);

                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("YouRust MP")
                                    .font(semibold_font(18.0))
                                    .color(palette.on_surface),
                            );
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                Frame::new()
                                    .fill(palette.primary_container)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "Versión {}",
                                                env!("CARGO_PKG_VERSION")
                                            ))
                                            .font(semibold_font(11.0))
                                            .color(palette.on_primary_container),
                                        );
                                    });
                                let build_profile = if cfg!(debug_assertions) {
                                    "Debug"
                                } else {
                                    "Release"
                                };
                                Frame::new()
                                    .fill(palette.surface_container)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "Windows x64 · Rust ({build_profile})"
                                            ))
                                            .font(regular_font(11.0))
                                            .color(palette.on_surface_variant),
                                        );
                                    });
                            });
                        });

                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            if crate::ui::widgets::m3_icon_button(
                                ui,
                                palette,
                                Icon::Close,
                                34.0,
                                false,
                                false,
                                "Cerrar (Esc)",
                            )
                            .clicked()
                            {
                                should_close = true;
                            }
                        });
                    });

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(env!("CARGO_PKG_DESCRIPTION"))
                            .font(regular_font(12.8))
                            .color(palette.on_surface_variant),
                    );

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Licencias de código abierto y recursos ({})",
                                LICENSES.len()
                            ))
                            .font(semibold_font(13.5))
                            .color(palette.on_surface),
                        );
                    });
                    ui.add_space(8.0);

                    // Scrollable license cards
                    let scroll_h = (dialog_max_h - 245.0).clamp(160.0, 360.0);
                    ScrollArea::vertical()
                        .id_salt("about_licenses_scroll")
                        .max_height(scroll_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let row_w = (ui.available_width() - 10.0).max(260.0);
                            for item in LICENSES {
                                Frame::new()
                                    .fill(palette.surface_container)
                                    .corner_radius(CornerRadius::same(14))
                                    .stroke(Stroke::new(
                                        1.0,
                                        with_alpha(palette.outline_variant, 110),
                                    ))
                                    .inner_margin(Margin::symmetric(14, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(row_w - 28.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(item.name)
                                                    .font(semibold_font(13.2))
                                                    .color(palette.on_surface),
                                            );
                                            ui.label(
                                                RichText::new(item.version)
                                                    .font(regular_font(11.5))
                                                    .color(palette.on_surface_variant),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    let (bg, fg) = if item.license.contains("GPL") {
                                                        (
                                                            palette.secondary_container,
                                                            palette.on_secondary_container,
                                                        )
                                                    } else {
                                                        (
                                                            palette.surface_container_highest,
                                                            palette.primary,
                                                        )
                                                    };
                                                    Frame::new()
                                                        .fill(bg)
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(Margin::symmetric(8, 2))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(item.license)
                                                                    .font(semibold_font(10.8))
                                                                    .color(fg),
                                                            );
                                                        });
                                                },
                                            );
                                        });
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new(item.purpose)
                                                .font(regular_font(12.0))
                                                .color(palette.on_surface_variant),
                                        );
                                        ui.add_space(2.0);
                                        let link_resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(item.url)
                                                    .font(regular_font(11.2))
                                                    .color(with_alpha(palette.primary, 215)),
                                            )
                                            .sense(Sense::click()),
                                        );
                                        if link_resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if link_resp.clicked() {
                                            open_url = Some(item.url.to_string());
                                        }
                                    });
                                ui.add_space(6.0);
                            }
                        });

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(
                            "Nota: YouTube Music y Discord son marcas registradas de Google LLC y Discord Inc. Esta aplicación es un proyecto independiente sin afiliación oficial.",
                        )
                        .font(regular_font(11.0))
                        .color(with_alpha(palette.on_surface_variant, 185)),
                    );

                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if m3_pill_button(ui, palette, None, "Cerrar", true).clicked() {
                            should_close = true;
                        }
                    });
                });
        });

    if should_close {
        *open = false;
    }

    open_url
}

fn render_bridge_waiting_banner(
    ui: &mut Ui,
    palette: &MaterialPalette,
    port: u16,
    remaining_secs: u64,
    yt_auth_busy: bool,
    action: &mut SettingsAction,
) {
    let mins = remaining_secs / 60;
    let secs = remaining_secs % 60;
    Frame::new()
        .fill(with_alpha(palette.primary_container, 110))
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(1.0, with_alpha(palette.primary, 140)))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(4.0);
                let msg = if yt_auth_busy {
                    "Recibiendo y validando sesión con YouTube Music…".to_string()
                } else {
                    format!(
                        "Esperando clic en la extensión del navegador (127.0.0.1:{port} · quedan {mins}:{secs:02})"
                    )
                };
                ui.label(
                    RichText::new(msg)
                        .font(semibold_font(12.5))
                        .color(palette.on_surface),
                );
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if m3_chip(
                    ui,
                    palette,
                    "Abrir music.youtube.com",
                    false,
                    Some(Icon::Explore),
                )
                .clicked()
                {
                    *action = SettingsAction::OpenYoutubeMusicWeb;
                }
                if m3_chip(
                    ui,
                    palette,
                    "Abrir carpeta extensión",
                    false,
                    Some(Icon::Folder),
                )
                .clicked()
                {
                    *action = SettingsAction::OpenExtensionFolder;
                }
                if m3_chip(ui, palette, "Cancelar", false, Some(Icon::Close)).clicked() {
                    *action = SettingsAction::StopBrowserBridge;
                }
            });
        });
}
