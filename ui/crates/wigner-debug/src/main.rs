//! Okno debug asystenta Wigner: cały stan na jednym ekranie + podgląd chmury na GPU.
//!
//!   wigner-debug                       # łączy się z 127.0.0.1:47800
//!   wigner-debug --addr 127.0.0.1:9000
//!   wigner-debug --demo                # udawany asystent, bez Pythona

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod demo;
#[cfg(windows)]
mod recordings;
mod widgets;
#[path = "../../wigner-widget/src/tts_picker.rs"]
mod tts_picker;

use eframe::egui;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let mut addr = std::env::var("WIGNER_ADDR").unwrap_or_else(|_| wigner_proto::DEFAULT_ADDR.to_owned());
    let mut demo = false;
    let mut shot: Option<app::Screenshot> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--addr" => addr = args.next().expect("--addr wymaga wartości"),
            "--demo" => demo = true,
            // zrzut okna do PNG po N sekundach i wyjście — do testów bez patrzenia
            "--screenshot" => {
                let path = args.next().expect("--screenshot wymaga ścieżki").into();
                shot = Some(app::Screenshot { path, after_s: 4.0, requested: false });
            }
            "--screenshot-after" => {
                let s: f32 = args.next().and_then(|v| v.parse().ok()).expect("--screenshot-after wymaga liczby");
                if let Some(sh) = &mut shot {
                    sh.after_s = s;
                }
            }
            "-h" | "--help" => {
                println!("wigner-debug [--addr HOST:PORT] [--demo] [--screenshot PLIK.png [--screenshot-after S]]");
                return Ok(());
            }
            other => eprintln!("nieznany argument: {other}"),
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Wigner · debug")
            .with_icon(app_icon())
            .with_inner_size([1500.0, 950.0])
            .with_min_inner_size([900.0, 600.0]),
        renderer: eframe::Renderer::Wgpu,
        // CloudRenderer tworzy kompozyt pod 1 próbkę i bez depth — musi się zgadzać
        multisampling: 0,
        depth_buffer: 0,
        ..Default::default()
    };
    eframe::run_native("wigner-debug", options, Box::new(move |cc| Ok(Box::new(app::DebugApp::new(cc, addr, demo, shot)))))
}

/// Ikona okien (pasek zadań, Alt+Tab): ta sama „Mgławica”, którą build.rs wszywa w exe.
pub fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/wigner.png")).unwrap_or_default()
}
