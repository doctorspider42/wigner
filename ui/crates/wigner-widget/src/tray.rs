//! Ikona w trayu + menu. Zdarzenia lecą do własnego kanału i budzą egui,
//! bo przezroczyste okno w trybie „na pulpicie” może nie dostawać klatek.

use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Prefs,
    ToggleVisible,
    ToggleLocked,
    ToggleVoice,
    Debug,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    pub visible: CheckMenuItem,
    pub locked: CheckMenuItem,
    pub voice: CheckMenuItem,
    rx: Receiver<TrayAction>,
    /// Ostatnio ustawione: Shell_NotifyIcon kosztuje ~1 ms, więc wołamy tylko przy zmianie.
    tooltip: std::cell::RefCell<String>,
    checks: std::cell::Cell<Option<(bool, bool)>>,
    voice_check: std::cell::Cell<Option<bool>>,
    busy: std::cell::Cell<bool>,
    icons: [Icon; 2],
}

/// Ikona rysowana w kodzie: świecąca fioletowo-niebieska kulka. `busy` = operator trzyma pulpit:
/// czerwona kropka z ciemną obwódką w prawym dolnym rogu (jak „nagrywanie”).
fn icon(busy: bool) -> Icon {
    const N: u32 = 32;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let dx = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let dy = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let d = (dx * dx + dy * dy).sqrt();
            let core = (1.0 - d / 0.62).clamp(0.0, 1.0);
            let glow = (1.0 - d).clamp(0.0, 1.0).powf(2.2);
            let a = (core.max(glow * 0.9) * 255.0) as u8;
            let t = (dx * 0.5 + 0.5).clamp(0.0, 1.0);
            let r = (120.0 + 120.0 * t * core) as u8;
            let g = (90.0 + 150.0 * core) as u8;
            if busy {
                // kropka: środek (22.5, 22.5), promień 8.5, obwódka 1.6 px — czytelna nawet w 16×16
                let (ex, ey) = (x as f32 + 0.5 - 22.5, y as f32 + 0.5 - 22.5);
                let e = (ex * ex + ey * ey).sqrt();
                if e <= 8.5 {
                    rgba.extend_from_slice(&[255, 59, 78, 255]);
                    continue;
                }
                if e <= 10.1 {
                    rgba.extend_from_slice(&[12, 14, 22, 255]);
                    continue;
                }
            }
            rgba.extend_from_slice(&[r, g, 255, a]);
        }
    }
    Icon::from_rgba(rgba, N, N).expect("ikona traya")
}

impl Tray {
    pub fn new(ctx: &egui::Context, visible: bool, locked: bool) -> Result<Self, String> {
        let prefs = MenuItem::new("⚙ Preferencje…", true, None);
        let vis = CheckMenuItem::new("Pokaż chmurę", true, visible, None);
        let mov = CheckMenuItem::new("Zablokuj pozycję", true, locked, None);
        let voice = CheckMenuItem::new("Odpowiadaj głosem", false, true, None);   // aktywne, gdy asystent powie, jak jest
        let debug = MenuItem::new("Okno debug", true, None);
        let quit = MenuItem::new("Zakończ", true, None);

        let menu = Menu::new();
        let e = |r: Result<(), tray_icon::menu::Error>| r.map_err(|e| e.to_string());
        e(menu.append(&prefs))?;
        e(menu.append(&PredefinedMenuItem::separator()))?;
        e(menu.append(&vis))?;
        e(menu.append(&mov))?;
        e(menu.append(&voice))?;
        e(menu.append(&PredefinedMenuItem::separator()))?;
        e(menu.append(&debug))?;
        e(menu.append(&quit))?;

        let (tx, rx) = mpsc::channel();
        let ids = [
            (prefs.id().clone(), TrayAction::Prefs),
            (vis.id().clone(), TrayAction::ToggleVisible),
            (mov.id().clone(), TrayAction::ToggleLocked),
            (voice.id().clone(), TrayAction::ToggleVoice),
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
            .with_tooltip("Wigner")
            .with_icon(icon(false))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            _icon: icon,
            visible: vis,
            locked: mov,
            voice,
            rx,
            tooltip: Default::default(),
            checks: Default::default(),
            voice_check: Default::default(),
            busy: Default::default(),
            icons: [self::icon(false), self::icon(true)],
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

    /// Czerwona kropka, gdy operator trzyma pulpit. Podmiana ikony to jedno Shell_NotifyIcon(NIM_MODIFY),
    /// natychmiastowe — wołane tylko przy zmianie.
    pub fn set_busy(&self, busy: bool) {
        if self.busy.get() != busy {
            let _ = self._icon.set_icon(Some(self.icons[busy as usize].clone()));
            self.busy.set(busy);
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

    /// Ptaszki w menu — też tylko przy zmianie.
    pub fn set_checks(&self, visible: bool, locked: bool) {
        if self.checks.get() != Some((visible, locked)) {
            self.visible.set_checked(visible);
            self.locked.set_checked(locked);
            self.checks.set(Some((visible, locked)));
        }
    }
}
