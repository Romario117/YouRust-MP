use crate::icons::{Icon, paint_icon};
use crate::models::{EQ_BAND_COUNT, EQ_LABELS, EqPreset, EqualizerSettings};
use crate::theme::{MaterialPalette, with_alpha};
use crate::ui::widgets::{m3_chip, m3_icon_button, regular_font, semibold_font};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Key, Layout, Margin, Pos2, Rect,
    RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

/// Material Design 3 floating 10-band Graphic Equalizer modal dialog.
/// Returns `true` if `eq` changed during this frame (so the caller syncs DSP & saves persistence).
pub fn render_equalizer_dialog(
    ctx: &egui::Context,
    palette: &MaterialPalette,
    open: &mut bool,
    eq: &mut EqualizerSettings,
) -> bool {
    if !*open {
        return false;
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        *open = false;
        return false;
    }

    let mut changed = false;
    let screen = ctx.content_rect();

    // Dimmed modal scrim
    egui::Area::new(egui::Id::new("ytm_eq_scrim"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(150));
            if resp.clicked() {
                *open = false;
            }
        });

    let dlg_w = (screen.width() - 48.0).clamp(520.0, 690.0);
    let dlg_h = (screen.height() - 56.0).clamp(420.0, 540.0);
    let dlg_pos = pos2(
        screen.center().x - dlg_w * 0.5,
        screen.center().y - dlg_h * 0.5,
    );

    egui::Area::new(egui::Id::new("ytm_eq_dialog"))
        .order(egui::Order::Tooltip)
        .fixed_pos(dlg_pos)
        .show(ctx, |ui| {
            Frame::new()
                .fill(palette.surface_container_high)
                .corner_radius(CornerRadius::same(26))
                .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 190)))
                .shadow(egui::Shadow {
                    offset: [0, 14],
                    blur: 32,
                    spread: 2,
                    color: Color32::from_black_alpha(150),
                })
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    let inner_w = dlg_w - 44.0;
                    ui.set_width(inner_w);
                    ui.set_max_height(dlg_h - 44.0);
                    ui.spacing_mut().item_spacing.y = 10.0;

                    // 1. HEADER: Icon + Title + Enable Toggle + Close
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        paint_icon(
                            ui.painter(),
                            ir,
                            Icon::Equalizer,
                            if eq.enabled {
                                palette.primary
                            } else {
                                palette.on_surface_variant
                            },
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Ecualizador de 10 bandas")
                                .font(semibold_font(18.5))
                                .color(palette.on_surface),
                        );

                        ui.add_space(8.0);
                        Frame::new()
                            .fill(if eq.enabled {
                                palette.primary_container
                            } else {
                                palette.surface_container
                            })
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(9, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(if eq.enabled {
                                        eq.preset.label()
                                    } else {
                                        "Bypass"
                                    })
                                    .font(semibold_font(11.0))
                                    .color(if eq.enabled {
                                        palette.on_primary_container
                                    } else {
                                        palette.on_surface_variant
                                    }),
                                );
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if m3_icon_button(ui, palette, Icon::Close, 32.0, false, false, "Cerrar (Esc)")
                                .clicked()
                            {
                                *open = false;
                            }
                            ui.add_space(6.0);
                            if m3_chip(
                                ui,
                                palette,
                                if eq.enabled { "Activado" } else { "Desactivado" },
                                eq.enabled,
                                Some(Icon::Check),
                            )
                            .clicked()
                            {
                                eq.enabled = !eq.enabled;
                                changed = true;
                            }
                        });
                    });

                    // 2. PRESETS BAR
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for preset in EqPreset::SELECTABLE {
                            let sel = eq.preset == preset;
                            if m3_chip(ui, palette, preset.label(), sel, None).clicked() {
                                eq.apply_preset(preset);
                                eq.enabled = true;
                                changed = true;
                            }
                        }
                        if m3_chip(ui, palette, "Restablecer", false, Some(Icon::Refresh)).clicked()
                        {
                            eq.reset_flat();
                            changed = true;
                        }
                    });

                    // 3. LIVE FREQUENCY-RESPONSE CURVE CANVAS
                    paint_eq_curve_preview(ui, palette, eq, inner_w, 82.0);

                    // 4. 10 VERTICAL BAND SLIDERS (drag, wheel ±0.5 dB, double-click -> 0 dB)
                    Frame::new()
                        .fill(palette.surface_container_low)
                        .corner_radius(CornerRadius::same(18))
                        .stroke(Stroke::new(1.0, with_alpha(palette.outline_variant, 115)))
                        .inner_margin(Margin::symmetric(12, 12))
                        .show(ui, |ui| {
                            let band_area_w = (inner_w - 24.0).max(400.0);
                            let col_w = (band_area_w / EQ_BAND_COUNT as f32).floor().max(38.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                for i in 0..EQ_BAND_COUNT {
                                    let band_changed = paint_vertical_eq_fader(
                                        ui,
                                        palette,
                                        i,
                                        EQ_LABELS[i],
                                        &mut eq.bands_db[i],
                                        eq.enabled,
                                        col_w,
                                        178.0,
                                    );
                                    if band_changed {
                                        eq.preset = EqPreset::Custom;
                                        if !eq.enabled {
                                            eq.enabled = true;
                                        }
                                        changed = true;
                                    }
                                }
                            });
                        });

                    // 5. FOOTER: PREAMP SLIDER + AUTO ANTI-CLIPPING PROTECTION
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Preamp")
                                .font(semibold_font(12.5))
                                .color(palette.on_surface),
                        );

                        if paint_preamp_slider(ui, palette, &mut eq.preamp_db, eq.enabled, 175.0) {
                            changed = true;
                        }

                        let sign = if eq.preamp_db > 0.05 { "+" } else { "" };
                        ui.label(
                            RichText::new(format!("{sign}{:.1} dB", eq.preamp_db))
                                .font(regular_font(12.0))
                                .color(palette.on_surface_variant),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if m3_chip(
                                ui,
                                palette,
                                if eq.auto_preamp {
                                    "Anti-clipping: Activo"
                                } else {
                                    "Anti-clipping: Manual"
                                },
                                eq.auto_preamp,
                                Some(Icon::Check),
                            )
                            .on_hover_text(
                                "Compensa automáticamente el volumen al subir bandas para evitar distorsión.",
                            )
                            .clicked()
                            {
                                eq.auto_preamp = !eq.auto_preamp;
                                changed = true;
                            }
                        });
                    });

                    ui.label(
                        RichText::new(
                            "Consejo: haz doble clic en cualquier banda (o usa la rueda del ratón) para ajustarla con precisión · Atajo: Ctrl+E",
                        )
                        .font(regular_font(11.0))
                        .color(palette.on_surface_variant),
                    );
                });
        });

    changed
}

