//! Widget â€žmyĹ›lÄ…cej chmuryâ€ť prosto na pulpicie + ikonka w trayu z preferencjami.
//!
//!   wigner-widget                 # Ĺ‚Ä…czy siÄ™ z asystentem na 127.0.0.1:47800
//!   wigner-widget --prefs         # od razu otwĂłrz preferencje
//!   wigner-widget --addr H:P

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod prof;
#[cfg(feature = "prof")]
mod prof_scopes;
mod look;
mod prefs;
mod tray;
mod update;
mod zorder;

use eframe::egui;
use eframe::egui_wgpu::{self, WgpuSetup};
use wigner_cloud::wgpu;

/// Jeden widget na sesjÄ™ Windows â€” drugi by daĹ‚ drugÄ… chmurÄ™ i drugÄ… ikonkÄ™ w trayu.
/// Uchwyt mutexa ĹĽyje do koĹ„ca procesu (system go zwolni przy wyjĹ›ciu).
#[cfg(windows)]
fn already_running() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "Local\\WignerWidget\0".encode_utf16().collect();
    // SAFETY: nazwa zakoĹ„czona zerem, domyĹ›lne atrybuty bezpieczeĹ„stwa.
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !h.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
    }
}

#[cfg(not(windows))]
fn already_running() -> bool {
    false
}

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    if already_running() {
        eprintln!("Widget Wigner juĹĽ chodzi (ikonka w trayu) â€” nie odpalam drugiego.");
        return Ok(());
    }

    let mut prefs = prefs::Prefs::load();
    let mut open_prefs = false;
    let mut shot: Option<(std::path::PathBuf, f32)> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--addr" => prefs.addr = args.next().expect("--addr wymaga wartoĹ›ci"),
            "--prefs" => open_prefs = true,
            // test: zrzut wĹ‚asnego bufora (z kanaĹ‚em alfa) po N s i wyjĹ›cie
            "--screenshot" => shot = Some((args.next().expect("Ĺ›cieĹĽka").into(), 5.0)),
            "-h" | "--help" => {
                println!("wigner-widget [--addr HOST:PORT] [--prefs]");
                return Ok(());
            }
            other => eprintln!("nieznany argument: {other}"),
        }
    }

    // PrzezroczystoĹ›Ä‡ na Windows: DX12 + DirectComposition (swapchain z â€žvisualaâ€ť).
    // ZwykĹ‚y swapchain z HWND (i Vulkan) daje tylko nieprzezroczyste okno.
    let mut wgpu_options = egui_wgpu::WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
        setup.instance_descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
        setup.power_preference = wgpu::PowerPreference::HighPerformance;
    }

    #[cfg(feature = "prof")]
    prof_scopes::install();
    let size = prefs.window_size();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Wigner")
            .with_app_id("wigner-widget")
            .with_inner_size(size)
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false) // nie kradnij fokusa przy starcie
            .with_window_level(prefs.layer.level())
            // zawsze startujemy z passthrough: tylko wtedy winit robi okno WS_EX_LAYERED (bez biaĹ‚ego tĹ‚a);
            // tryb przesuwania wĹ‚Ä…cza potem WinTweaks::set_click_through
            .with_mouse_passthrough(true),
        renderer: eframe::Renderer::Wgpu,
        multisampling: 0,
        depth_buffer: 0,
        wgpu_options,
        ..Default::default()
    };
    eframe::run_native("wigner-widget", options, Box::new(move |cc| Ok(Box::new(app::WidgetApp::new(cc, prefs, open_prefs, shot)))))
}
