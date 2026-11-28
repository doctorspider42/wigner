//! Sztuczki Win32, których winit/egui nie dają:
//!
//! * trzymanie okna „na pulpicie” — winit ustawia HWND_BOTTOM tylko przy tworzeniu okna,
//!   a Windows potrafi je potem wyciągnąć wyżej, więc co chwilę spychamy je na spód;
//! * przepuszczanie myszy BEZ białego tła — winit przy wyłączaniu passthrough zdejmuje
//!   naraz WS_EX_TRANSPARENT i WS_EX_LAYERED. Bez LAYERED Windows pokazuje pod naszą
//!   warstwą DirectComposition zwykłą (białą) powierzchnię okna. Dlatego okno jest ZAWSZE
//!   LAYERED, a przełączamy tylko WS_EX_TRANSPARENT — sami.

use std::time::{Duration, Instant};

pub struct WinTweaks {
    last_bottom: Instant,
}

impl Default for WinTweaks {
    fn default() -> Self {
        Self { last_bottom: Instant::now() - Duration::from_secs(10) }
    }
}

#[cfg(windows)]
fn hwnd(frame: &eframe::Frame) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let w = frame.winit_window()?;
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

impl WinTweaks {
    /// Co ~0,5 s: okno na spód stosu (tylko warstwa „na pulpicie”).
    pub fn keep_at_bottom(&mut self, frame: &eframe::Frame) {
        if self.last_bottom.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_bottom = Instant::now();
        #[cfg(windows)]
        if let Some(h) = hwnd(frame) {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            // SAFETY: HWND naszego własnego, żywego okna; flagi nie zmieniają pozycji ani fokusa.
            unsafe {
                SetWindowPos(h as _, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
        #[cfg(not(windows))]
        let _ = frame;
    }

    /// Czy kursor jest nad chmurą (koło w górnym kwadracie okna). Działa także wtedy, gdy okno
    /// przepuszcza mysz i nie dostaje żadnych zdarzeń — pytamy system o pozycję kursora.
    /// `radius_frac` — promień koła jako ułamek boku kwadratu.
    pub fn cursor_over_cloud(&self, frame: &eframe::Frame, radius_frac: f32) -> bool {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{POINT, RECT};
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};
            let Some(h) = hwnd(frame) else { return false };
            let mut p = POINT { x: 0, y: 0 };
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            // SAFETY: zwykłe zapytania o kursor i prostokąt własnego okna.
            let ok = unsafe { GetCursorPos(&mut p) != 0 && GetWindowRect(h as _, &mut r) != 0 };
            if !ok {
                return false;
            }
            let side = (r.right - r.left) as f32;
            let (cx, cy) = (r.left as f32 + side / 2.0, r.top as f32 + side / 2.0);
            let (dx, dy) = (p.x as f32 - cx, p.y as f32 - cy);
            dx * dx + dy * dy <= (side * radius_frac).powi(2)
        }
        #[cfg(not(windows))]
        {
            let _ = (frame, radius_frac);
            false
        }
    }

    /// Kliki przelatują do pulpitu (`true`) albo okno łapie mysz (`false`, do przesuwania).
    /// Zwraca `false`, jeśli platforma tego nie obsługuje i trzeba użyć komendy egui.
    pub fn set_click_through(&mut self, frame: &eframe::Frame, through: bool) -> bool {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            let Some(h) = hwnd(frame) else { return true };
            // SAFETY: czytamy i zmieniamy rozszerzony styl własnego okna.
            unsafe {
                let ex = GetWindowLongPtrW(h as _, GWL_EXSTYLE);
                let mut want = ex | WS_EX_LAYERED as isize;
                if through {
                    want |= WS_EX_TRANSPARENT as isize;
                } else {
                    want &= !(WS_EX_TRANSPARENT as isize);
                }
                if want != ex {
                    SetWindowLongPtrW(h as _, GWL_EXSTYLE, want);
                    SetWindowPos(h as _, std::ptr::null_mut(), 0, 0, 0, 0,
                                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                }
            }
            true
        }
        #[cfg(not(windows))]
        {
            let _ = (frame, through);
            false
        }
    }
}