/// Renders a smooth Catmull-Rom frequency-response curve preview across the 10 EQ bands.
fn paint_eq_curve_preview(
    ui: &mut Ui,
    palette: &MaterialPalette,
    eq: &EqualizerSettings,
    width: f32,
    height: f32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    let cr = CornerRadius::same(16);

    painter.rect_filled(rect, cr, palette.surface_container_lowest);
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, with_alpha(palette.outline_variant, 110)),
        StrokeKind::Inside,
    );

    let pad_x = 34.0;
    let pad_y = 12.0;
    let plot = Rect::from_min_max(
        pos2(rect.left() + pad_x, rect.top() + pad_y),
        pos2(rect.right() - 16.0, rect.bottom() - pad_y),
    );
    let mid_y = plot.center().y;
    let half_h = plot.height() * 0.5;

    // Reference grid lines (+12, 0, -12 dB)
    for (label, y, alpha) in [
        ("+12", plot.top(), 45),
        ("0 dB", mid_y, 110),
        ("-12", plot.bottom(), 45),
    ] {
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, with_alpha(palette.outline_variant, alpha)),
        );
        painter.text(
            pos2(rect.left() + 6.0, y),
            Align2::LEFT_CENTER,
            label,
            regular_font(9.5),
            with_alpha(palette.on_surface_variant, 170),
        );
    }

    // Compute 10 control points
    let mut knots = [Pos2::ZERO; EQ_BAND_COUNT];
    for (i, slot) in knots.iter_mut().enumerate() {
        let t = i as f32 / (EQ_BAND_COUNT - 1) as f32;
        let x = plot.left() + t * plot.width();
        let db = if eq.enabled {
            eq.bands_db[i].clamp(-12.0, 12.0)
        } else {
            0.0
        };
        let y = mid_y - (db / 12.0) * half_h;
        *slot = pos2(x, y);
    }

    // Smoothly interpolate curve with Catmull-Rom subdivision
    let mut curve_pts: Vec<Pos2> = Vec::with_capacity((EQ_BAND_COUNT - 1) * 10 + 1);
    for seg in 0..(EQ_BAND_COUNT - 1) {
        let p0 = knots[seg.saturating_sub(1)];
        let p1 = knots[seg];
        let p2 = knots[seg + 1];
        let p3 = knots[(seg + 2).min(EQ_BAND_COUNT - 1)];
        let steps = 10;
        for st in 0..steps {
            let t = st as f32 / steps as f32;
            let pt = catmull_rom(p0, p1, p2, p3, t);
            curve_pts.push(pos2(pt.x, pt.y.clamp(plot.top() - 2.0, plot.bottom() + 2.0)));
        }
    }
    curve_pts.push(knots[EQ_BAND_COUNT - 1]);

    let accent = if eq.enabled {
        palette.primary
    } else {
        palette.on_surface_variant
    };

    // Subtle translucent area ribbon between curve and 0 dB centerline
    if eq.enabled && curve_pts.len() >= 2 {
        let fill_c = with_alpha(accent, 34);
        for w in curve_pts.windows(2) {
            let a = w[0];
            let b = w[1];
            let poly = vec![a, b, pos2(b.x, mid_y), pos2(a.x, mid_y)];
            painter.add(Shape::convex_polygon(poly, fill_c, Stroke::NONE));
        }
    }

    // Main curve stroke + soft glow
    if eq.enabled {
        painter.add(Shape::line(
            curve_pts.clone(),
            Stroke::new(5.0, with_alpha(accent, 42)),
        ));
    }
    painter.add(Shape::line(curve_pts, Stroke::new(2.2, accent)));

    // Control nodes
    for p in knots {
        painter.circle_filled(p, 3.2, accent);
    }
}

