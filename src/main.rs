#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod collector;
mod model;
mod settings;
mod sys;
mod ui;
mod win;

use eframe::egui;

fn icon() -> egui::IconData {
    const N: u32 = 64;
    let mut rgba = vec![0u8; (N * N * 4) as usize];
    let pulse = |x: f32| -> f32 {
        match x {
            x if x < 0.30 => 0.45,
            x if x < 0.42 => 0.45 + (x - 0.30) / 0.12 * 0.40,
            x if x < 0.56 => 0.85 - (x - 0.42) / 0.14 * 0.65,
            x if x < 0.66 => 0.20 + (x - 0.56) / 0.10 * 0.25,
            _ => 0.45,
        }
    };
    for y in 0..N {
        for x in 0..N {
            let i = ((y * N + x) * 4) as usize;
            let (fx, fy) = (x as f32 / (N - 1) as f32, 1.0 - y as f32 / (N - 1) as f32);
            let (dx, dy) = ((fx - 0.5).abs() - 0.36, (fy - 0.5).abs() - 0.36);
            let outside = dx.max(0.0).hypot(dy.max(0.0)) > 0.12;
            if outside {
                continue;
            }
            let d = (fy - pulse(fx)).abs();
            let (r, g, b) = if d < 0.05 { (0x2d, 0xd4, 0xbf) } else { (0x13, 0x1b, 0x24) };
            rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    egui::IconData { rgba, width: N, height: N }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Taskscope")
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([720.0, 460.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native("Taskscope", options, Box::new(|cc| Ok(Box::new(ui::app::App::new(cc)))))
}
