//! Ikona w trayu + menu. Zdarzenia lecą do własnego kanału i budzą egui,
//! bo przezroczyste okno w trybie „na pulpicie” może nie dostawać klatek.

use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Prefs,
    Chat,
    ToggleVisible,
    ToggleLocked,
    ToggleVoice,
    ToggleListening,
    Debug,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    pub visible: CheckMenuItem,
    pub locked: CheckMenuItem,
    pub voice: CheckMenuItem,
    listening: CheckMenuItem,
    rx: Receiver<TrayAction>,
    /// Ostatnio ustawione: Shell_NotifyIcon kosztuje ~1 ms, więc wołamy tylko przy zmianie.
    tooltip: std::cell::RefCell<String>,
    checks: std::cell::Cell<Option<(bool, bool)>>,
    voice_check: std::cell::Cell<Option<bool>>,
    listening_check: std::cell::Cell<Option<Option<bool>>>,
    /// Ostatnio pokazana ikona: (stan, operator) — podmiana tylko przy zmianie.
    shown: std::cell::Cell<Option<(TrayLook, bool)>>,
    /// 5 stanów × (bez / z czerwoną kropką)
    icons: Vec<Icon>,
}

/// Stan w ikonie traya: kolor kuli + znaczek. Czytelny w 16×16 (sam kolor) i w 32×32 (kolor + znaczek).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayLook {
    /// brak połączenia z asystentem — szara kula
    Off,
    /// słucha w tle, cisza — fioletowa kula z blikiem
    Idle,
    /// ktoś mówi / Whisper i bramka mielą — zielona, pierścień
    Hearing,
    /// mózg myśli — bursztynowa, trzy kropki
    Thinking,
    /// mówi — cyjanowa, trzy słupki
    Speaking,
}

const LOOKS: [TrayLook; 5] = [TrayLook::Off, TrayLook::Idle, TrayLook::Hearing, TrayLook::Thinking, TrayLook::Speaking];

impl TrayLook {
    fn index(self) -> usize {
        LOOKS.iter().position(|l| *l == self).unwrap_or(1)
    }

    fn color(self) -> [f32; 3] {
        match self {
            TrayLook::Off => [112.0, 118.0, 138.0],
            TrayLook::Idle => [128.0, 112.0, 255.0],
            TrayLook::Hearing => [70.0, 222.0, 140.0],
            TrayLook::Thinking => [255.0, 176.0, 84.0],
            TrayLook::Speaking => [80.0, 214.0, 255.0],
        }
    }
}

/// Prosty rasteryzator z wygładzaniem (pokrycie liczone z odległości do krawędzi): kula, znaczki, kropka.
struct Canvas {
    n: usize,
    px: Vec<[f32; 4]>, // premultiplied RGBA 0..1
}

impl Canvas {
    fn new(n: usize) -> Self {
        Self { n, px: vec![[0.0; 4]; n * n] }
    }

    /// Nałóż kolor z kryciem `a` (0..1) na piksel — „over”.
    fn put(&mut self, x: usize, y: usize, rgb: [f32; 3], a: f32) {
        if a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let p = &mut self.px[y * self.n + x];
        for c in 0..3 {
            p[c] = rgb[c] / 255.0 * a + p[c] * (1.0 - a);
        }
        p[3] = a + p[3] * (1.0 - a);
    }

    /// Wypełnij kształt dany odległością ze znakiem (ujemna = w środku), z cieniowaniem `shade(x, y) -> rgb`.
    fn fill(&mut self, sdf: impl Fn(f32, f32) -> f32, shade: impl Fn(f32, f32) -> [f32; 3], alpha: f32) {
        let n = self.n;
        for y in 0..n {
            for x in 0..n {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let cov = (0.5 - sdf(fx, fy)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.put(x, y, shade(fx, fy), cov * alpha);
                }
            }
        }
    }

    fn rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.n * self.n * 4);
        for p in &self.px {
            let a = p[3];
            let un = |c: f32| if a > 0.0 { (c / a * 255.0).round().clamp(0.0, 255.0) as u8 } else { 0 };
            out.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), (a * 255.0).round() as u8]);
        }
        out
    }
}

fn circle(cx: f32, cy: f32, r: f32) -> impl Fn(f32, f32) -> f32 {
    move |x, y| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r
}

