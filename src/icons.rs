use egui::{Color32, FontFamily, FontId, Painter, Rect, pos2};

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
}

impl Icon {
    /// Returns the official Google Material Symbols Rounded Unicode codepoint and whether
    /// to render it with the filled (`FILL=1`) or outlined (`FILL=0`) static font.
    pub const fn glyph(self) -> (char, bool) {
        match self {
            Icon::Play => ('\u{e037}', true),          // play_arrow (filled)
            Icon::Pause => ('\u{e034}', true),         // pause (filled)
            Icon::SkipNext => ('\u{e044}', true),      // skip_next (filled)
            Icon::SkipPrevious => ('\u{e045}', true),  // skip_previous (filled)
            Icon::Shuffle => ('\u{e043}', false),      // shuffle
            Icon::Repeat => ('\u{e040}', false),       // repeat
            Icon::RepeatOne => ('\u{e041}', false),    // repeat_one
            Icon::VolumeHigh => ('\u{e050}', true),    // volume_up (filled)
            Icon::VolumeLow => ('\u{e04d}', true),     // volume_down (filled)
            Icon::VolumeMute => ('\u{e04f}', true),    // volume_off (filled)
            Icon::Search => ('\u{e8b6}', false),       // search
            Icon::Close => ('\u{e5cd}', false),        // close
            Icon::NowPlaying => ('\u{e1c4}', false),   // play_circle
            Icon::Explore => ('\u{e87a}', false),      // explore
            Icon::HeartFilled => ('\u{e87d}', true),   // favorite (filled)
            Icon::HeartOutline => ('\u{e87d}', false), // favorite (outlined)
            Icon::Queue => ('\u{e03d}', false),        // queue_music
            Icon::Lyrics => ('\u{ec0b}', false),       // lyrics
            Icon::Album => ('\u{e019}', false),        // album
            Icon::Radio => ('\u{f048}', false),        // podcasts
            Icon::AddToQueue => ('\u{e03b}', false),   // playlist_add
            Icon::Trash => ('\u{e872}', false),        // delete
            Icon::Sun => ('\u{e518}', false),          // light_mode
            Icon::Moon => ('\u{e51c}', false),         // dark_mode
            Icon::Palette => ('\u{e40a}', false),      // palette
            Icon::Back => ('\u{e5c4}', false),         // arrow_back
            Icon::MusicNote => ('\u{e405}', true),     // music_note
            Icon::Refresh => ('\u{e5d5}', false),      // refresh
            Icon::Settings => ('\u{e8b8}', false),     // settings
            Icon::Account => ('\u{e853}', false),      // account_circle
            Icon::Discord => ('\u{ea28}', true),       // sports_esports (filled)
            Icon::Playlist => ('\u{e030}', false),     // library_music
            Icon::Check => ('\u{e5ca}', false),        // check
            Icon::Folder => ('\u{e2c8}', false),       // folder_open
            Icon::Download => ('\u{f090}', false),     // download
            Icon::OfflinePin => ('\u{e90a}', true),    // offline_pin (filled)
        }
    }
}

/// Renders an official Google Material Symbols Rounded glyph centered optically inside `rect`.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let (ch, filled) = icon.glyph();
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
            let (ch, filled) = icon.glyph();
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
                let (ch, filled) = icon.glyph();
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
