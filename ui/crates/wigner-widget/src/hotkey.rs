//! Globalny skrót Ctrl+Alt+Space: otwórz / zamknij czat z dowolnego okna.
//!
//! `RegisterHotKey` bez okna wysyła WM_HOTKEY do kolejki wątku, który go zarejestrował — dlatego
//! osobny wątek z własną pętlą komunikatów (pętla winita takich wiadomości by nie oddała).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;

/// Opis skrótu do podpowiedzi w UI.
pub const LABEL: &str = "Ctrl+Alt+Space";

/// Zapala flagę przy każdym naciśnięciu skrótu i budzi UI. Gdy skrót jest zajęty, flaga nigdy się nie zapali.
pub fn spawn(ctx: &egui::Context) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    #[cfg(windows)]
    {
        let f = flag.clone();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("wigner-hotkey".into()).spawn(move || run(f, ctx));
    }
    #[cfg(not(windows))]
    let _ = ctx;
    flag
}

#[cfg(windows)]
fn run(flag: Arc<AtomicBool>, ctx: egui::Context) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    const ID: i32 = 0x5747; // „WG”
    // SAFETY: rejestracja dla bieżącego wątku (hwnd = null); spacja = kod klawisza wirtualnego 0x20.
    // (Win+Shift+W, Win+Alt+W i Ctrl+Alt+W bywają zajęte przez inne programy.)
    let ok = unsafe { RegisterHotKey(std::ptr::null_mut(), ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x20) };
    if ok == 0 {
        log::warn!("skrót {LABEL} zajęty przez inny program — czat tylko z kuli i traya");
        return;
    }
    // SAFETY: zwykła pętla komunikatów; MSG jest zerowalne
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        if msg.message == WM_HOTKEY && msg.wParam as i32 == ID {
            flag.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    }
}
