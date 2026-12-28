use egui::{Color32, CornerRadius, FontFamily, FontId, Painter, Rect, Stroke, StrokeKind, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    SkipNext,
    SkipPrevious,
    Shuffle,
    Repeat,
    RepeatOne,
    VolumeHigh,
    VolumeLow,
    VolumeMute,
    Search,
    Close,
    NowPlaying,
    Explore,
    HeartFilled,
    HeartOutline,
    Queue,
    Lyrics,
    Album,
    Radio,
    AddToQueue,
    Trash,
    Sun,
    Moon,
    Palette,
    Back,
    MusicNote,
    Refresh,
    Settings,
    Account,
    Discord,
    Playlist,
    Check,
    Folder,
    Download,
    OfflinePin,
    MiniPlayer,
    MicroWidget,
    ExpandFull,
    Pin,
    Equalizer,
}

impl Icon {
    /// Returns the official Google Material Symbols Rounded Unicode codepoint and whether
    /// to render it with the filled (`FILL=1`) or outlined (`FILL=0`) static font.
    /// Returns `None` for compact window-chrome icons rendered via crisp Material Rounded vectors.
    pub const fn glyph(self) -> Option<(char, bool)> {
        match self {
            Icon::Play => Some(('\u{e037}', true)),          // play_arrow (filled)
            Icon::Pause => Some(('\u{e034}', true)),         // pause (filled)
            Icon::SkipNext => Some(('\u{e044}', true)),      // skip_next (filled)
            Icon::SkipPrevious => Some(('\u{e045}', true)),  // skip_previous (filled)
            Icon::Shuffle => Some(('\u{e043}', false)),      // shuffle
            Icon::Repeat => Some(('\u{e040}', false)),       // repeat
            Icon::RepeatOne => Some(('\u{e041}', false)),    // repeat_one
            Icon::VolumeHigh => Some(('\u{e050}', true)),    // volume_up (filled)
            Icon::VolumeLow => Some(('\u{e04d}', true)),     // volume_down (filled)
            Icon::VolumeMute => Some(('\u{e04f}', true)),    // volume_off (filled)
            Icon::Search => Some(('\u{e8b6}', false)),       // search
            Icon::Close => Some(('\u{e5cd}', false)),        // close
            Icon::NowPlaying => Some(('\u{e1c4}', false)),   // play_circle
            Icon::Explore => Some(('\u{e87a}', false)),      // explore
            Icon::HeartFilled => Some(('\u{e87d}', true)),   // favorite (filled)
            Icon::HeartOutline => Some(('\u{e87d}', false)), // favorite (outlined)
            Icon::Queue => Some(('\u{e03d}', false)),        // queue_music
            Icon::Lyrics => Some(('\u{ec0b}', false)),       // lyrics
            Icon::Album => Some(('\u{e019}', false)),        // album
            Icon::Radio => Some(('\u{f048}', false)),        // podcasts
            Icon::AddToQueue => Some(('\u{e03b}', false)),   // playlist_add
            Icon::Trash => Some(('\u{e872}', false)),        // delete
            Icon::Sun => Some(('\u{e518}', false)),          // light_mode
            Icon::Moon => Some(('\u{e51c}', false)),         // dark_mode
            Icon::Palette => Some(('\u{e40a}', false)),      // palette
            Icon::Back => Some(('\u{e5c4}', false)),         // arrow_back
            Icon::MusicNote => Some(('\u{e405}', true)),     // music_note
            Icon::Refresh => Some(('\u{e5d5}', false)),      // refresh
            Icon::Settings => Some(('\u{e8b8}', false)),     // settings
            Icon::Account => Some(('\u{e853}', false)),      // account_circle
            Icon::Discord => Some(('\u{ea28}', true)),       // sports_esports (filled)
            Icon::Playlist => Some(('\u{e030}', false)),     // library_music
            Icon::Check => Some(('\u{e5ca}', false)),        // check
            Icon::Folder => Some(('\u{e2c8}', false)),       // folder_open
            Icon::Download => Some(('\u{f090}', false)),     // download
            Icon::OfflinePin => Some(('\u{e90a}', true)),    // offline_pin (filled)
            Icon::MiniPlayer | Icon::MicroWidget | Icon::ExpandFull | Icon::Pin | Icon::Equalizer => None,
        }
    }
}

