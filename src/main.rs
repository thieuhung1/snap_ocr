#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod capture;
mod clipboard;
mod ocr;
mod snip_overlay;

use std::{fs, path::Path};

use egui::{FontData, FontDefinitions, FontFamily};

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Snap OCR — Copy chữ trong ảnh")
            .with_inner_size([940.0, 580.0])
            .with_min_inner_size([680.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "Snap OCR",
        options,
        Box::new(|cc| {
            configure_vietnamese_fonts(&cc.egui_ctx);
            Ok(Box::new(app::SnapOcrApp::new(cc)))
        }),
    )
}

/// Load a Windows system font with full Vietnamese diacritic support into egui.
fn configure_vietnamese_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
    ];

    for font_path in candidates {
        if let Ok(bytes) = fs::read(Path::new(font_path)) {
            let mut fonts = FontDefinitions::default();
            fonts
                .font_data
                .insert("windows_ui".to_owned(), FontData::from_owned(bytes));

            if let Some(proportional) = fonts.families.get_mut(&FontFamily::Proportional) {
                proportional.insert(0, "windows_ui".to_owned());
            }
            if let Some(monospace) = fonts.families.get_mut(&FontFamily::Monospace) {
                monospace.push("windows_ui".to_owned());
            }

            ctx.set_fonts(fonts);
            return;
        }
    }
}
