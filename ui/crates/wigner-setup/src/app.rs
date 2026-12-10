use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::dust::{Dust, Target};
use crate::gfx::{self, H, W, a, mono, sans, text};
use crate::look::{self, ACCENT, AMBER, BG, DIM, FAINT, GREEN, LINE, RED, TEXT, TEXT2, VIOLET};
use crate::mic::Mic;
use crate::asr_picker::{self, Action, Mode, Row as AsrRow};
use crate::steps::{self, Choices, Detected, Job, Module, RowState};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Welcome,
    Modules,
    Hearing,
    Mic,
    Install,
    Done,
}

impl Screen {
    fn index(self) -> usize {
        self as usize
    }
}

/// Tryb do zrzutów ekranu (bez klikania): który ekran, jaki postęp, gdzie zapisać.
#[derive(Default)]
pub struct Demo {
    pub screen: Option<usize>,
    pub progress: f32,
    pub shot: Option<PathBuf>,
}

pub struct Setup {
    screen: Screen,
    shot: Option<PathBuf>,
    dust: Dust,
    started: Instant,
    last: Instant,

    root: PathBuf,
    detected: Option<Detected>,
    detect_rx: Option<Receiver<Detected>>,

    name: String,
    name_touched: bool,
    voice: bool,
    cloud: bool,
    brain: String,
    mic: Option<Mic>,

    /// Modele mowy (asr_models.json): wszystkie, zaznaczone do pobrania, aktywny.
    asr: Vec<AsrRow>,
    asr_get: Vec<String>,
    asr_active: String,

    job: Option<Job>,
    rate: f32,
    rate_at: (Instant, f32),

    autostart: bool,
    on_top: bool,
    finish_err: Option<String>,
}

impl Setup {
    pub fn new(cc: &eframe::CreationContext<'_>, demo: Demo) -> Self {
        look::install_fonts(&cc.egui_ctx);
        look::install_style(&cc.egui_ctx);
        let root = steps::find_root().unwrap_or_else(steps::default_root);
        let mut s = Self {
            screen: Screen::Welcome,
            shot: demo.shot.clone(),
            dust: Dust::new(900, target(Screen::Welcome, 0.0)),
            started: Instant::now(),
            last: Instant::now(),
            root,
            detected: None,
            detect_rx: None,
            name: "Wigner".into(),
            name_touched: false,
            voice: true,
            cloud: true,
            brain: "claude".into(),
            mic: None,
            asr: Vec::new(),
            asr_get: Vec::new(),
            asr_active: String::new(),
            job: None,
            rate: 0.0,
            rate_at: (Instant::now(), 0.0),
            autostart: true,
            on_top: false,
            finish_err: None,
        };
        s.redetect();
        if let Some(i) = demo.screen {
            let scr = [Screen::Welcome, Screen::Modules, Screen::Hearing, Screen::Mic, Screen::Install, Screen::Done][i.min(5)];
            if scr == Screen::Install {
                s.job = Some(Job::demo(demo.progress));
            }
            s.go(scr);
            s.dust = Dust::new(900, target(scr, demo.progress));
        }
        s
    }

    fn redetect(&mut self) {
        let (tx, rx) = channel();
        let root = self.root.clone();
        std::thread::spawn(move || {
            let _ = tx.send(steps::detect(&root));
        });
        self.detected = None;
        self.detect_rx = Some(rx);
        self.asr = steps::asr_rows(&self.root);
        self.asr_active = steps::asr_default(&self.root, steps::which("nvidia-smi").is_some());
        if !self.asr.iter().any(|r| r.id == self.asr_active) {
            self.asr_active = self.asr.first().map(|r| r.id.clone()).unwrap_or_default();
        }
        self.asr_get = self.asr.iter().filter(|r| r.id == self.asr_active && !r.installed).map(|r| r.id.clone()).collect();
    }

    fn go(&mut self, s: Screen) {
        if s == Screen::Mic && self.mic.is_none() {
            self.mic = Some(Mic::new());
        }
        if s != Screen::Mic {
            if let Some(m) = &mut self.mic {
                m.close();
            }
        }
        if s == Screen::Mic {
            if let Some(m) = &mut self.mic {
                m.open();
            }
        }
        self.screen = s;
    }

    fn install(&mut self) {
        let det = self.detected.clone().unwrap_or_default();
        let c = Choices {
            root: self.root.clone(),
            name: if self.name.trim().is_empty() { "Wigner".into() } else { self.name.trim().to_owned() },
            voice: self.voice,
            brain: self.brain.clone(),
            mic: self.mic.as_ref().and_then(|m| m.name().map(str::to_owned)),
            asr: self.asr_get.clone(),
            asr_active: self.asr_active.clone(),
        };
        self.rate = 0.0;
        self.rate_at = (Instant::now(), 0.0);
        self.job = Some(steps::start(c, &det));
        self.go(Screen::Install);
    }

