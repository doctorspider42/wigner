//! Instalator Wignera: „budzenie się z pyłu”. Pięć ekranów (powitanie, moduły, mikrofon,
//! instalacja, gotowe), a pasek postępu to chmura cząstek sklejająca się w kulę.
//!
//!   wigner-setup --update     # git pull + przebudowa + restart (odpala widget co 6 h)
//!   wigner-setup --shortcut   # tylko skrót „Wigner” w menu Start dla tego repo (dev: Alt+Space w PowerToys Run)
//!   wigner-setup              # repo = katalog nad exe (ui/target/release), inaczej %LOCALAPPDATA%\Wigner + git clone

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
#[path = "../../wigner-widget/src/asr_picker.rs"]
mod asr_picker;
mod dust;
mod gfx;
#[allow(dead_code)]
#[path = "../../wigner-widget/src/look.rs"]
mod look;
mod mic;
mod steps;
mod update;

use eframe::egui;

fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Wigner — instalator")
            .with_icon(app_icon())
            .with_app_id("wigner-setup")
            .with_inner_size([gfx::W, gfx::H])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_decorations(false),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    // sam skrót w menu Start dla repo, w którym leży exe (dev bez instalowania: Alt+Space → Wigner)
    if std::env::args().any(|a| a == "--shortcut") {
        attach_console();
        let root = steps::find_root().ok_or_else(|| eframe::Error::AppCreation("nie znalazłem repo Wignera nad exe".into()))?;
        match steps::start_menu_shortcut(&root) {
            Ok(lnk) => println!("skrót: {} → {}", lnk.display(), root.join("start.ps1").display()),
            Err(e) => {
                eprintln!("skrót: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // aktualizacja (odpala ją widget): git pull + przebudowa tego, co się zmieniło, restart stosu
    if std::env::args().any(|a| a == "--update") {
        attach_console();
        let root = std::env::args().skip_while(|a| a != "--root").nth(1).map(Into::into);
        let force = std::env::args().any(|a| a == "--force");
        match update::run(root, force) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // bez okna: --check (co wykryto) / --auto (instalacja z obecnymi ustawieniami, log na stdout)
    if std::env::args().any(|a| a == "--check" || a == "--auto") {
        return headless(std::env::args().any(|a| a == "--auto"));
    }
    // tryb do zrzutów: --screen 0..4 [--progress 0..1] [--shot plik.pam]
    let mut demo = app::Demo::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screen" => demo.screen = args.next().and_then(|s| s.parse().ok()),
            "--progress" => demo.progress = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.62),
            "--shot" => demo.shot = args.next().map(Into::into),
            _ => {}
        }
    }
    eframe::run_native("wigner-setup", options, Box::new(move |cc| Ok(Box::new(app::Setup::new(cc, demo)))))
}

/// Exe z windows_subsystem nie ma konsoli — podepnij się do konsoli rodzica, żeby println działał.
fn attach_console() {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn AttachConsole(pid: u32) -> i32;
        }
        unsafe { AttachConsole(u32::MAX) };
    }
}

fn headless(install: bool) -> eframe::Result {
    attach_console();
    let root = steps::find_root().unwrap_or_else(steps::default_root);
    let d = steps::detect(&root);
    println!("root: {}", root.display());
    println!("gpu: {:?}  claude: {}  codex: {}  name: {:?}  brain: {:?}", d.gpu, d.claude, d.codex, d.name, d.brain);
    for m in steps::Module::ALL {
        println!("  {:<7} {}", m.name(), if d.has(m) { "jest" } else { "BRAK" });
    }
    let asr = steps::asr_rows(&root);
    for r in &asr {
        println!("  mowa    {:<28} {}", r.id, if r.installed { "jest" } else { "BRAK" });
    }
    let want = [steps::asr_default(&root, d.gpu.is_some())];
    println!("do pobrania: {:.1} GB (model mowy: {})", steps::download_gb(&d, true, steps::asr_gb(&asr, &want)), want[0]);
    if install {
        let c = steps::Choices {
            root: root.clone(),
            name: d.name.clone().unwrap_or_else(|| "Wigner".into()),
            voice: true,
            brain: d.brain.clone().unwrap_or_else(|| "claude".into()),
            mic: None,
            asr_active: steps::asr_default(&root, d.gpu.is_some()),
            asr: vec![steps::asr_default(&root, d.gpu.is_some())],
        };
        let job = steps::start(c, &d);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let p = job.progress.lock().unwrap();
            if p.finished || p.error.is_some() {
                for r in &p.rows {
                    println!("  {:<7} {:?} {:.0}%", r.module.name(), r.state, r.frac * 100.0);
                }
                println!("{}", if p.finished { "GOTOWE".to_owned() } else { format!("BŁĄD: {:?}", p.error) });
                break;
            }
        }
    }
    Ok(())
}

/// Ikona okien (pasek zadań, Alt+Tab): ta sama „Mgławica”, którą build.rs wszywa w exe.
pub fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/wigner.png")).unwrap_or_default()
}