fn catmull_rom(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let t2 = t * t;
    let t3 = t2 * t;
    let interp = |v0: f32, v1: f32, v2: f32, v3: f32| -> f32 {
        0.5 * ((2.0 * v1)
            + (-v0 + v2) * t
            + (2.0 * v0 - 5.0 * v1 + 4.0 * v2 - v3) * t2
            + (-v0 + 3.0 * v1 - 3.0 * v2 + v3) * t3)
    };
    pos2(
        interp(p0.x, p1.x, p2.x, p3.x),
        interp(p0.y, p1.y, p2.y, p3.y),
    )
}

/// Tactile Material Design 3 vertical EQ slider (`-12 dB .. +12 dB`).
#[allow(clippy::too_many_arguments)]
fn paint_vertical_eq_fader(
    ui: &mut Ui,
    palette: &MaterialPalette,
    idx: usize,
    freq_label: &str,
    gain_db: &mut f32,
    enabled: bool,
    width: f32,
    height: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let _ = idx;
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let track_top = rect.top() + 24.0;
    let track_bot = rect.bottom() - 24.0;
    let track_h = (track_bot - track_top).max(40.0);
    let cx = rect.center().x;
    let mid_y = (track_top + track_bot) * 0.5;

    let mut changed = false;

    if resp.double_clicked() {
        *gain_db = 0.0;
        changed = true;
    } else if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let norm = ((track_bot - pos.y) / track_h).clamp(0.0, 1.0);
            let raw_db = -12.0 + norm * 24.0;
            // Snap cleanly to 0.5 dB steps (and magnetic snap to 0.0 dB near center)
            let snapped = if raw_db.abs() < 0.35 {
                0.0
            } else {
                (raw_db * 2.0).round() * 0.5
            };
            if (snapped - *gain_db).abs() > 0.01 {
                *gain_db = snapped.clamp(-12.0, 12.0);
                changed = true;
            }
        }
    } else if resp.hovered() {
        let dy = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if dy.abs() > 0.5 {
            let step = if dy > 0.0 { 0.5 } else { -0.5 };
            let next = ((*gain_db + step) * 2.0).round() * 0.5;
            let clamped = next.clamp(-12.0, 12.0);
            if (clamped - *gain_db).abs() > 0.01 {
                *gain_db = clamped;
                changed = true;
            }
        }
    }

    let painter = ui.painter();
    let accent = if enabled {
        palette.primary
    } else {
        palette.on_surface_variant
    };

    // dB readout at top
    let db_txt = if *gain_db > 0.05 {
        format!("+{:.1}", *gain_db)
    } else if *gain_db < -0.05 {
        format!("{:.1}", *gain_db)
    } else {
        "0.0".to_string()
    };
    painter.text(
        pos2(cx, rect.top() + 10.0),
        Align2::CENTER_CENTER,
        db_txt,
        if gain_db.abs() > 0.05 && enabled {
            semibold_font(10.5)
        } else {
            regular_font(10.5)
        },
        if gain_db.abs() > 0.05 && enabled {
            accent
        } else {
            palette.on_surface_variant
        },
    );

    // Center 0 dB tick mark
    painter.line_segment(
        [pos2(cx - 8.0, mid_y), pos2(cx + 8.0, mid_y)],
        Stroke::new(1.0, with_alpha(palette.outline_variant, 150)),
    );

    // Inactive background track
    let track_w = 5.0;
    let bg_track = Rect::from_min_max(
        pos2(cx - track_w * 0.5, track_top),
        pos2(cx + track_w * 0.5, track_bot),
    );
    painter.rect_filled(bg_track, CornerRadius::same(3), palette.surface_container_highest);

    // Knob Y position
    let norm = ((*gain_db + 12.0) / 24.0).clamp(0.0, 1.0);
    let knob_y = track_bot - norm * track_h;

    // Active tonal bar growing from 0 dB center towards knob
    let fill_top = knob_y.min(mid_y);
    let fill_bot = knob_y.max(mid_y);
    if (fill_bot - fill_top) > 1.0 {
        let act_track = Rect::from_min_max(
            pos2(cx - track_w * 0.5, fill_top),
            pos2(cx + track_w * 0.5, fill_bot),
        );
        painter.rect_filled(
            act_track,
            CornerRadius::same(3),
            if enabled {
                accent
            } else {
                with_alpha(accent, 110)
            },
        );
    }

    // Material 3 Thumb
    let radius = if resp.hovered() || resp.dragged() {
        8.0
    } else {
        6.5
    };
    if resp.hovered() || resp.dragged() {
        painter.circle_filled(pos2(cx, knob_y), radius + 4.5, with_alpha(accent, 42));
    }
    painter.circle_filled(pos2(cx, knob_y), radius, accent);
    painter.circle_filled(pos2(cx, knob_y), radius * 0.36, palette.on_primary);

    // Frequency label at bottom
    painter.text(
        pos2(cx, rect.bottom() - 10.0),
        Align2::CENTER_CENTER,
        freq_label,
        semibold_font(11.0),
        palette.on_surface_variant,
    );

    changed
}

