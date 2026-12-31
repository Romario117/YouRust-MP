#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod bridge;
mod discord;
mod icons;
mod lyrics;
mod models;
mod offline;
mod taskbar;
mod theme;
mod ui;
mod ytm;

use eframe::egui;
use std::sync::Arc;
use ui::YtmApp;

fn main() -> eframe::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .enable_all()
        .thread_name("ytm-async-worker")
        .build()
        .expect("No se pudo iniciar el entorno Tokio");

    let rt_handle = runtime.handle().clone();

    let startup_cfg = models::AppPersistence::load();
    let start_mode = startup_cfg.startup_player_mode;
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("YouRust MP")
        .with_inner_size(start_mode.default_size())
        .with_min_inner_size(start_mode.min_size())
        .with_icon(Arc::new(generate_app_icon()));

    if start_mode != models::PlayerViewMode::Classic {
        viewport = viewport
            .with_max_inner_size(start_mode.default_size())
            .with_resizable(false)
            .with_maximize_button(false);
        if startup_cfg.compact_always_on_top {
            viewport = viewport.with_always_on_top();
        }
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window: start_mode == models::PlayerViewMode::Classic,
        ..Default::default()
    };

    let res = eframe::run_native(
        "YouRust MP",
        options,
        Box::new(move |cc| Ok(Box::new(YtmApp::new(cc, rt_handle)))),
    );

    drop(runtime);
    res
}

/// Procedurally renders a crisp 64×64 Material Design app icon (crimson-rose rounded disc + white play triangle).
fn generate_app_icon() -> egui::IconData {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let cx = 31.5f32;
    let cy = 31.5f32;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;
            let dx = fx - cx;
            let dy = fy - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * size + x) * 4) as usize;

            if dist <= 30.0 {
                // Smooth edge antialiasing
                let alpha = ((30.0 - dist).clamp(0.0, 1.0) * 255.0) as u8;
                // Vibrant YouTube Music crimson gradient
                let grad = ((fx + fy) / 128.0).clamp(0.0, 1.0);
                let mut r = (242.0 - grad * 38.0) as u8;
                let mut g = (38.0 + grad * 16.0) as u8;
                let mut b = (72.0 + grad * 34.0) as u8;

                // Subtle white vinyl ring
                if (dist - 19.5).abs() < 1.35 {
                    r = 255;
                    g = 235;
                    b = 240;
                }

                // Centered crisp white Play triangle
                let px = fx - 26.5;
                let py = (fy - cy).abs();
                if px >= 0.0 && px <= 16.5 && py <= (16.5 - px) * 0.62 {
                    r = 255;
                    g = 255;
                    b = 255;
                }

                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = alpha;
            }
        }
    }

    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}
