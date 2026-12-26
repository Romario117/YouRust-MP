use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Style, Visuals};
use std::sync::Arc;

/// Default YouTube Music Material You seed hue (vivid crimson-rose)
pub const DEFAULT_SEED_RGB: [f32; 3] = [0.92, 0.24, 0.34];

#[derive(Debug, Clone, Copy)]
pub struct MaterialPalette {
    pub dark: bool,
    pub surface: Color32,
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,

    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,

    pub secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,

    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,

    pub error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,

    pub ambient_glow: Color32,
}

impl MaterialPalette {
    /// Generates a cohesive Material Design 3 tonal color scheme from an RGB seed (`0.0..=1.0`).
    pub fn from_seed(seed_rgb: [f32; 3], dark: bool) -> Self {
        let (h, s, _l) = rgb_to_hsl(seed_rgb[0], seed_rgb[1], seed_rgb[2]);
        let primary_sat = s.clamp(0.48, 0.88);
        let neutral_sat = (s * 0.16).clamp(0.05, 0.14);
        let secondary_sat = (s * 0.34).clamp(0.18, 0.42);
        let glow_sat = s.clamp(0.55, 0.92);

        if dark {
            Self {
                dark: true,
                surface: hsl_color(h, neutral_sat, 0.068),
                surface_container_lowest: hsl_color(h, neutral_sat, 0.048),
                surface_container_low: hsl_color(h, neutral_sat, 0.095),
                surface_container: hsl_color(h, neutral_sat, 0.118),
                surface_container_high: hsl_color(h, neutral_sat, 0.155),
                surface_container_highest: hsl_color(h, neutral_sat, 0.205),

                primary: hsl_color(h, primary_sat.min(0.84), 0.78),
                on_primary: hsl_color(h, primary_sat, 0.16),
                primary_container: hsl_color(h, (primary_sat * 0.72).clamp(0.32, 0.65), 0.28),
                on_primary_container: hsl_color(h, primary_sat.min(0.85), 0.92),

                secondary: hsl_color(h, secondary_sat, 0.76),
                secondary_container: hsl_color(h, secondary_sat, 0.24),
                on_secondary_container: hsl_color(h, secondary_sat, 0.91),

                on_surface: hsl_color(h, 0.08, 0.92),
                on_surface_variant: hsl_color(h, 0.10, 0.70),
                outline: hsl_color(h, 0.10, 0.50),
                outline_variant: hsl_color(h, 0.11, 0.25),

                error: Color32::from_rgb(242, 184, 181),
                error_container: Color32::from_rgb(140, 29, 24),
                on_error_container: Color32::from_rgb(249, 222, 220),

                ambient_glow: hsl_color(h, glow_sat, 0.50),
            }
        } else {
            Self {
                dark: false,
                surface: hsl_color(h, neutral_sat, 0.98),
                surface_container_lowest: Color32::from_rgb(255, 255, 255),
                surface_container_low: hsl_color(h, neutral_sat, 0.955),
                surface_container: hsl_color(h, neutral_sat, 0.932),
                surface_container_high: hsl_color(h, neutral_sat, 0.902),
                surface_container_highest: hsl_color(h, neutral_sat, 0.865),

                primary: hsl_color(h, primary_sat, 0.41),
                on_primary: Color32::WHITE,
                primary_container: hsl_color(h, (primary_sat * 0.78).clamp(0.35, 0.80), 0.88),
                on_primary_container: hsl_color(h, primary_sat, 0.14),

                secondary: hsl_color(h, secondary_sat, 0.40),
                secondary_container: hsl_color(h, secondary_sat, 0.87),
                on_secondary_container: hsl_color(h, secondary_sat, 0.16),

                on_surface: hsl_color(h, 0.12, 0.11),
                on_surface_variant: hsl_color(h, 0.12, 0.34),
                outline: hsl_color(h, 0.10, 0.48),
                outline_variant: hsl_color(h, 0.12, 0.80),

                error: Color32::from_rgb(179, 38, 30),
                error_container: Color32::from_rgb(249, 222, 220),
                on_error_container: Color32::from_rgb(65, 14, 11),

                ambient_glow: hsl_color(h, glow_sat, 0.56),
            }
        }
    }