fn ring(cx: f32, cy: f32, r: f32, w: f32) -> impl Fn(f32, f32) -> f32 {
    move |x, y| (((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r).abs() - w / 2.0
}

fn bar(cx: f32, cy: f32, w: f32, h: f32) -> impl Fn(f32, f32) -> f32 {
    // zaokrąglony prostokąt (kapsuła)
    move |x, y| {
        let r = w / 2.0;
        let dy = ((y - cy).abs() - (h / 2.0 - r)).max(0.0);
        ((x - cx).powi(2) + dy * dy).sqrt() - r
    }
}

/// Piksele ikony N×N (RGBA): duża kula w kolorze stanu, ciemna obwódka (kontrast na jasnym i ciemnym
/// pasku), znaczek stanu; `busy` = czerwona kropka operatora w prawym dolnym rogu.
pub fn icon_rgba(look: TrayLook, busy: bool, n: usize) -> Vec<u8> {
    let s = n as f32 / 32.0; // projekt w jednostkach ikony 32 px
    let c = n as f32 / 2.0;
    let mut cv = Canvas::new(n);
    let base = look.color();
    // obwódka
    cv.fill(circle(c, c, 15.4 * s), |_, _| [14.0, 16.0, 26.0], 0.85);
    // kula: jaśniej w lewym górnym rogu, ciemniej przy krawędzi
    let r = 14.0 * s;
    cv.fill(circle(c, c, r), move |x, y| {
        let (dx, dy) = ((x - c) / r, (y - c) / r);
        let light = (1.0 - ((dx + 0.35).powi(2) + (dy + 0.4).powi(2)).sqrt() * 0.75).clamp(0.0, 1.0);
        let edge = (dx * dx + dy * dy).sqrt();
        let k = 0.72 + 0.45 * light - 0.18 * edge;
        [(base[0] * k + 255.0 * 0.25 * light).min(255.0), (base[1] * k + 255.0 * 0.25 * light).min(255.0), (base[2] * k + 255.0 * 0.25 * light).min(255.0)]
    }, 1.0);
    let ink = [255.0, 255.0, 255.0];
    match look {
        TrayLook::Off => {}
        TrayLook::Idle => cv.fill(circle(c - 4.0 * s, c - 4.5 * s, 3.2 * s), |_, _| ink, 0.55),
        TrayLook::Hearing => {
            cv.fill(ring(c, c, 7.0 * s, 2.4 * s), |_, _| ink, 0.95);
            cv.fill(circle(c, c, 2.6 * s), |_, _| ink, 0.95);
        }
        TrayLook::Thinking => {
            for k in [-1.0, 0.0, 1.0] {
                cv.fill(circle(c + k * 6.4 * s, c, 2.5 * s), |_, _| [40.0, 22.0, 0.0], 0.9);
            }
        }
        TrayLook::Speaking => {
            for (k, h) in [(-1.0, 8.0), (0.0, 15.0), (1.0, 8.0)] {
                cv.fill(bar(c + k * 5.6 * s, c, 3.0 * s, h * s), |_, _| [6.0, 30.0, 44.0], 0.92);
            }
        }
    }
    if busy {
        let (bx, by) = (n as f32 - 7.5 * s, n as f32 - 7.5 * s);
        cv.fill(circle(bx, by, 8.0 * s), |_, _| [12.0, 14.0, 22.0], 1.0);
        cv.fill(circle(bx, by, 6.2 * s), |_, _| [255.0, 59.0, 78.0], 1.0);
    }
    cv.rgba()
}

fn icon(look: TrayLook, busy: bool) -> Icon {
    const N: usize = 32;
    Icon::from_rgba(icon_rgba(look, busy, N), N as u32, N as u32).expect("ikona traya")
}

impl Tray {
    pub fn new(ctx: &egui::Context, visible: bool, locked: bool) -> Result<Self, String> {
        let chat = MenuItem::new(&format!("Czat	{}", crate::hotkey::LABEL), true, None);
        let prefs = MenuItem::new("⚙ Preferencje…", true, None);
        let vis = CheckMenuItem::new("Pokaż chmurę", true, visible, None);
        let mov = CheckMenuItem::new("Zablokuj pozycję", true, locked, None);
        let voice = CheckMenuItem::new("Odpowiadaj głosem", false, true, None);   // aktywne, gdy asystent powie, jak jest
        let listening = CheckMenuItem::new("Nasłuchuj", false, false, None);
        let debug = MenuItem::new("Okno debug", true, None);
        let quit = MenuItem::new("Zakończ", true, None);

        let menu = Menu::new();
        let e = |r: Result<(), tray_icon::menu::Error>| r.map_err(|e| e.to_string());
        e(menu.append(&chat))?;
        e(menu.append(&prefs))?;
        e(menu.append(&PredefinedMenuItem::separator()))?;
        e(menu.append(&vis))?;
        e(menu.append(&mov))?;
        e(menu.append(&listening))?;
        e(menu.append(&voice))?;
        e(menu.append(&PredefinedMenuItem::separator()))?;
        e(menu.append(&debug))?;
        e(menu.append(&quit))?;

        let (tx, rx) = mpsc::channel();
        let ids = [
            (chat.id().clone(), TrayAction::Chat),
            (prefs.id().clone(), TrayAction::Prefs),
            (vis.id().clone(), TrayAction::ToggleVisible),
            (mov.id().clone(), TrayAction::ToggleLocked),
            (voice.id().clone(), TrayAction::ToggleVoice),
            (listening.id().clone(), TrayAction::ToggleListening),
            (debug.id().clone(), TrayAction::Debug),
            (quit.id().clone(), TrayAction::Quit),
        ];
        {
            let tx = tx.clone();
            let ctx = ctx.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev: MenuEvent| {
                if let Some((_, a)) = ids.iter().find(|(id, _)| *id == ev.id) {
                    let _ = tx.send(*a);
                    ctx.request_repaint();
                }
            })));
        }
        {
            let ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = ev {
                    let _ = tx.send(TrayAction::Prefs);
                    ctx.request_repaint();
                }
            }));
        }

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            // menu na oba klawisze (tak jest domyślnie w tray-icon, ale wolę to mieć jawnie); dwuklik lewym → preferencje
            .with_menu_on_left_click(true)
            .with_menu_on_right_click(true)
            .with_tooltip("Wigner")
            .with_icon(icon(TrayLook::Off, false))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            _icon: icon,
            visible: vis,
            locked: mov,
            voice,
            listening,
            rx,
            tooltip: Default::default(),
            checks: Default::default(),
            voice_check: Default::default(),
            listening_check: Default::default(),
            shown: std::cell::Cell::new(Some((TrayLook::Off, false))),
            icons: LOOKS.iter().flat_map(|l| [self::icon(*l, false), self::icon(*l, true)]).collect(),
        })
    }

    pub fn poll(&self) -> Vec<TrayAction> {
        self.rx.try_iter().collect()
    }

    pub fn set_tooltip(&self, s: &str) {
        if *self.tooltip.borrow() != s {
            let _ = self._icon.set_tooltip(Some(s));
            *self.tooltip.borrow_mut() = s.to_owned();
        }
    }

    /// Ikona według stanu asystenta (+ czerwona kropka, gdy operator trzyma pulpit). Podmiana to jedno
    /// Shell_NotifyIcon(NIM_MODIFY), natychmiastowe — wołane tylko przy zmianie.
    pub fn set_look(&self, look: TrayLook, busy: bool) {
        if self.shown.get() != Some((look, busy)) {
            let _ = self._icon.set_icon(Some(self.icons[look.index() * 2 + busy as usize].clone()));
            self.shown.set(Some((look, busy)));
        }
    }

    /// Po kliknięciu menu samo przestawiło ptaszek — wymuś ponowne ustawienie ze stanu asystenta.
    pub fn voice_check_reset(&self) {
        self.voice_check.set(None);
    }

    /// „Odpowiadaj głosem”: ptaszek ze stanu asystenta; bez połączenia pozycja jest wyszarzona.
    pub fn set_voice(&self, on: Option<bool>) {
        if self.voice_check.get() != on {
            self.voice.set_enabled(on.is_some());
            self.voice.set_checked(on.unwrap_or(true));
            self.voice_check.set(on);
        }
    }

    pub fn listening_check_reset(&self) {
        self.listening_check.set(None);
    }

    pub fn set_listening(&self, on: Option<bool>) {
        if self.listening_check.get() != Some(on) {
            self.listening.set_enabled(on.is_some());
            self.listening.set_checked(on.unwrap_or(false));
            self.listening_check.set(Some(on));
        }
    }

    /// Ptaszki w menu — też tylko przy zmianie.
    pub fn set_checks(&self, visible: bool, locked: bool) {
        if self.checks.get() != Some((visible, locked)) {
            self.visible.set_checked(visible);
            self.locked.set_checked(locked);
            self.checks.set(Some((visible, locked)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `WIGNER_ICON_DUMP=plik.raw cargo test -p wigner-widget dump_icons` — 10 ikon 32×32 RGBA jedna za drugą.
    #[test]
    fn dump_icons() {
        let mut all = Vec::new();
        for l in LOOKS {
            for busy in [false, true] {
                let px = icon_rgba(l, busy, 32);
                assert_eq!(px.len(), 32 * 32 * 4);
                all.extend(px);
            }
        }
        if let Ok(path) = std::env::var("WIGNER_ICON_DUMP") {
            std::fs::write(path, all).unwrap();
        }
    }
}