/// Renders an official Google Material Symbols Rounded glyph (or crisp vector chrome icon)
/// centered optically inside `rect`.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let Some((ch, filled)) = icon.glyph() else {
        paint_vector_icon(painter, rect, icon, color);
        return;
    };
    let family = if filled {
        FontFamily::Name("material_rounded_filled".into())
    } else {
        FontFamily::Name("material_rounded".into())
    };

    // Material Symbols occupy ~80% of the em box; scale slightly so icons match the full 24px slot
    let scale = match icon {
        Icon::Play | Icon::Pause => 1.22,
        Icon::SkipNext | Icon::SkipPrevious => 1.18,
        _ => 1.10,
    };
    let font_size = (((rect.width().min(rect.height()) * scale).max(12.0)) / 2.0).round() * 2.0;
    let font_id = FontId::new(font_size, family);

    let mut buf = [0u8; 4];
    let text = ch.encode_utf8(&mut buf);
    let galley = painter.layout_no_wrap(text.to_string(), font_id, color);

    // Center horizontally using the 24x24 advance box (preserves Google's optical balance on play_arrow)
    // and vertically using the rendered glyph bounds (cancels asymmetric hhea ascent/descent).
    let pos = if galley.mesh_bounds.is_finite() && galley.mesh_bounds.height() > 0.0 {
        pos2(
            rect.center().x - galley.rect.center().x,
            rect.center().y - galley.mesh_bounds.center().y,
        )
    } else {
        rect.center() - galley.rect.center().to_vec2()
    };

    painter.galley(pos, galley, color);
}