    pub fn lerp(&self, target: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            dark: target.dark,
            surface: lerp_c(self.surface, target.surface, t),
            surface_container_lowest: lerp_c(
                self.surface_container_lowest,
                target.surface_container_lowest,
                t,
            ),
            surface_container_low: lerp_c(
                self.surface_container_low,
                target.surface_container_low,
                t,
            ),
            surface_container: lerp_c(self.surface_container, target.surface_container, t),
            surface_container_high: lerp_c(
                self.surface_container_high,
                target.surface_container_high,
                t,
            ),
            surface_container_highest: lerp_c(
                self.surface_container_highest,
                target.surface_container_highest,
                t,
            ),
            primary: lerp_c(self.primary, target.primary, t),
            on_primary: lerp_c(self.on_primary, target.on_primary, t),
            primary_container: lerp_c(self.primary_container, target.primary_container, t),
            on_primary_container: lerp_c(
                self.on_primary_container,
                target.on_primary_container,
                t,
            ),
            secondary: lerp_c(self.secondary, target.secondary, t),
            secondary_container: lerp_c(self.secondary_container, target.secondary_container, t),
            on_secondary_container: lerp_c(
                self.on_secondary_container,
                target.on_secondary_container,
                t,
            ),
            on_surface: lerp_c(self.on_surface, target.on_surface, t),
            on_surface_variant: lerp_c(self.on_surface_variant, target.on_surface_variant, t),
            outline: lerp_c(self.outline, target.outline, t),
            outline_variant: lerp_c(self.outline_variant, target.outline_variant, t),
            error: lerp_c(self.error, target.error, t),
            error_container: lerp_c(self.error_container, target.error_container, t),
            on_error_container: lerp_c(self.on_error_container, target.on_error_container, t),
            ambient_glow: lerp_c(self.ambient_glow, target.ambient_glow, t),
        }
    }

    pub fn apply_to_ctx(&self, ctx: &egui::Context) {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };

        visuals.dark_mode = self.dark;
        // Disable 4x horizontal subpixel glyph copies to cut epaint FontAtlas RAM by ~4x
        // and keep Windows Segoe UI text crisp.
        visuals.text_options.subpixel_binning = false;
        visuals.panel_fill = self.surface;
        visuals.window_fill = self.surface_container_high;
        visuals.extreme_bg_color = self.surface_container_lowest;
        visuals.faint_bg_color = self.surface_container_low;
        visuals.override_text_color = Some(self.on_surface);

        visuals.selection.bg_fill = self.primary_container;
        visuals.selection.stroke = Stroke::new(1.5, self.primary);

        visuals.window_corner_radius = CornerRadius::same(20);
        visuals.window_stroke = Stroke::new(1.0, self.outline_variant);
        visuals.menu_corner_radius = CornerRadius::same(14);

        visuals.widgets.noninteractive.bg_fill = self.surface_container;
        visuals.widgets.noninteractive.weak_bg_fill = self.surface_container_low;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.outline_variant);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.on_surface_variant);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);

        visuals.widgets.inactive.bg_fill = self.surface_container_high;
        visuals.widgets.inactive.weak_bg_fill = self.surface_container;
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.on_surface);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(14);

        visuals.widgets.hovered.bg_fill = self.surface_container_highest;
        visuals.widgets.hovered.weak_bg_fill = self.surface_container_high;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.outline_variant);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, self.on_surface);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(14);

        visuals.widgets.active.bg_fill = self.primary_container;
        visuals.widgets.active.weak_bg_fill = self.primary_container;
        visuals.widgets.active.bg_stroke = Stroke::new(1.5, self.primary);
        visuals.widgets.active.fg_stroke = Stroke::new(1.5, self.on_primary_container);
        visuals.widgets.active.corner_radius = CornerRadius::same(14);

        let mut style = Style::default();
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 6.0,
            floating_width: 4.0,
            ..Default::default()
        };
        style.interaction.selectable_labels = false;

        let theme = if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        ctx.set_theme(theme);
        ctx.set_style_of(theme, style);
    }
}

