//! Globalny skrót Ctrl+Alt+Space: otwórz / zamknij czat z dowolnego okna.
//!
//! `RegisterHotKey` bez okna wysyła WM_HOTKEY do kolejki wątku, który go zarejestrował — dlatego
//! osobny wątek z własną pętlą komunikatów (pętla winita takich wiadomości by nie oddała).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;

/// Opis skrótu do podpowiedzi w UI.
pub const LABEL: &str = "Ctrl+Alt+Space";

/// Zapala flagę przy każdym naciśnięciu skrótu i budzi główny viewport.
pub fn spawn(ctx: &egui::Context, enabled: bool) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    #[cfg(windows)]
    if enabled {
        let f = flag.clone();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("wigner-hotkey".into()).spawn(move || run(f, ctx));
    }
    #[cfg(not(windows))]
    let _ = (ctx, enabled);
    flag
}

#[cfg(windows)]
fn run(flag: Arc<AtomicBool>, ctx: egui::Context) {
    use std::{thread, time::Duration};
    use windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    const ID: i32 = 0x5747; // „WG”
    let mut waiting = false;
    loop {
        // SAFETY: rejestracja dla bieżącego wątku (hwnd = null); spacja = kod 0x20.
        if unsafe { RegisterHotKey(std::ptr::null_mut(), ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x20) } != 0 {
            log::info!("skrót {LABEL} zarejestrowany");
            break;
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32) {
            log::warn!("nie udało się zarejestrować skrótu {LABEL}: {error}");
            return;
        }
        if !waiting {
            log::warn!("skrót {LABEL} jest zajęty, ponawiam rejestrację w tle");
            waiting = true;
        }
        thread::sleep(Duration::from_secs(2));
    }
    // SAFETY: zwykła pętla komunikatów; MSG jest zerowalne
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        if msg.message == WM_HOTKEY && msg.wParam as i32 == ID {
            flag.store(true, Ordering::Relaxed);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}
