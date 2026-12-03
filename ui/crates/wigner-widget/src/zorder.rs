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

#[cfg(windows)]
unsafe fn explorer_desktop(h: windows_sys::Win32::Foundation::HWND) -> bool {
    let mut cls = [0u16; 16];
    // SAFETY: odczyt klasy żywego okna do bufora o podanej długości.
    let len = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW(h, cls.as_mut_ptr(), cls.len() as i32) } as usize;
    let c = String::from_utf16_lossy(&cls[..len]);
    c == "Progman" || c == "WorkerW"
}

/// Pulpit innej powłoki (np. wintanyl): okno bez paska tytułu, na cały monitor
/// naszego okna, ostatnie widoczne w kolejności Z (albo podłoga wirtualnych
/// pulpitów, pod którą parkują okna innych pulpitów). Taka powłoka sama trzyma
/// pulpit na dnie — gdybyśmy zeszli pod niego, chmura zniknęłaby pod tapetą.
#[cfg(windows)]
unsafe fn shell_floor(me: windows_sys::Win32::Foundation::HWND, below: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    // SAFETY (całość): odczyt stylu, prostokątów i kolejności Z żywych okien.
    unsafe {
        if GetWindowLongW(below, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
            return false;
        }
        // Podłoga wirtualnych pulpitów (wintanyl): pełnoekranowe okno narzędziowe
        // bez aktywacji, które maluje tapetę. Pod nią leżą okna innych pulpitów —
        // gdybyśmy zeszli niżej, nikt by chmury nie zobaczył.
        let ex = GetWindowLongW(below, GWL_EXSTYLE) as u32;
        let floor = ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) && ex & WS_EX_TOPMOST == 0;
        if !floor {
            let mut next = GetWindow(below, GW_HWNDNEXT);
            let mut n = 0;
            while !next.is_null() && n < 4000 {
                // pod pulpitem powłoki może jeszcze leżeć pulpit explorera — to nadal dno
                if IsWindowVisible(next) != 0 && IsIconic(next) == 0 && !explorer_desktop(next) {
                    return false; // pod nim jeszcze coś jest: to nie dno
                }
                next = GetWindow(next, GW_HWNDNEXT);
                n += 1;
            }
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetMonitorInfoW(MonitorFromWindow(me, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 || GetWindowRect(below, &mut r) == 0 {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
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
                // już na spodzie (pod nami tylko niewidoczne okna)? SetWindowPos kosztuje kilka ms — nie wołamy
                let mut below = GetWindow(h as _, GW_HWNDNEXT);
                let mut n = 0;
                while !below.is_null() && IsWindowVisible(below) == 0 && n < 4000 {
                    below = GetWindow(below, GW_HWNDNEXT);
                    n += 1;
                }
                let desktop = below.is_null() || {
                    let mut cls = [0u16; 16];
                    let len = GetClassNameW(below, cls.as_mut_ptr(), cls.len() as i32) as usize;
                    let c = String::from_utf16_lossy(&cls[..len]);
                    c == "Progman" || c == "WorkerW" || shell_floor(h as _, below)
                };
                if desktop {
                    return;
                }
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

    /// Czy chmurę w całości zasłania jakieś okno nad nią (np. zmaksymalizowana aplikacja albo pełny ekran).
    /// Wtedy nie ma sensu rysować — nikt jej nie widzi. Liczymy tylko okna, które naprawdę
    /// zakrywają: widoczne, nie zminimalizowane, nie ukryte przez DWM (inne pulpity wirtualne),
    /// nie przepuszczające myszy (nakładki) i nie półprzezroczyste (chyba że zmaksymalizowane).
    pub fn covered(&self, frame: &eframe::Frame) -> bool {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::RECT;
            use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            let Some(h) = hwnd(frame) else { return false };
            let rect = |w| {
                let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                // SAFETY: zapytanie o prostokąt okna; uchwyt z GetWindow albo nasz własny.
                (unsafe { GetWindowRect(w, &mut r) } != 0).then_some(r)
            };
            let Some(win) = rect(h as _) else { return false };
            // liczy się tylko kwadrat z chmurą (bez paska napisów), przycięty do obszaru roboczego
            // monitora — okno może wystawać poza ekran albo pod pasek zadań
            let side = win.right - win.left;
            let mut me = RECT { left: win.left, top: win.top, right: win.right, bottom: win.top + side };
            {
                use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
                let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                // SAFETY: monitor naszego okna; struktura z poprawnym cbSize.
                if unsafe { GetMonitorInfoW(MonitorFromWindow(h as _, MONITOR_DEFAULTTONEAREST), &mut mi) } != 0 {
                    let w = mi.rcWork;
                    me = RECT { left: me.left.max(w.left), top: me.top.max(w.top), right: me.right.min(w.right), bottom: me.bottom.min(w.bottom) };
                }
            }
            if me.right <= me.left || me.bottom <= me.top {
                return true; // całkiem poza ekranem
            }
            // SAFETY: tylko zapytania o okna (styl, widoczność, prostokąt) w kolejności Z.
            unsafe {
                let mut w = GetWindow(h as _, GW_HWNDPREV);
                let mut guard = 0;
                while !w.is_null() && guard < 2000 {
                    guard += 1;
                    if IsWindowVisible(w) != 0 && IsIconic(w) == 0 {
                        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
                        let mut cloaked: u32 = 0;
                        DwmGetWindowAttribute(w, DWMWA_CLOAKED as u32, &mut cloaked as *mut u32 as _, 4);
                        let overlay = ex & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0;
                        let see_through = ex & WS_EX_LAYERED != 0 && IsZoomed(w) == 0;
                        if cloaked == 0 && !overlay && !see_through {
                            if let Some(r) = rect(w) {
                                if r.left <= me.left && r.top <= me.top && r.right >= me.right && r.bottom >= me.bottom {
                                    return true;
                                }
                            }
                        }
                    }
                    w = GetWindow(w, GW_HWNDPREV);
                }
            }
            false
        }
        #[cfg(not(windows))]
        {
            let _ = frame;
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