/// Extracts a vibrant Material You seed color from decoded RGBA cover art pixels.
pub fn extract_seed_color(rgba: &[u8], width: usize, height: usize) -> [f32; 3] {
    if rgba.len() < width * height * 4 || width == 0 || height == 0 {
        return DEFAULT_SEED_RGB;
    }

    const BINS: usize = 24;
    let mut bin_weight = [0.0f32; BINS];
    let mut bin_rgb = [[0.0f32; 3]; BINS];

    let total_pixels = width * height;
    let stride = (total_pixels / 1200).max(1);

    for idx in (0..total_pixels).step_by(stride) {
        let base = idx * 4;
        let a = rgba[base + 3];
        if a < 180 {
            continue;
        }
        let r = rgba[base] as f32 / 255.0;
        let g = rgba[base + 1] as f32 / 255.0;
        let b = rgba[base + 2] as f32 / 255.0;

        let (h, s, l) = rgb_to_hsl(r, g, b);
        if s < 0.18 || l < 0.12 || l > 0.88 {
            continue;
        }

        // Favor rich, vivid tones over muddy darks/whites
        let lightness_bell = 1.0 - ((l - 0.50).abs() * 1.8).min(0.85);
        let weight = s * s * lightness_bell;

        let bin = ((h / 360.0) * BINS as f32).floor() as usize % BINS;
        bin_weight[bin] += weight;
        bin_rgb[bin][0] += r * weight;
        bin_rgb[bin][1] += g * weight;
        bin_rgb[bin][2] += b * weight;
    }

    let mut best_bin = None;
    let mut best_w = 0.05f32;
    for b in 0..BINS {
        if bin_weight[b] > best_w {
            best_w = bin_weight[b];
            best_bin = Some(b);
        }
    }

    match best_bin {
        Some(b) => [
            (bin_rgb[b][0] / best_w).clamp(0.0, 1.0),
            (bin_rgb[b][1] / best_w).clamp(0.0, 1.0),
            (bin_rgb[b][2] / best_w).clamp(0.0, 1.0),
        ],
        None => DEFAULT_SEED_RGB,
    }
}

/// Embedded official Google Material Symbols Rounded fonts (Outlined & Filled, opsz=24, wght=400).
pub const MATERIAL_SYMBOLS_ROUNDED_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/MaterialSymbolsRounded-Regular.ttf");
pub const MATERIAL_SYMBOLS_ROUNDED_FILLED: &[u8] =
    include_bytes!("../assets/fonts/MaterialSymbolsRounded-Filled.ttf");

/// Loads clean Windows system fonts (Segoe UI Variable / Segoe UI) plus the embedded
/// Google Material Symbols Rounded icon fonts into egui.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Prefer compact static Segoe UI (~960 KB) over variable SegUIVar (~3.4 MB) to reduce RAM.
    let candidates = [
        ("segoe_ui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("segoe_ui_var", r"C:\Windows\Fonts\SegUIVar.ttf"),
    ];

    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
            if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
                prop.insert(0, name.to_string());
            }
            break;
        }
    }

    // Add bold/semibold font family for Material headlines & active synced lyrics
    let bold_candidates = [
        ("segoe_semibold", r"C:\Windows\Fonts\seguisb.ttf"),
        ("segoe_bold", r"C:\Windows\Fonts\segoeuib.ttf"),
    ];
    for (name, path) in bold_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
            fonts.families.insert(
                FontFamily::Name("semibold".into()),
                vec![name.to_string()],
            );
            break;
        }
    }
    if !fonts.families.contains_key(&FontFamily::Name("semibold".into())) {
        let fallback = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(FontFamily::Name("semibold".into()), fallback);
    }

    // Register official Google Material Symbols Rounded (Outlined & Filled)
    fonts.font_data.insert(
        "material_rounded".to_string(),
        Arc::new(FontData::from_static(MATERIAL_SYMBOLS_ROUNDED_REGULAR)),
    );
    fonts.families.insert(
        FontFamily::Name("material_rounded".into()),
        vec!["material_rounded".to_string()],
    );

    fonts.font_data.insert(
        "material_rounded_filled".to_string(),
        Arc::new(FontData::from_static(MATERIAL_SYMBOLS_ROUNDED_FILLED)),
    );
    fonts.families.insert(
        FontFamily::Name("material_rounded_filled".into()),
        vec!["material_rounded_filled".to_string()],
    );

    ctx.set_fonts(fonts);
}

pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn lerp_c(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d.abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_color(h: f32, s: f32, l: f32) -> Color32 {
    let h = h.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);

    let (r, g, b) = if s <= 1e-6 {
        (l, l, l)
    } else {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        (
            hue_to_rgb(p, q, h + 1.0 / 3.0),
            hue_to_rgb(p, q, h),
            hue_to_rgb(p, q, h - 1.0 / 3.0),
        )
    };

    Color32::from_rgb(
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    )
}

fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}