/// Compact horizontal Material 3 Preamp slider (`-12 dB .. +12 dB`, double-click resets to 0 dB).
fn paint_preamp_slider(
    ui: &mut Ui,
    palette: &MaterialPalette,
    preamp_db: &mut f32,
    enabled: bool,
    width: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let left = rect.left() + 8.0;
    let right = rect.right() - 8.0;
    let track_w = (right - left).max(40.0);
    let cy = rect.center().y;
    let mid_x = (left + right) * 0.5;

    let mut changed = false;
    if resp.double_clicked() {
        *preamp_db = 0.0;
        changed = true;
    } else if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let norm = ((pos.x - left) / track_w).clamp(0.0, 1.0);
            let raw = -12.0 + norm * 24.0;
            let snapped = if raw.abs() < 0.35 {
                0.0
            } else {
                (raw * 2.0).round() * 0.5
            };
            if (snapped - *preamp_db).abs() > 0.01 {
                *preamp_db = snapped.clamp(-12.0, 12.0);
                changed = true;
            }
        }
    }

    let painter = ui.painter();
    let accent = if enabled {
        palette.primary
    } else {
        palette.on_surface_variant
    };

    // Track
    let bg = Rect::from_min_max(pos2(left, cy - 2.5), pos2(right, cy + 2.5));
    painter.rect_filled(bg, CornerRadius::same(3), palette.surface_container_highest);

    // Center 0 dB notch
    painter.line_segment(
        [pos2(mid_x, cy - 6.0), pos2(mid_x, cy + 6.0)],
        Stroke::new(1.0, with_alpha(palette.outline_variant, 160)),
    );

    let norm = ((*preamp_db + 12.0) / 24.0).clamp(0.0, 1.0);
    let knob_x = left + norm * track_w;

    let act_l = knob_x.min(mid_x);
    let act_r = knob_x.max(mid_x);
    if (act_r - act_l) > 1.0 {
        painter.rect_filled(
            Rect::from_min_max(pos2(act_l, cy - 2.5), pos2(act_r, cy + 2.5)),
            CornerRadius::same(3),
            accent,
        );
    }

    let r = if resp.hovered() || resp.dragged() {
        7.0
    } else {
        5.5
    };
    painter.circle_filled(pos2(knob_x, cy), r, accent);
    changed
}