    fn progress(&self) -> f32 {
        self.job.as_ref().map(|j| j.progress.lock().unwrap().overall()).unwrap_or(0.0)
    }
}

fn target(s: Screen, p: f32) -> Target {
    match s {
        Screen::Welcome => Target { t: 0.16, center: pos2(640.0, 330.0), size: 620.0, energy: 0.6 },
        Screen::Modules => Target { t: 0.42, center: pos2(320.0, 360.0), size: 300.0, energy: 0.5 },
        Screen::Hearing => Target { t: 0.6, center: pos2(820.0, 470.0), size: 150.0, energy: 0.6 },
        Screen::Mic => Target { t: 0.82, center: pos2(650.0, 340.0), size: 220.0, energy: 0.9 },
        Screen::Install => Target { t: 0.05 + 0.95 * p.powf(0.85), center: pos2(268.0, 340.0), size: 400.0, energy: 0.7 },
        Screen::Done => Target { t: 1.0, center: pos2(480.0, 204.0), size: 380.0, energy: 1.0 },
    }
}

fn gb(x: f32) -> String {
    format!("{x:.1}").replace('.', ",")
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dt = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        let time = self.started.elapsed().as_secs_f32();
        if let Some(rx) = &self.detect_rx {
            if let Ok(d) = rx.try_recv() {
                if !self.name_touched {
                    if let Some(n) = &d.name {
                        self.name = n.clone();
                    }
                }
                if let Some(b) = &d.brain {
                    self.brain = b.clone();
                }
                self.detected = Some(d);
                self.detect_rx = None;
            }
        }
        if let Some(m) = &mut self.mic {
            m.step(dt);
        }
        let p = self.progress();
        if self.screen == Screen::Install {
            // tempo (GB/s) do szacowania czasu — wygładzone
            let total: f32 = self.job.as_ref().map(|j| j.progress.lock().unwrap().rows.iter().map(|r| r.weight).sum()).unwrap_or(0.0);
            let el = self.rate_at.0.elapsed().as_secs_f32();
            if el > 1.0 {
                let now = p * total;
                let r = ((now - self.rate_at.1) / el).max(0.0);
                self.rate = if self.rate == 0.0 { r } else { self.rate * 0.8 + r * 0.2 };
                self.rate_at = (Instant::now(), now);
            }
        }
        self.dust.level = if self.screen == Screen::Mic { self.mic.as_ref().map(|m| m.smooth).unwrap_or(0.0) } else { 0.0 };
        self.dust.step(target(self.screen, p), dt);

        egui::CentralPanel::no_frame().show(ui, |ui| {
            let full = Rect::from_min_size(Pos2::ZERO, vec2(W, H));
            ui.painter().rect_filled(full, CornerRadius::ZERO, BG);
            ui.painter().rect_stroke(full, CornerRadius::ZERO, Stroke::new(1.0, LINE), StrokeKind::Inside);
            if self.screen == Screen::Mic {
                self.mic_ring(ui, time);
            }
            if self.screen == Screen::Install {
                self.ring(ui, p);
            }
            if self.screen == Screen::Modules {
                self.orbit_lines(ui);
            }
            self.dust.paint(ui.painter(), time);
            let done = self.screen == Screen::Done;
            gfx::title_bar(ui, self.screen.index(), 6, done);
            match self.screen {
                Screen::Welcome => self.welcome(ui),
                Screen::Modules => self.modules(ui),
                Screen::Hearing => self.hearing(ui),
                Screen::Mic => self.mic_screen(ui),
                Screen::Install => self.install_screen(ui, p),
                Screen::Done => self.done_screen(ui),
            }
        });
        ui.ctx().request_repaint();
        // zrzut po 4 s (wykrywanie zdąży, chmura się ułoży), potem koniec
        if self.shot.is_some() && self.started.elapsed().as_secs_f32() > 4.0 && self.detected.is_some() {
            let path = self.shot.take().unwrap_or_default();
            let ctx = ui.ctx().clone();
            ui.ctx().request_screenshot(move |img| {
                let [w, h] = img.size;
                let mut out = format!("P7\nWIDTH {w}\nHEIGHT {h}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
                out.extend(img.pixels.iter().flat_map(|c| c.to_array()));
                let _ = std::fs::write(&path, out);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
    }

    fn on_exit(&mut self) {
        if let Some(j) = &self.job {
            j.stop();
        }
    }
}

// ------------------------------------------------------------------------------------ ekrany

impl Setup {
    fn welcome(&mut self, ui: &mut egui::Ui) {
        // imię: wielkie, edytowalne
        let r = Rect::from_min_size(pos2(72.0, 196.0), vec2(360.0, 118.0));
        let resp = ui.put(r, look::bare_edit(&mut self.name, look::light(104.0), 360.0, "imię").char_limit(20));
        if resp.changed() {
            self.name_touched = true;
        }
        let y = r.bottom() + 8.0;
        let focus = resp.has_focus();
        ui.painter().line_segment([pos2(72.0, y), pos2(472.0, y)], Stroke::new(if focus { 1.5 } else { 1.0 }, if focus { ACCENT } else { gfx::LINE2 }));
        pencil(ui.painter(), pos2(456.0, r.bottom() - 22.0), if resp.hovered() || focus { ACCENT } else { DIM });
        resp.on_hover_cursor(egui::CursorIcon::Text);

        let cta = Rect::from_min_size(pos2(72.0, 376.0), vec2(150.0, 56.0));
        if gfx::pill(ui, cta, "Obudź", true, true).clicked() {
            self.go(Screen::Modules);
        }
        // folder instalacji
        let fr = Rect::from_min_size(pos2(242.0, 382.0), vec2(260.0, 44.0));
        let f = ui.interact(fr, ui.scope_id().with("folder"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("folder instalacji");
        let col = if f.hovered() { TEXT } else { DIM };
        folder_icon(ui.painter(), pos2(fr.left() + 12.0, fr.center().y), col);
        text(ui, pos2(fr.left() + 28.0, fr.center().y), Align2::LEFT_CENTER, &short_path(&self.root), mono(13.0), col);
        if f.clicked() && self.job.is_none() {
            if let Some(d) = rfd::FileDialog::new().set_directory(&self.root).pick_folder() {
                self.root = d;
                self.redetect();
            }
        }
        let lic = text(ui, pos2(72.0, H - 28.0), Align2::LEFT_CENTER, "licencja", sans(12.0), FAINT);
        if ui.interact(lic.expand(6.0), ui.scope_id().with("lic"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{}/blob/main/LICENSE", steps::REPO_URL)));
        }
    }

    fn orbit_lines(&self, ui: &egui::Ui) {
        let c = pos2(320.0, 360.0);
        let p = ui.painter();
        let pts: Vec<Pos2> = (0..=96).map(|i| {
            let t = i as f32 / 96.0 * std::f32::consts::TAU;
            c + vec2(t.cos() * 232.0, t.sin() * 206.0)
        }).collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.0, LINE)));
        let on = |b: bool| if b { a(ACCENT, 0.35) } else { LINE };
        for (to, lit) in [(pos2(320.0, 150.0), true), (pos2(110.0, 300.0), true), (pos2(545.0, 300.0), true), (pos2(460.0, 530.0), self.voice), (pos2(180.0, 530.0), self.cloud)] {
            p.extend(egui::Shape::dashed_line(&[c, to], Stroke::new(1.0, on(lit)), 3.0, 5.0));
        }
    }

    fn modules(&mut self, ui: &mut egui::Ui) {
        let det = self.detected.clone();
        let has = |m: Module| det.as_ref().is_some_and(|d| d.has(m));
        let sub = |m: Module| match &det {
            None => "…".to_owned(),
            Some(d) if d.has(m) => "jest".to_owned(),
            Some(_) => format!("{} GB", gb(m.gb())),
        };
        let size = vec2(184.0, 60.0);
        // Słuch, Bramka — rdzeń, kłódka (albo ptaszek, gdy już są)
        for (m, at, icon, col) in [(Module::Ear, pos2(228.0, 118.0), "ear", ACCENT), (Module::Gate, pos2(18.0, 268.0), "gate", GREEN)] {
            let r = Rect::from_min_size(at, size);
            gfx::card(ui, r, icon, col, m.name(), &sub(m), true);
            if has(m) {
                gfx::check(ui.painter(), pos2(r.right() - 20.0, r.center().y), 9.0);
            } else {
                gfx::lock(ui.painter(), pos2(r.right() - 20.0, r.center().y));
            }
        }
        // Mózg: Claude / Codex
        let r = Rect::from_min_size(pos2(453.0, 254.0), vec2(184.0, 104.0));
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(16), gfx::FIELD2);
        p.rect_stroke(r, CornerRadius::same(16), Stroke::new(1.0, a(VIOLET, 0.5)), StrokeKind::Inside);
        let tile = Rect::from_min_size(pos2(r.left() + 14.0, r.top() + 12.0), vec2(36.0, 36.0));
        p.rect_filled(tile, CornerRadius::same(11), a(VIOLET, 0.12));
        look::draw_icon(p, tile.center(), 20.0, "mem", VIOLET);
        text(ui, pos2(tile.right() + 12.0, tile.center().y), Align2::LEFT_CENTER, "Mózg", sans(15.0), TEXT);
        if let Some(d) = &det {
            let found = if self.brain == "codex" { d.codex } else { d.claude };
            let dc = pos2(r.right() - 20.0, tile.center().y);
            ui.painter().circle_filled(dc, 4.0, if found { GREEN } else { AMBER });
            ui.interact(Rect::from_center_size(dc, vec2(20.0, 20.0)), ui.scope_id().with("braindot"), Sense::hover())
                .on_hover_text(if found { format!("{} jest zainstalowany", self.brain) } else { format!("nie widzę „{}” w PATH — zainstaluj i zaloguj się", self.brain) });
        }
        let seg = Rect::from_min_size(pos2(r.left() + 14.0, r.top() + 60.0), vec2(156.0, 36.0));
        ui.painter().rect_filled(seg, CornerRadius::same(12), look::FIELD);
        ui.painter().rect_stroke(seg, CornerRadius::same(12), Stroke::new(1.0, LINE), StrokeKind::Inside);
        for (i, (key, label)) in [("claude", "Claude"), ("codex", "Codex")].into_iter().enumerate() {
            let br = Rect::from_min_size(pos2(seg.left() + 3.0 + i as f32 * 75.0, seg.top() + 3.0), vec2(75.0, 30.0));
            let resp = ui.interact(br, ui.scope_id().with(("brain", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.brain == key;
            if on {
                ui.painter().rect_filled(br, CornerRadius::same(9), TEXT);
            }
            text(ui, br.center(), Align2::CENTER_CENTER, label, sans(13.0), if on { BG } else if resp.hovered() { TEXT } else { DIM });
            if resp.clicked() {
                self.brain = key.into();
            }
        }
        // Głos i Chmura — przełączniki
        let voice_sub = if !self.voice { "systemowy".to_owned() } else { sub(Module::Voice) };
        let r = Rect::from_min_size(pos2(368.0, 498.0), size);
        gfx::card(ui, r, "voice", AMBER, "Głos", &voice_sub, self.voice);
        if gfx::toggle(ui, pos2(r.right() - 28.0, r.center().y), self.voice, "voice").clicked() {
            self.voice = !self.voice;
        }
        let r = Rect::from_min_size(pos2(88.0, 498.0), size);
        gfx::card(ui, r, "cloud", Color32::from_rgb(127, 168, 255), "Chmura", "", self.cloud);
        if gfx::toggle(ui, pos2(r.right() - 28.0, r.center().y), self.cloud, "cloud").on_hover_text("chmura widoczna na pulpicie").clicked() {
            self.cloud = !self.cloud;
        }

        // prawa kolumna: ile do pobrania, GPU, przyciski
        let x = 672.0;
        match &det {
            None => {
                text(ui, pos2(x, 262.0), Align2::LEFT_CENTER, "…", look::light(64.0), DIM);
            }
            Some(d) => {
                let total = steps::download_gb(d, self.voice, steps::asr_gb(&self.asr, &self.asr_get));
                if total < 0.01 {
                    gfx::check(ui.painter(), pos2(x + 24.0, 262.0), 22.0);
                } else {
                    let r = text(ui, pos2(x, 262.0), Align2::LEFT_CENTER, &gb(total), look::light(64.0), TEXT);
                    text(ui, pos2(r.right() + 10.0, 272.0), Align2::LEFT_CENTER, "GB", sans(24.0), DIM);
                }
                let (label, col) = match &d.gpu {
                    Some(g) => (g.clone(), GREEN),
                    None => ("bez GPU — wolniej".to_owned(), AMBER),
                };
                let g = ui.painter().layout_no_wrap(label, sans(13.0), TEXT2);
                let chip = Rect::from_min_size(pos2(x, 314.0), vec2(g.size().x + 38.0, 32.0));
                ui.painter().rect_filled(chip, CornerRadius::same(16), a(col, 0.08));
                ui.painter().rect_stroke(chip, CornerRadius::same(16), Stroke::new(1.0, a(col, 0.25)), StrokeKind::Inside);
                ui.painter().circle_filled(pos2(chip.left() + 16.0, chip.center().y), 3.5, col);
                ui.painter().galley(pos2(chip.left() + 28.0, chip.center().y - g.size().y / 2.0), g, TEXT2);
            }
        }
        if gfx::pill(ui, Rect::from_min_size(pos2(x, 384.0), vec2(100.0, 52.0)), "Wstecz", false, true).clicked() {
            self.go(Screen::Welcome);
        }
        if gfx::pill(ui, Rect::from_min_size(pos2(x + 112.0, 384.0), vec2(136.0, 52.0)), "Dalej", true, self.detected.is_some()).clicked() {
            self.go(Screen::Hearing);
        }
    }

    /// Krok „Słuch”: które modele mowy pobrać i którego używać. Ta sama lista co w ustawieniach widgetu.
    fn hearing(&mut self, ui: &mut egui::Ui) {
        text(ui, pos2(56.0, 104.0), Align2::LEFT_CENTER, "Jak mam słuchać?", look::light(40.0), TEXT);
        let rows: Vec<AsrRow> = self.asr.iter().map(|r| AsrRow { active: r.id == self.asr_active, ..r.clone() }).collect();
        let list = Rect::from_min_size(pos2(56.0, 150.0), vec2(584.0, H - 180.0));
        let act = ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| asr_picker::list(ui, &rows, Mode::Install, &self.asr_get)).inner;
        match act {
            Some(Action::Pick(id)) => {
                if self.asr.iter().any(|r| r.id == id && !r.installed) && !self.asr_get.contains(&id) {
                    self.asr_get.push(id.clone());
                }
                self.asr_active = id;
            }
            Some(Action::Toggle(id)) if id != self.asr_active => {
                if let Some(i) = self.asr_get.iter().position(|x| *x == id) {
                    self.asr_get.remove(i);
                } else {
                    self.asr_get.push(id);
                }
            }
            _ => {}
        }
        // prawa kolumna: ile pobrać, GPU, VRAM
        let x = 680.0;
        asr_picker::icon(ui.painter(), pos2(x + 10.0, 162.0), 20.0, "down", FAINT);
        let total = steps::asr_gb(&self.asr, &self.asr_get);
        if total < 0.01 {
            gfx::check(ui.painter(), pos2(x + 24.0, 220.0), 22.0);
        } else {
            let r = text(ui, pos2(x, 220.0), Align2::LEFT_CENTER, &asr_picker::gb(total), look::light(64.0), TEXT);
            text(ui, pos2(r.right() + 10.0, 230.0), Align2::LEFT_CENTER, "GB", sans(24.0), DIM);
        }
        let gpu = self.detected.as_ref().and_then(|d| d.gpu.clone());
        let mut y = 272.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, y), vec2(240.0, 32.0))), |ui| {
            match &gpu {
                Some(g) => asr_picker::icon_chip(ui, "chip", g, GREEN, "karta graficzna"),
                None => asr_picker::icon_chip(ui, "chip", "CPU", AMBER, "bez GPU — wolniej; Whisper da radę, Cohere będzie się wlókł"),
            }
        });
        y += 42.0;
        // Cohere 2B + bramka w Ollamie (~3,7 GB) = na styk na 8 GB
        if rows.iter().any(|r| r.active && r.vram_gb >= 4.0) {
            ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, y), vec2(240.0, 32.0))), |ui| {
                asr_picker::icon_chip(ui, "warn", "VRAM", AMBER, "z bramką (~3,7 GB) będzie na styk przy 8 GB — jak się dławi, weź nano albo Whispera");
            });
        }
        if gfx::pill(ui, Rect::from_min_size(pos2(x, H - 92.0), vec2(64.0, 52.0)), "←", false, true).on_hover_text("Wstecz").clicked() {
            self.go(Screen::Modules);
        }
        if gfx::pill(ui, Rect::from_min_size(pos2(x + 76.0, H - 92.0), vec2(136.0, 52.0)), "→", true, !self.asr_active.is_empty()).on_hover_text("Dalej").clicked() {
            self.go(Screen::Mic);
        }
    }

    fn mic_ring(&self, ui: &egui::Ui, time: f32) {
        let c = pos2(650.0, 340.0);
        let lvl = self.mic.as_ref().map(|m| m.smooth).unwrap_or(0.0);
        let p = ui.painter();
        let n = 64;
        for i in 0..n {
            let ang = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let env = 0.55 + 0.45 * ((i as f32 * 0.37).sin() * (i as f32 * 0.11 + 1.2).cos()).abs();
            let wob = 0.6 + 0.4 * (time * 7.0 + i as f32 * 0.9).sin();
            let h = 6.0 + 36.0 * env * (0.12 + 0.88 * lvl * wob.max(0.2));
            let dir = vec2(ang.cos(), ang.sin());
            let k = ((i as f32 / n as f32 * std::f32::consts::TAU).sin() + 1.0) / 2.0;
            let col = if k > 0.5 { ACCENT } else { VIOLET };
            p.line_segment([c + dir * 142.0, c + dir * (142.0 + h)], Stroke::new(3.0, a(col, 0.35 + 0.5 * env)));
        }
    }

    fn mic_screen(&mut self, ui: &mut egui::Ui) {
        let name = if self.name.trim().is_empty() { "Wigner".to_owned() } else { self.name.trim().to_owned() };
        let g = ui.painter().layout(format!("„Hej, {name}”"), look::light(46.0), TEXT, 360.0);
        let gh = g.size().y;
        ui.painter().galley(pos2(64.0, 150.0), g, TEXT);
        let y = 150.0 + gh + 22.0;
        let Some(mic) = &mut self.mic else { return };
        if mic.heard {
            gfx::check(ui.painter(), pos2(76.0, y), 12.0);
            text(ui, pos2(98.0, y), Align2::LEFT_CENTER, &format!("hej {}", name.to_lowercase()), mono(13.0), DIM);
        } else {
            let k = 0.4 + 0.4 * (self.started.elapsed().as_secs_f32() * 3.0).sin().abs();
            ui.painter().circle_filled(pos2(76.0, y), 5.0, a(ACCENT, k));
        }
        if let Some(e) = &mic.error {
            text(ui, pos2(64.0, y + 32.0), Align2::LEFT_CENTER, e, sans(13.0), RED);
        }
        let mut pick = None;
        for (i, d) in mic.devices.iter().take(5).enumerate() {
            let r = Rect::from_min_size(pos2(64.0, y + 52.0 + i as f32 * 54.0), vec2(340.0, 46.0));
            let resp = ui.interact(r, ui.scope_id().with(("dev", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(d);
            let on = i == mic.current;
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(14), if on { a(ACCENT, 0.06) } else { look::FIELD });
            p.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, if on { a(ACCENT, 0.55) } else if resp.hovered() { gfx::LINE2 } else { LINE }), StrokeKind::Inside);
            p.circle_filled(pos2(r.left() + 20.0, r.center().y), 4.0, if on { ACCENT } else { Color32::from_rgb(58, 66, 96) });
            text(ui, pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, &clean_device(d), sans(14.0), TEXT);
            if resp.clicked() {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            mic.pick(i);
        }
        let skip = text(ui, pos2(540.0, H - 66.0), Align2::LEFT_CENTER, "pomiń", sans(14.0), ACCENT);
        let skip_clicked = ui.interact(skip.expand(10.0), ui.scope_id().with("skip"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        if gfx::pill(ui, Rect::from_min_size(pos2(668.0, H - 92.0), vec2(100.0, 52.0)), "Wstecz", false, true).clicked() {
            self.go(Screen::Hearing);
        }
        if gfx::pill(ui, Rect::from_min_size(pos2(780.0, H - 92.0), vec2(140.0, 52.0)), "Instaluj", true, true).clicked() || skip_clicked {
            if skip_clicked {
                self.mic = None;
            }
            self.install();
        }
    }

    fn ring(&self, ui: &egui::Ui, p: f32) {
        let c = pos2(268.0, 340.0);
        let r = 214.0;
        let painter = ui.painter();
        painter.circle_stroke(c, r, Stroke::new(2.0, Color32::from_rgb(22, 26, 38)));
        let n = (p * 240.0).ceil() as usize;
        if n >= 1 {
            let pts: Vec<Pos2> = (0..=n).map(|i| {
                let t = (i as f32 / 240.0).min(p) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                c + vec2(t.cos(), t.sin()) * r
            }).collect();
            for (i, w) in pts.windows(2).enumerate() {
                let k = i as f32 / 240.0;
                painter.line_segment([w[0], w[1]], Stroke::new(2.5, gfx::lerp(ACCENT, VIOLET, k)));
            }
        }
        let t = p * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let head = c + vec2(t.cos(), t.sin()) * r;
        painter.circle_filled(head, 12.0, a(ACCENT, 0.25));
        painter.circle_filled(head, 5.0, TEXT);
    }

    fn install_screen(&mut self, ui: &mut egui::Ui, p: f32) {
        let Some(job) = &self.job else { return };
        let (rows, finished, error, log) = {
            let g = job.progress.lock().unwrap();
            (g.rows.clone(), g.finished, g.error.clone(), g.log.clone())
        };
        let active = rows.iter().find(|r| r.state == RowState::Active).map(|r| r.module);
        let x = 548.0;
        let line = if finished { "Już jestem".to_owned() } else if error.is_some() { "Coś mi przerwało".to_owned() } else { active.map(|m| m.line()).unwrap_or("Zbieram się w sobie").to_owned() };
        let g = ui.painter().layout(line, look::light(34.0), TEXT, 340.0);
        let rect = Rect::from_min_size(pos2(x, 108.0), g.size());
        let last_row = g.rows.last().map(|r| r.rect().right()).unwrap_or(0.0);
        ui.painter().galley(rect.min, g, TEXT);
        if !finished && error.is_none() {
            text(ui, pos2(x + last_row + 2.0, rect.bottom() - 8.0), Align2::LEFT_BOTTOM, "…", look::light(34.0), ACCENT);
        }
        // procent + czas
        let y = rect.bottom() + 96.0;
        let pr = text(ui, pos2(x, y), Align2::LEFT_BOTTOM, &format!("{}", (p * 100.0).floor() as i32), look::light(76.0), TEXT);
        let pc = text(ui, pos2(pr.right() + 2.0, y - 8.0), Align2::LEFT_BOTTOM, "%", sans(30.0), DIM);
        if !finished && error.is_none() && self.rate > 0.0005 {
            let total: f32 = rows.iter().map(|r| r.weight).sum();
            let secs = ((1.0 - p) * total / self.rate) as i32;
            let eta = if secs >= 60 { format!("≈ {} min {} s", secs / 60, secs % 60) } else { format!("≈ {secs} s") };
            text(ui, pos2(pc.right() + 14.0, y - 12.0), Align2::LEFT_BOTTOM, &eta, sans(14.0), DIM);
        }
        // wiersze modułów
        let mut ry = y + 34.0;
        for row in &rows {
            let (fg, state, scol) = match &row.state {
                RowState::Done => (TEXT, String::new(), GREEN),
                RowState::Active => (TEXT, format!("{} / {}", gb(row.frac * row.module.gb()), gb(row.module.gb())), TEXT2),
                RowState::Waiting => (FAINT, String::new(), FAINT),
                RowState::Failed(_) => (RED, "błąd".into(), RED),
            };
            text(ui, pos2(x, ry), Align2::LEFT_CENTER, row.module.name(), sans(14.0), fg);
            let bar = Rect::from_min_size(pos2(x + 110.0, ry - 2.0), vec2(152.0, 4.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), Color32::from_rgb(22, 26, 38));
            let f = if row.state == RowState::Done { 1.0 } else { row.frac };
            if f > 0.0 {
                let fill = Rect::from_min_size(bar.min, vec2(bar.width() * f, 4.0));
                let col = if row.state == RowState::Done { GREEN } else if matches!(row.state, RowState::Failed(_)) { RED } else { ACCENT };
                if row.state == RowState::Active {
                    ui.painter().rect_filled(fill.expand(2.0), CornerRadius::same(4), a(ACCENT, 0.18));
                }
                ui.painter().rect_filled(fill, CornerRadius::same(2), col);
            }
            if row.state == RowState::Active {
                // przebiegający błysk
                let ph = (self.started.elapsed().as_secs_f32() / 1.6).fract();
                let sx = bar.left() + (ph * 1.4 - 0.2) * bar.width();
                let sh = Rect::from_min_max(pos2(sx.max(bar.left()), bar.top()), pos2((sx + 40.0).min(bar.right()), bar.bottom()));
                if sh.width() > 0.0 {
                    ui.painter().rect_filled(sh, CornerRadius::same(2), a(TEXT, 0.35));
                }
            }
            if row.state == RowState::Done {
                gfx::check(ui.painter(), pos2(x + 352.0, ry), 8.0);
            } else {
                text(ui, pos2(x + 360.0, ry), Align2::RIGHT_CENTER, &state, sans(12.0), scol);
            }
            ry += 30.0;
        }
        // błąd
        if let Some(e) = &error {
            let g = ui.painter().layout(e.clone(), sans(13.0), RED, 360.0);
            ui.painter().galley(pos2(x, ry + 6.0), g, RED);
        }
        // przyciski
        let by = H - 88.0;
        if finished {
            if gfx::pill(ui, Rect::from_min_size(pos2(x, by), vec2(360.0, 52.0)), "Dalej", true, true).clicked() {
                self.on_top = false;
                self.go(Screen::Done);
            }
        } else if error.is_some() {
            if let Some(log) = log {
                let l = text(ui, pos2(x, by + 26.0), Align2::LEFT_CENTER, "log", sans(14.0), ACCENT);
                if ui.interact(l.expand(10.0), ui.scope_id().with("log"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    let _ = std::process::Command::new("notepad").arg(&log).spawn();
                }
            }
            if gfx::pill(ui, Rect::from_min_size(pos2(x + 120.0, by), vec2(100.0, 52.0)), "Wstecz", false, true).clicked() {
                self.job = None;
                self.redetect();
                self.go(Screen::Modules);
            }
            if gfx::pill(ui, Rect::from_min_size(pos2(x + 232.0, by), vec2(128.0, 52.0)), "Ponów", true, true).clicked() {
                // świeże wykrycie (co już stoi, pomijamy) i jeszcze raz
                let det = steps::detect(&self.root);
                self.detected = Some(det);
                self.install();
            }
        } else if gfx::pill(ui, Rect::from_min_size(pos2(x + 250.0, by), vec2(110.0, 48.0)), "Anuluj", false, true).clicked() {
            job.stop();
        }
    }

    fn done_screen(&mut self, ui: &mut egui::Ui) {
        let name = if self.name.trim().is_empty() { "Wigner".to_owned() } else { self.name.trim().to_owned() };
        let g = ui.painter().layout_no_wrap(format!("Cześć, jestem {name}."), sans(20.0), TEXT);
        let r = Rect::from_center_size(pos2(W / 2.0, 410.0), g.size() + vec2(40.0, 24.0));
        ui.painter().rect_filled(r, CornerRadius::same(14), Color32::from_black_alpha(140));
        ui.painter().galley(r.center() - g.size() / 2.0, g, TEXT);

        // opcje
        let opts: [(&str, bool); 3] = [("Z Windows", self.autostart), ("Na pulpicie", self.cloud), ("Na wierzchu", self.on_top)];
        let widths: Vec<f32> = opts.iter().map(|(l, _)| ui.painter().layout_no_wrap((*l).into(), sans(14.0), TEXT).size().x + 62.0).collect();
        let total = widths.iter().sum::<f32>() + 10.0 * 2.0;
        let mut x = W / 2.0 - total / 2.0;
        let mut flip = None;
        for (i, ((label, on), w)) in opts.iter().zip(&widths).enumerate() {
            let r = Rect::from_min_size(pos2(x, 466.0), vec2(*w, 44.0));
            let resp = ui.interact(r, ui.scope_id().with(("opt", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(22), if *on { a(ACCENT, 0.07) } else { look::FIELD });
            p.rect_stroke(r, CornerRadius::same(22), Stroke::new(1.0, if *on { a(ACCENT, 0.5) } else if resp.hovered() { gfx::LINE2 } else { LINE }), StrokeKind::Inside);
            let b = Rect::from_center_size(pos2(r.left() + 23.0, r.center().y), vec2(18.0, 18.0));
            if *on {
                p.rect_filled(b, CornerRadius::same(6), ACCENT);
                p.add(egui::Shape::line(vec![b.center() + vec2(-4.0, 0.3), b.center() + vec2(-1.2, 3.0), b.center() + vec2(4.0, -3.0)], Stroke::new(2.0, BG)));
            } else {
                p.rect_stroke(b, CornerRadius::same(6), Stroke::new(1.5, Color32::from_rgb(58, 66, 96)), StrokeKind::Inside);
            }
            text(ui, pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, label, sans(14.0), if *on { TEXT } else { DIM });
            if resp.clicked() {
                flip = Some(i);
            }
            x += w + 10.0;
        }
        match flip {
            Some(0) => self.autostart = !self.autostart,
            Some(1) => self.cloud = !self.cloud,
            Some(2) => self.on_top = !self.on_top,
            _ => {}
        }
        if let Some(e) = &self.finish_err {
            text(ui, pos2(W / 2.0, 530.0), Align2::CENTER_CENTER, e, sans(13.0), RED);
        }
        let settings = gfx::pill(ui, Rect::from_min_size(pos2(W / 2.0 - 162.0, 548.0), vec2(140.0, 54.0)), "Ustawienia", false, true).clicked();
        let go = gfx::pill(ui, Rect::from_min_size(pos2(W / 2.0 - 10.0, 548.0), vec2(172.0, 54.0)), "Zaczynamy", true, true).clicked();
        if settings || go {
            let r = steps::finish(&self.root, self.autostart, self.cloud, self.on_top, self.voice).and_then(|_| steps::launch(&self.root, self.voice, settings));
            match r {
                Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.finish_err = Some(e),
            }
        }
    }
}

// ------------------------------------------------------------------------------------ drobiazgi

fn short_path(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    if s.chars().count() > 30 {
        let tail: String = s.chars().rev().take(27).collect::<Vec<_>>().into_iter().rev().collect();
        format!("…{tail}")
    } else {
        s
    }
}

/// „Mikrofon (Realtek(R) Audio)” → bez technicznych dopisków w nawiasie, jeśli zostaje coś sensownego.
fn clean_device(d: &str) -> String {
    // „Mikrofon (RadioVoice Virtual Audio)” → „RadioVoice Virtual Audio”
    let inner = match (d.find('('), d.rfind(')')) {
        (Some(a), Some(b)) if b > a + 1 => d[a + 1..b].trim(),
        (Some(a), None) => d[a + 1..].trim(),
        _ => d.trim(),
    };
    let inner = if inner.is_empty() { d } else { inner };
    if inner.chars().count() > 32 {
        format!("{}…", inner.chars().take(31).collect::<String>().trim_end())
    } else {
        inner.to_owned()
    }
}

fn pencil(p: &egui::Painter, c: Pos2, col: Color32) {
    let st = Stroke::new(1.4, col);
    let s = 9.0;
    let a1 = c + vec2(-s, s);
    let b = c + vec2(s * 0.7, -s * 0.7);
    let n = vec2(0.32, 0.32) * s;
    p.line_segment([a1 + vec2(n.x, 0.0), b + vec2(n.x, 0.0)], st);
    p.line_segment([a1 + vec2(0.0, -n.y), b + vec2(0.0, -n.y)], st);
    p.line_segment([a1, a1 + vec2(n.x, 0.0)], st);
    p.line_segment([a1, a1 + vec2(0.0, -n.y)], st);
}

fn folder_icon(p: &egui::Painter, c: Pos2, col: Color32) {
    let st = Stroke::new(1.3, col);
    let o = c + vec2(-7.0, -5.0);
    p.add(egui::Shape::closed_line(
        vec![o, o + vec2(5.0, 0.0), o + vec2(6.5, 1.8), o + vec2(14.0, 1.8), o + vec2(14.0, 10.5), o + vec2(0.0, 10.5)],
        st,
    ));
}