/// Material Rounded vector glyphs for compact window-mode controls (zero font-atlas cost).
fn paint_vector_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height()).max(12.0);
    let c = rect.center();
    let sw = (s * 0.105).clamp(1.3, 2.2);
    let stroke = Stroke::new(sw, color);

    match icon {
        Icon::MiniPlayer => {
            // picture_in_picture_alt: outer rounded window + filled bottom-right inset card
            let outer = Rect::from_center_size(c, vec2(s * 0.88, s * 0.68));
            let r_out = (s * 0.14).round().clamp(2.0, 4.0) as u8;
            painter.rect_stroke(outer, CornerRadius::same(r_out), stroke, StrokeKind::Inside);

            let inset = Rect::from_min_max(
                pos2(outer.center().x + s * 0.02, outer.center().y - s * 0.02),
                pos2(outer.right() - s * 0.13, outer.bottom() - s * 0.13),
            );
            painter.rect_filled(inset, CornerRadius::same(2), color);
        }
        Icon::MicroWidget => {
            // Compact horizontal widget pill with miniature artwork square + two track bars
            let outer = Rect::from_center_size(c, vec2(s * 0.90, s * 0.56));
            let r_out = (s * 0.16).round().clamp(2.0, 5.0) as u8;
            painter.rect_stroke(outer, CornerRadius::same(r_out), stroke, StrokeKind::Inside);

            let art = Rect::from_min_size(
                pos2(outer.left() + s * 0.13, outer.center().y - s * 0.13),
                vec2(s * 0.26, s * 0.26),
            );
            painter.rect_filled(art, CornerRadius::same(2), color);

            let lx = art.right() + s * 0.10;
            let rx = outer.right() - s * 0.13;
            painter.line_segment(
                [pos2(lx, outer.center().y - s * 0.07), pos2(rx, outer.center().y - s * 0.07)],
                Stroke::new(sw * 0.95, color),
            );
            painter.line_segment(
                [pos2(lx, outer.center().y + s * 0.08), pos2(lx + (rx - lx) * 0.68, outer.center().y + s * 0.08)],
                Stroke::new(sw * 0.95, color),
            );
        }
        Icon::ExpandFull => {
            // open_in_full: two diagonal opposing corner arrows
            let d = s * 0.34;
            let tr = pos2(c.x + d, c.y - d);
            let bl = pos2(c.x - d, c.y + d);
            let arm = s * 0.25;
            // Top-right corner & shaft
            painter.line_segment([pos2(tr.x - arm, tr.y), tr], stroke);
            painter.line_segment([tr, pos2(tr.x, tr.y + arm)], stroke);
            painter.line_segment([tr, pos2(c.x + s * 0.06, c.y - s * 0.06)], stroke);
            // Bottom-left corner & shaft
            painter.line_segment([pos2(bl.x + arm, bl.y), bl], stroke);
            painter.line_segment([bl, pos2(bl.x, bl.y - arm)], stroke);
            painter.line_segment([bl, pos2(c.x - s * 0.06, c.y + s * 0.06)], stroke);
        }
        Icon::Pin => {
            // Material push_pin silhouette (upright tack: top cap, body, flange, needle)
            let top_y = c.y - s * 0.36;
            let mid_y = c.y + s * 0.06;
            let bot_y = c.y + s * 0.40;
            // Top bar
            painter.line_segment(
                [pos2(c.x - s * 0.20, top_y), pos2(c.x + s * 0.20, top_y)],
                Stroke::new(sw * 1.15, color),
            );
            // Pin body trapezoid-like fill
            let body = Rect::from_min_max(
                pos2(c.x - s * 0.14, top_y + sw * 0.3),
                pos2(c.x + s * 0.14, mid_y),
            );
            painter.rect_filled(body, CornerRadius::same(2), color);
            // Wide base flange
            painter.line_segment(
                [pos2(c.x - s * 0.28, mid_y), pos2(c.x + s * 0.28, mid_y)],
                Stroke::new(sw * 1.25, color),
            );
            // Needle
            painter.line_segment([pos2(c.x, mid_y), pos2(c.x, bot_y)], stroke);
        }
        Icon::Equalizer => {
            // Material Rounded 3-band graphic equalizer sliders
            let top_y = c.y - s * 0.36;
            let bot_y = c.y + s * 0.36;
            let r = (s * 0.11).clamp(1.8, 3.0);
            let cols = [
                (c.x - s * 0.28, c.y - s * 0.10),
                (c.x, c.y + s * 0.14),
                (c.x + s * 0.28, c.y - s * 0.18),
            ];
            for (x, knob_y) in cols {
                painter.line_segment([pos2(x, top_y), pos2(x, knob_y - r)], stroke);
                painter.line_segment([pos2(x, knob_y + r), pos2(x, bot_y)], stroke);
                painter.circle_filled(pos2(x, knob_y), r, color);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{MATERIAL_SYMBOLS_ROUNDED_FILLED, MATERIAL_SYMBOLS_ROUNDED_REGULAR};

    fn font_has_codepoint(ttf: &[u8], target: u32) -> bool {
        let u16_be = |off: usize| -> u16 { u16::from_be_bytes([ttf[off], ttf[off + 1]]) };
        let u32_be = |off: usize| -> u32 {
            u32::from_be_bytes([ttf[off], ttf[off + 1], ttf[off + 2], ttf[off + 3]])
        };

        let num_tables = u16_be(4) as usize;
        let mut cmap_off = None;
        for i in 0..num_tables {
            let off = 12 + i * 16;
            if &ttf[off..off + 4] == b"cmap" {
                cmap_off = Some(u32_be(off + 8) as usize);
                break;
            }
        }
        let cmap_off = cmap_off.expect("TTF missing cmap table");
        let num_sub = u16_be(cmap_off + 2) as usize;
        for i in 0..num_sub {
            let rec = cmap_off + 4 + i * 8;
            let sub = cmap_off + u32_be(rec + 4) as usize;
            let fmt = u16_be(sub);
            if fmt == 4 {
                let seg_count = (u16_be(sub + 6) / 2) as usize;
                let end_base = sub + 14;
                let start_base = end_base + seg_count * 2 + 2;
                for s in 0..seg_count {
                    let sc = u16_be(start_base + s * 2) as u32;
                    let ec = u16_be(end_base + s * 2) as u32;
                    if target >= sc && target <= ec && sc != 0xFFFF {
                        return true;
                    }
                }
            }
        }
        false
    }

    #[test]
    fn every_icon_exists_in_embedded_material_symbols_rounded_fonts() {
        let all_icons = [
            Icon::Play,
            Icon::Pause,
            Icon::SkipNext,
            Icon::SkipPrevious,
            Icon::Shuffle,
            Icon::Repeat,
            Icon::RepeatOne,
            Icon::VolumeHigh,
            Icon::VolumeLow,
            Icon::VolumeMute,
            Icon::Search,
            Icon::Close,
            Icon::NowPlaying,
            Icon::Explore,
            Icon::HeartFilled,
            Icon::HeartOutline,
            Icon::Queue,
            Icon::Lyrics,
            Icon::Album,
            Icon::Radio,
            Icon::AddToQueue,
            Icon::Trash,
            Icon::Sun,
            Icon::Moon,
            Icon::Palette,
            Icon::Back,
            Icon::MusicNote,
            Icon::Refresh,
            Icon::Settings,
            Icon::Account,
            Icon::Discord,
            Icon::Playlist,
            Icon::Check,
            Icon::Folder,
            Icon::Download,
            Icon::OfflinePin,
        ];

        for icon in all_icons {
            let (ch, filled) = icon.glyph().expect("Font icon should have glyph");
            let ttf = if filled {
                MATERIAL_SYMBOLS_ROUNDED_FILLED
            } else {
                MATERIAL_SYMBOLS_ROUNDED_REGULAR
            };
            assert!(
                font_has_codepoint(ttf, ch as u32),
                "Missing Material Symbols Rounded glyph for {:?} (U+{:04X}, filled={})",
                icon,
                ch as u32,
                filled
            );
        }
    }

    #[test]
    fn egui_rasterizes_all_material_symbols_rounded_glyphs() {
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            for icon in [
                Icon::Play,
                Icon::Pause,
                Icon::SkipNext,
                Icon::SkipPrevious,
                Icon::Shuffle,
                Icon::Repeat,
                Icon::RepeatOne,
                Icon::VolumeHigh,
                Icon::VolumeLow,
                Icon::VolumeMute,
                Icon::Search,
                Icon::Close,
                Icon::NowPlaying,
                Icon::Explore,
                Icon::HeartFilled,
                Icon::HeartOutline,
                Icon::Queue,
                Icon::Lyrics,
                Icon::Album,
                Icon::Radio,
                Icon::AddToQueue,
                Icon::Trash,
                Icon::Sun,
                Icon::Moon,
                Icon::Palette,
                Icon::Back,
                Icon::MusicNote,
                Icon::Refresh,
                Icon::Settings,
                Icon::Account,
                Icon::Discord,
                Icon::Playlist,
                Icon::Check,
                Icon::Folder,
                Icon::Download,
                Icon::OfflinePin,
            ] {
                let (ch, filled) = icon.glyph().expect("Font icon should have glyph");
                let family = if filled {
                    FontFamily::Name("material_rounded_filled".into())
                } else {
                    FontFamily::Name("material_rounded".into())
                };
                let mut buf = [0u8; 4];
                let text = ch.encode_utf8(&mut buf);
                let galley =
                    painter.layout_no_wrap(text.to_string(), FontId::new(24.0, family), Color32::WHITE);
                assert!(
                    galley.mesh_bounds.is_finite()
                        && galley.mesh_bounds.width() > 4.0
                        && galley.mesh_bounds.height() > 4.0,
                    "egui failed to rasterize {:?} (U+{:04X}): bounds={:?}",
                    icon,
                    ch as u32,
                    galley.mesh_bounds
                );
            }
        });
        out.textures_delta.clear();
    }
}
