#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bg_remove;
mod canvas;
mod dialogs;
mod document;
mod icons;
mod image_ops;

use app::PapaShopApp;
use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let initial_files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect();

    let viewport = egui::ViewportBuilder::default()
        .with_title("PapaShop — Editor simple de fotos")
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([860.0, 580.0])
        .with_drag_and_drop(true)
        .with_icon(build_app_icon());

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "PapaShop",
        options,
        Box::new(|cc| {
            // Force Windows 11 native title bar / window frame to Dark Mode even on Light Mode OS
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
            Ok(Box::new(PapaShopApp::new(cc, initial_files)))
        }),
    )
}

/// Generates a crisp 64x64 RGBA window/taskbar icon matching the embedded Windows .ico.
fn build_app_icon() -> egui::IconData {
    let size = 64usize;
    let s = size as f32;
    let mut rgba = vec![0u8; size * size * 4];

    let rounded_box_sdf = |px: f32, py: f32, hx: f32, hy: f32, r: f32| -> f32 {
        let qx = px.abs() - hx + r;
        let qy = py.abs() - hy + r;
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
    };

    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / s;
            let v = (y as f32 + 0.5) / s;
            let cx = u - 0.5;
            let cy = v - 0.5;
            let idx = (y * size + x) * 4;

            if rounded_box_sdf(cx, cy, 0.45, 0.45, 0.16) > 0.0 {
                continue;
            }
            if rounded_box_sdf(cx, cy, 0.375, 0.375, 0.10) > 0.0 {
                let shade = (246.0 - v * 16.0) as u8;
                rgba[idx..idx + 4].copy_from_slice(&[shade, shade, shade.saturating_add(4), 255]);
                continue;
            }

            let t = ((v - 0.12) / 0.76).clamp(0.0, 1.0);
            let mut r = 30.0 + t * 52.0;
            let mut g = 104.0 + t * 78.0;
            let mut b = 205.0 + t * 40.0;

            let sdx = u - 0.68;
            let sdy = v - 0.31;
            let sun_dist = (sdx * sdx + sdy * sdy).sqrt();
            if sun_dist < 0.115 {
                r = 255.0;
                g = 214.0;
                b = 64.0;
            } else if sun_dist < 0.21 {
                let glow = (1.0 - (sun_dist - 0.115) / 0.095).powi(2) * 0.45;
                r = r * (1.0 - glow) + 255.0 * glow;
                g = g * (1.0 - glow) + 230.0 * glow;
                b = b * (1.0 - glow) + 120.0 * glow;
            }

            if v >= 0.56 + (u - 0.68).abs() * 0.85 {
                r = 36.0;
                g = 148.0;
                b = 112.0;
            }
            if v >= 0.48 + (u - 0.36).abs() * 0.92 {
                let mt = ((v - 0.48) / 0.40).clamp(0.0, 1.0);
                r = 34.0 + mt * 12.0;
                g = 176.0 - mt * 44.0;
                b = 96.0 - mt * 20.0;
            }

            rgba[idx..idx + 4].copy_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
    }

    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
