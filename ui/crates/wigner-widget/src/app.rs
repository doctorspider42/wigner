use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Color32, ViewportCommand, ViewportId};
use wigner_cloud::egui_glue;
use wigner_cloud::{assistant, CloudSettings, Director, Mood};
use wigner_proto::{now_unix, AssistantModel, ClientMsg, Command, Commander};

use crate::look;
use crate::prefs::{Layer, Prefs};
use crate::tray::{Tray, TrayAction};

const PREFS_VIEWPORT: &str = "wigner-prefs";

/// Co pokazuje kula w preferencjach: to, co chmura na pulpicie, pokaz wszystkich stanów po kolei,
/// albo jeden stan na sztywno — żeby obejrzeć styl „jak myśli / mówi”, zanim się go wybierze.
#[derive(Clone, Copy, PartialEq)]
enum PreviewMode {
    Live,
    Show,
    Fixed(Mood),
}

/// Pokaz: (nastrój, podpis, ile sekund). „Rozumie” (Whisper + bramka) jest krótkim przejściem do „myśli”.
const SHOW: [(Mood, &str, f32); 5] = [
    (Mood::Idle, "czeka", 4.0),
    (Mood::Hearing, "słucha", 3.0),
    (Mood::Pondering, "rozumie", 1.5),
    (Mood::Thinking, "myśli", 3.5),
    (Mood::Speaking, "mówi", 5.5),
];
/// Rytm panelu preferencji (podgląd chmury); wejście (mysz, klawisze) i tak przerysowuje od razu.
const PREFS_FRAME_MS: u64 = 33;
/// Promień „chwytliwej” części chmury jako ułamek boku kwadratu.
const CLOUD_GRAB_RADIUS: f32 = 0.34;

/// Okno widgetu (chmura) + panel preferencji jako osobny, odroczony viewport z własnym rytmem.
/// Stan jest współdzielony (`Arc<Mutex>`), bo panel rysuje się w swoim callbacku, niezależnie
/// od chmury — dzięki temu 120 FPS chmury nie każe przerysowywać całego panelu 120×/s.
/// Tray (nie `Send`) zostaje tutaj.
pub struct WidgetApp {
    st: Arc<Mutex<State>>,
    tray: Option<Tray>,
}

pub struct State {
    prefs: Prefs,
    saved: Prefs,
    changed_at: Instant,
    /// Co ostatnio wysłaliśmy do okna (żeby nie spamować komendami co klatkę).
    applied: Option<Prefs>,
    placed: bool,

    rx: Receiver<ClientMsg>,
    commander: Commander,
    model: AssistantModel,
    director: Director,
    last_frame: Instant,
    tray_error: Option<String>,

    prefs_open: bool,
    name_edit: String,
    name_dirty: bool,
    cmd_status: Option<(f64, Result<String, String>)>,
    rem_time: String,
    rem_text: String,
    rem_repeat: usize,
    integ_open: bool,
    /// Podstrona „Kontekst”: sytuacja od mózgu + profil (o mnie / styl).
    ctx_open: bool,
    prof_about: String,
    prof_style: String,
    prof_dirty: bool,
    integ_sel: IntegSel,
    form: IntegForm,
    form_err_since: f64,
    confirm_remove: bool,
    /// Napis: tekst + kiedy przestał być mówiony (do wygaszania).
    subtitle: Option<(String, Option<f64>)>,
    started: Instant,
    win: crate::zorder::WinTweaks,
    applied_through: Option<bool>,
    hover_cloud: bool,
    dragging: bool,
    screenshot: Option<(std::path::PathBuf, f32)>,
    /// GPU egui-wgpu — do drugiej, podglądowej chmury w preferencjach.
    render_state: Option<eframe::egui_wgpu::RenderState>,
    /// Ostatnia klatka reżysera chmury (podgląd w preferencjach rusza się tak samo).
    cloud_frame: Option<wigner_cloud::CloudFrame>,
    /// Do kiedy (unix s) asystent liczy się jako „zajęty” — tryb na wierzchu „gdy działa”.
    busy_until: f64,
    /// Warstwa faktycznie wysłana do okna.
    applied_layer: Option<Layer>,
    /// Bieżący odstęp klatek [ms] — współdzielony z wątkiem klienta, żeby wiadomości z magistrali
    /// (poziom mikrofonu leci ~15×/s) nie dokładały klatek ponad limit.
    frame_ms: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Chmurę w całości zasłania inne okno — nie rysujemy.
    occluded: bool,
    last_occlusion_check: Instant,
    /// Ostatnie malowanie chmury na pulpicie / podglądu — każdy renderer liczy własne dt.
    root_painted: Instant,
    preview_painted: Instant,
    /// Podgląd w preferencjach ma własnego reżysera (udawany nastrój), chmura na pulpicie — swojego.
    preview_mode: PreviewMode,
    preview_dir: Director,
    preview_stage: usize,
    preview_stage_t: f32,
    updater: crate::update::Updater,
    /// Zdarzenie „pokaż preferencje” od drugiej instancji (Alt+Space → Wigner, gdy już chodzi).
    prefs_signal: usize,
}

impl WidgetApp {
    pub fn new(cc: &eframe::CreationContext<'_>, prefs: Prefs, open_prefs: bool, screenshot: Option<(std::path::PathBuf, f32)>) -> Self {
        let (tray, tray_error) = match Tray::new(&cc.egui_ctx, prefs.visible, prefs.locked) {
            Ok(t) => (Some(t), None),
            Err(e) => (None, Some(e)),
        };
        let st = State::new(cc, prefs, open_prefs, screenshot, tray_error);
        Self { st: Arc::new(Mutex::new(st)), tray }
    }

    /// Panel preferencji: odroczony viewport — rysuje się sam, gdy trzeba (wejście, zmiana)
    /// i ~30×/s dla podglądu chmury, niezależnie od FPS chmury na pulpicie.
    fn prefs_window(&self, ctx: &egui::Context) {
        let builder = egui::ViewportBuilder::default()
            .with_title("Wigner")
            .with_inner_size([960.0, 760.0])
            .with_min_inner_size([380.0, 480.0]);
        let st = self.st.clone();
        ctx.show_viewport_deferred(ViewportId::from_hash_of(PREFS_VIEWPORT), builder, move |ui, _class| {
            let Ok(mut s) = st.lock() else { return };
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                s.prefs_open = false;
                ui.ctx().request_repaint_of(ViewportId::ROOT);
            }
            s.tick();
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(look::BG))
                .show(ui, |ui| s.prefs_ui(ui));
            let ctx = ui.ctx().clone();
            s.take_screenshot(&ctx);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(PREFS_FRAME_MS));
        });
    }
}

impl State {
    fn new(cc: &eframe::CreationContext<'_>, prefs: Prefs, open_prefs: bool, screenshot: Option<(std::path::PathBuf, f32)>, tray_error: Option<String>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let frame_ms = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(33));
        let fm = frame_ms.clone();
        // nie „rysuj natychmiast”, tylko „najpóźniej przy następnej klatce” — egui bierze najbliższy termin,
        // więc wiadomości nie zwiększają FPS, a przy zwolnionym tempie budzą najwyżej z jego opóźnieniem
        let (rx, commander) = wigner_proto::spawn(prefs.addr.clone(), move || {
            ctx.request_repaint_after(std::time::Duration::from_millis(fm.load(std::sync::atomic::Ordering::Relaxed) as u64))
        });
        if let Some(rs) = cc.wgpu_render_state.as_ref() {
            egui_glue::install(rs, &cloud_settings(&prefs));
        }
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        look::install_fonts(&cc.egui_ctx);
        look::install_style(&cc.egui_ctx);
        Self {
            saved: prefs.clone(),
            prefs,
            changed_at: Instant::now(),
            applied: None,
            placed: false,
            rx,
            commander,
            model: AssistantModel::default(),
            director: Director::default(),
            last_frame: Instant::now(),
            tray_error,
            prefs_open: open_prefs,
            name_edit: String::new(),
            name_dirty: false,
            cmd_status: None,
            rem_time: "18:00".into(),
            rem_text: String::new(),
            rem_repeat: 0,
            integ_open: false,
            ctx_open: false,
            prof_about: String::new(),
            prof_style: String::new(),
            prof_dirty: false,
            integ_sel: IntegSel::Gallery,
            form: IntegForm::default(),
            form_err_since: 0.0,
            confirm_remove: false,
            subtitle: None,
            started: Instant::now(),
            win: Default::default(),
            applied_through: None,
            hover_cloud: false,
            dragging: false,
            screenshot,
            render_state: cc.wgpu_render_state.clone(),
            cloud_frame: None,
            busy_until: 0.0,
            applied_layer: None,
            frame_ms,
            occluded: false,
            last_occlusion_check: Instant::now(),
            root_painted: Instant::now(),
            preview_painted: Instant::now(),
            // WIGNER_PREVIEW=czeka|słucha|myśli|mówi|żywo — do zrzutów ekranu w konkretnym stanie
            preview_mode: match std::env::var("WIGNER_PREVIEW").as_deref() {
                Ok("czeka") => PreviewMode::Fixed(Mood::Idle),
                Ok("słucha") | Ok("slucha") => PreviewMode::Fixed(Mood::Hearing),
                Ok("myśli") | Ok("mysli") => PreviewMode::Fixed(Mood::Thinking),
                Ok("mówi") | Ok("mowi") => PreviewMode::Fixed(Mood::Speaking),
                Ok("żywo") | Ok("zywo") => PreviewMode::Live,
                _ => PreviewMode::Show,
            },
            preview_dir: Director::default(),
            preview_stage: 0,
            preview_stage_t: 0.0,
            updater: crate::update::Updater::new(),
            prefs_signal: crate::prefs_event(),
        }
    }

    fn send(&mut self, cmd: Command, what: &str) {
        let r = self.commander.send(&cmd).map(|_| format!("wysłano: {what}"));
        self.cmd_status = Some((now_unix(), r));
    }

    /// Warstwa okna teraz (tryb „gdy działa” zależy od nastroju asystenta).
    fn layer_now(&self) -> Layer {
        self.prefs.layer.effective(now_unix() < self.busy_until)
    }

    /// Wysyła do okna tylko to, co się zmieniło w preferencjach.
    fn apply_window(&mut self, ctx: &egui::Context) {
        let cmd = |c| ctx.send_viewport_cmd_to(ViewportId::ROOT, c);
        let layer = self.layer_now();
        if self.applied_layer != Some(layer) {
            cmd(ViewportCommand::WindowLevel(layer.level()));
            self.applied_layer = Some(layer);
        }
        let p = &self.prefs;
        let a = self.applied.as_ref();
        if a.is_none_or(|a| a.window_size() != p.window_size()) {
            cmd(ViewportCommand::InnerSize(p.window_size().into()));
        }
        self.applied = Some(p.clone());
    }

    fn handle_tray(&mut self, ctx: &egui::Context, tray: Option<&Tray>) {
        let Some(tray) = tray else { return };
        for a in tray.poll() {
            match a {
                TrayAction::Prefs => self.prefs_open = true,
                TrayAction::ToggleVisible => self.prefs.visible = !self.prefs.visible,
                TrayAction::ToggleLocked => self.prefs.locked = !self.prefs.locked,
                TrayAction::Debug => {
                    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("wigner-debug.exe")));
                    let r = match exe {
                        Some(e) if e.exists() => std::process::Command::new(e).spawn().map(|_| ()).map_err(|e| e.to_string()),
                        _ => Err("nie ma wigner-debug.exe obok widgetu (cargo build --release -p wigner-debug)".into()),
                    };
                    if let Err(e) = r {
                        self.cmd_status = Some((now_unix(), Err(e)));
                        self.prefs_open = true;
                    }
                }
                TrayAction::Quit => {
                    // razem z widgetem kończy się cały Wigner (asystent sprząta resztę stosu)
                    let _ = self.commander.send(&Command::Shutdown);
                    let _ = self.prefs.save();
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                }
            }
        }
        // checkboxy w menu mają odzwierciedlać stan (mógł się zmienić w preferencjach)
        tray.set_checks(self.prefs.visible, self.prefs.locked);
    }

    fn autosave(&mut self) {
        if self.prefs != self.saved {
            if self.changed_at.elapsed().as_secs_f32() > 0.8 {
                if let Err(e) = self.prefs.save() {
                    log::warn!("nie zapisałem preferencji: {e}");
                }
                self.saved = self.prefs.clone();
            }
        } else {
            self.changed_at = Instant::now();
        }
    }

    // ------------------------------------------------------------------ chmura

    /// Wiadomości od asystenta + krok reżysera. Wołane z obu okien (chmura i panel) — czas się
    /// nie dubluje, bo dt liczymy od ostatniego wywołania.
    fn tick(&mut self) -> wigner_cloud::CloudFrame {
        while let Ok(msg) = self.rx.try_recv() {
            self.model.apply(msg);
        }
        let fresh = self.model.take_fresh();
        assistant::react(&mut self.director, &fresh);
        let dt = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        let mood = assistant::mood_from(&self.model);
        let audio = assistant::audio_from(&self.model, mood);
        let frame = self.director.step(dt, mood, audio);
        self.cloud_frame = Some(frame);
        frame
    }

    fn cloud(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        let side = full.width();
        let cloud_rect = egui::Rect::from_min_size(full.min, egui::vec2(side, side));

        let mut frame = self.tick();
        frame.dt = self.root_painted.elapsed().as_secs_f32();
        self.root_painted = Instant::now();
        if self.prefs.visible && !self.occluded {
            egui_glue::paint(ui, cloud_rect, frame, &cloud_settings(&self.prefs));
        }

        // debug: ile trwała ostatnia odpowiedź i co było wolne — u góry kwadratu z chmurą, 20 s
        if self.prefs.debug_timing && self.prefs.visible {
            if let Some(l) = self.model.latency.back().filter(|l| now_unix() - l.t < 20.0) {
                let mut job = egui::text::LayoutJob::default();
                let font = egui::FontId::monospace((side * 0.038).clamp(10.0, 15.0));
                let fmt = |c: Color32| egui::TextFormat { font_id: font.clone(), color: c, ..Default::default() };
                job.append(&format!("⏱ {:.1} s", l.total_s), 0.0, fmt(total_color(l.total_s)));
                for s in l.stages.iter().filter(|s| s.name != "cisza" && s.s >= 0.05) {
                    job.append(&format!("  {} {:.1}", s.name, s.s), 0.0, fmt(if s.slow { look::RED } else { look::DIM }));
                }
                job.wrap.max_width = side - 24.0;
                job.halign = egui::Align::Center;
                let galley = ui.painter().layout_job(job);
                let pos = egui::pos2(cloud_rect.center().x, cloud_rect.top() + 10.0);
                ui.painter().rect_filled(galley.rect.translate(pos.to_vec2()).expand(5.0), 6.0, Color32::from_black_alpha(150));
                ui.painter().galley(pos, galley, Color32::WHITE);
            }
        }

        // napisy
        if self.prefs.subtitles && self.prefs.visible {
            match (&self.model.speaking_text, &mut self.subtitle) {
                (Some(t), _) => self.subtitle = Some((t.clone(), None)),
                (None, Some((_, end @ None))) => *end = Some(now_unix()),
                _ => {}
            }
            if let Some((text, end)) = &self.subtitle {
                let age = end.map(|e| now_unix() - e).unwrap_or(0.0);
                let alpha = (1.0 - age / 2.5).clamp(0.0, 1.0) as f32;
                if alpha <= 0.0 {
                    self.subtitle = None;
                } else {
                    let r = egui::Rect::from_min_max(egui::pos2(full.left() + 8.0, cloud_rect.bottom() - side * 0.04), full.max - egui::vec2(8.0, 4.0));
                    let font = egui::FontId::proportional((side * 0.05).clamp(12.0, 22.0));
                    let galley = ui.painter().layout(text.clone(), font, Color32::WHITE.gamma_multiply(alpha), r.width());
                    let pos = egui::pos2(r.center().x - galley.size().x / 2.0, r.top());
                    let bg = egui::Rect::from_min_size(pos, galley.size()).expand(6.0);
                    ui.painter().rect_filled(bg, 8.0, Color32::from_black_alpha((140.0 * alpha) as u8));
                    ui.painter().galley(pos, galley, Color32::WHITE);
                }
            }
        }

        // chwyć za chmurę i przeciągnij — bez ramek i napisów; okno łapie mysz tylko nad chmurą
        if self.hover_cloud {
            let grab = egui::Rect::from_center_size(cloud_rect.center(), egui::Vec2::splat(side * CLOUD_GRAB_RADIUS * 2.0));
            let resp = ui.interact(grab, ui.scope_id().with("drag"), egui::Sense::click_and_drag());
            if resp.drag_started() {
                self.dragging = true;
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            if !ui.ctx().input(|i| i.pointer.primary_down()) {
                self.dragging = false;
            }
            if resp.secondary_clicked() || resp.double_clicked() {
                self.prefs_open = true;
            }
            ui.ctx().set_cursor_icon(if self.dragging { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        } else {
            self.dragging = false;
        }
        if !self.prefs.locked && self.prefs.visible {
            if let Some(r) = ui.ctx().input(|i| i.viewport().outer_rect) {
                let p = [r.min.x.round(), r.min.y.round()];
                if self.prefs.pos != Some(p) && self.placed {
                    self.prefs.pos = Some(p);
                }
            }
        }
    }

    fn place_initially(&mut self, ctx: &egui::Context) {
        if self.placed {
            return;
        }
        let pos = match self.prefs.pos {
            Some(p) => egui::pos2(p[0], p[1]),
            None => {
                let Some(m) = ctx.input(|i| i.viewport().monitor_size) else { return };
                let [w, h] = self.prefs.window_size();
                egui::pos2(m.x - w - 24.0, m.y - h - 64.0) // nad paskiem zadań
            }
        };
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::OuterPosition(pos));
        self.placed = true;
    }

    // ------------------------------------------------------------------ preferencje („2099”)

    fn prefs_ui(&mut self, ui: &mut egui::Ui) {
        let _p = crate::prof::span("prefs_ui");
        if self.integ_open {
            self.integrations_ui(ui);
            return;
        }
        if self.ctx_open {
            self.context_ui(ui);
            return;
        }
        let wide = ui.available_width() >= 760.0;
        if wide {
            let full = ui.available_rect_before_wrap();
            let left = egui::Rect::from_min_size(full.min, egui::vec2(380.0, full.height()));
            let right = egui::Rect::from_min_max(egui::pos2(full.min.x + 380.0, full.min.y), full.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Center)), |ui| {
                let _p = crate::prof::span("hero");
                if self.prefs.debug_timing {
                    // tryb debug: mniejsza kula, pod nią rozkład opóźnień — zawsze na widoku obok ustawień
                    ui.add_space(24.0);
                    self.hero_ui(ui, 190.0);
                    ui.add_space(14.0);
                    egui::ScrollArea::vertical().id_salt("latency").auto_shrink([false, false]).show(ui, |ui| {
                        egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 20, top: 0, bottom: 20 }).show(ui, |ui| {
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                look::section(ui, "czasy etapów");
                                ui.add_space(4.0);
                                latency_panel(ui, &self.model);
                            });
                        });
                    });
                } else {
                    ui.add_space(((full.height() - 470.0) / 2.0).max(24.0));
                    self.hero_ui(ui, 280.0);
                }
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin { left: 8, right: 48, top: 44, bottom: 40 })
                        .show(ui, |ui| { let _p = crate::prof::span("controls"); self.controls_ui(ui, true) });
                });
            });
        } else {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    self.hero_ui(ui, 170.0);
                });
                if self.prefs.debug_timing {
                    egui::Frame::new().inner_margin(egui::Margin { left: 30, right: 30, top: 14, bottom: 0 }).show(ui, |ui| {
                        look::section(ui, "czasy etapów");
                        ui.add_space(4.0);
                        latency_panel(ui, &self.model);
                    });
                }
                egui::Frame::new()
                    .inner_margin(egui::Margin { left: 30, right: 30, top: 18, bottom: 32 })
                    .show(ui, |ui| self.controls_ui(ui, false));
            });
        }
    }

    /// Kula, imię (edytowane w miejscu) i mikrofon.
    /// Klatka dla kuli w preferencjach: na żywo (jak pulpit) albo z udawanego nastroju.
    fn preview_frame(&mut self, dt: f32) -> Option<wigner_cloud::CloudFrame> {
        let mood = match self.preview_mode {
            PreviewMode::Live => return self.cloud_frame,
            PreviewMode::Fixed(m) => m,
            PreviewMode::Show => {
                self.preview_stage_t += dt;
                if self.preview_stage_t >= SHOW[self.preview_stage].2 {
                    let leaving = SHOW[self.preview_stage].0;
                    self.preview_stage = (self.preview_stage + 1) % SHOW.len();
                    self.preview_stage_t = 0.0;
                    // te same kopnięcia co na żywo: ktoś zaczął mówić, bramka puściła, odpowiedź skończona
                    match (leaving, SHOW[self.preview_stage].0) {
                        (_, Mood::Hearing) => self.preview_dir.kick(0.25),
                        (_, Mood::Thinking) => self.preview_dir.kick(0.8),
                        (Mood::Speaking, _) => self.preview_dir.kick(0.6),
                        _ => {}
                    }
                }
                SHOW[self.preview_stage].0
            }
        };
        let t = self.started.elapsed().as_secs_f32();
        // mówi: reżyser sam udaje obwiednię głosu; słucha: „ktoś mówi” do mikrofonu, ciszej
        let audio = match mood {
            Mood::Speaking => None,
            Mood::Hearing => Some(wigner_cloud::synth_speech(t * 0.9 + 3.0) * 0.6),
            _ => Some(0.0),
        };
        Some(self.preview_dir.step(dt, mood, audio))
    }

    /// Przełącznik pod kulą: pokaz / czeka / słucha / myśli / mówi / na żywo.
    fn preview_switch(&mut self, ui: &mut egui::Ui) {
        let opts: [(&str, PreviewMode); 6] = [
            ("pokaz", PreviewMode::Show),
            ("czeka", PreviewMode::Fixed(Mood::Idle)),
            ("słucha", PreviewMode::Fixed(Mood::Hearing)),
            ("myśli", PreviewMode::Fixed(Mood::Thinking)),
            ("mówi", PreviewMode::Fixed(Mood::Speaking)),
            ("na żywo", PreviewMode::Live),
        ];
        // w pokazie podświetlamy też stan, który właśnie leci
        let showing = SHOW[self.preview_stage].0;
        let font = egui::FontId::proportional(12.5);
        let galleys: Vec<_> = opts.iter().map(|(l, _)| ui.painter().layout_no_wrap((*l).to_owned(), font.clone(), look::TEXT)).collect();
        let gap = 14.0;
        let total: f32 = galleys.iter().map(|g| g.size().x).sum::<f32>() + gap * (opts.len() - 1) as f32;
        let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
        let mut x = row.center().x - total / 2.0;
        for ((label, mode), g) in opts.iter().zip(galleys) {
            let w = g.size().x;
            let rect = egui::Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(w, row.height()));
            let resp = ui.interact(rect, ui.scope_id().with(("preview", *label)), egui::Sense::click());
            let on = self.preview_mode == *mode;
            let live_stage = self.preview_mode == PreviewMode::Show && *mode == PreviewMode::Fixed(showing)
                || (self.preview_mode == PreviewMode::Show && showing == Mood::Pondering && *label == "myśli");
            let col = if on { look::ACCENT } else if live_stage { look::TEXT2 } else if resp.hovered() { look::DIM } else { look::FAINT };
            ui.painter().text(egui::pos2(x, row.center().y), egui::Align2::LEFT_CENTER, *label, font.clone(), col);
            if on || live_stage {
                let y = row.bottom() - 2.0;
                ui.painter().line_segment([egui::pos2(x, y), egui::pos2(x + w, y)], egui::Stroke::new(1.2, col));
            }
            if resp.clicked() && !on {
                self.preview_mode = *mode;
                self.preview_stage = 0;
                self.preview_stage_t = 0.0;
            }
            resp.on_hover_text(match mode {
                PreviewMode::Show => "podgląd przechodzi przez wszystkie stany po kolei",
                PreviewMode::Live => "podgląd = to, co teraz robi chmura na pulpicie",
                _ => "podgląd na sztywno w tym stanie",
            });
            x += w + gap;
        }
    }

    fn hero_ui(&mut self, ui: &mut egui::Ui, orb: f32) {
        let connected = self.model.connected.is_some();
        // podgląd = prawdziwa chmura z GPU (osobne cząstki, te same ustawienia i nastrój), nie atrapa
        let dt = self.preview_painted.elapsed().as_secs_f32().min(0.1);
        let preview = if self.render_state.is_some() { self.preview_frame(dt) } else { None };
        match (&self.render_state, preview) {
            (Some(rs), Some(frame)) => {
                let settings = cloud_settings(&self.prefs);
                if !egui_glue::has_slot(rs, 1) {
                    egui_glue::install_slot(rs, 1, &settings);
                }
                let (rect, _) = ui.allocate_exact_size(egui::vec2(orb, orb), egui::Sense::hover());
                let mut frame = frame;
                frame.dt = dt;
                self.preview_painted = Instant::now();
                egui_glue::paint_slot(ui, rect, frame, &settings, 1);
                self.preview_switch(ui);
            }
            _ => {
                let alive = connected && assistant::mood_from(&self.model) != Mood::Dormant;
                look::orb(ui, orb, self.started.elapsed().as_secs_f32(), alive);
            }
        }
        ui.add_space(18.0);

        let name = self.model.name.clone();
        if !self.name_dirty {
            self.name_edit = name.clone().unwrap_or_else(|| "Wigner".into());
        }
        let r = ui.add_enabled(
            connected,
            look::bare_edit(&mut self.name_edit, look::light(if orb > 200.0 { 40.0 } else { 32.0 }), 300.0, "imię")
                .align(egui::Align2::CENTER_CENTER)
                .char_limit(40),
        );
        if r.changed() {
            self.name_dirty = true;
        }
        let new = self.name_edit.trim().to_owned();
        if r.lost_focus() && self.name_dirty {
            if !new.is_empty() && name.as_deref() != Some(new.as_str()) {
                self.send(Command::SetName { name: new.clone() }, &format!("imię → {new}"));
            }
            self.name_dirty = false;
        }
        // wyraźnie edytowalne: linia pod spodem + ołówek (bez tego wyglądało jak zwykły napis)
        {
            let font = look::light(if orb > 200.0 { 40.0 } else { 32.0 });
            let shown = if self.name_edit.is_empty() { "imię".to_owned() } else { self.name_edit.clone() };
            let tw = ui.fonts_mut(|f| f.layout_no_wrap(shown, font, look::TEXT).size().x).min(r.rect.width());
            let focused = r.has_focus();
            let hot = focused || r.hovered();
            let y = r.rect.bottom() + 4.0;
            let cx = r.rect.center().x;
            let (x0, x1) = (cx - tw / 2.0 - 6.0, cx + tw / 2.0 + 6.0);
            let col = if focused { look::ACCENT } else if hot { look::DIM } else { look::LINE };
            ui.painter().line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], egui::Stroke::new(if focused { 1.5 } else { 1.0 }, col));
            if !focused && connected {
                // ołówek
                let c = egui::pos2(x1 + 14.0, r.rect.center().y + 2.0);
                let s = 7.0;
                let st = egui::Stroke::new(1.4, if hot { look::ACCENT } else { look::DIM });
                let p = ui.painter();
                let a = c + egui::vec2(-s, s);
                let b = c + egui::vec2(s * 0.7, -s * 0.7);
                let n = egui::vec2(0.32, 0.32) * s;
                p.line_segment([a + egui::vec2(n.x, 0.0), b + egui::vec2(n.x, 0.0)], st);
                p.line_segment([a + egui::vec2(0.0, -n.y), b + egui::vec2(0.0, -n.y)], st);
                p.line_segment([a, a + egui::vec2(n.x, 0.0)], st);
                p.line_segment([a, a + egui::vec2(0.0, -n.y)], st);
            }
            if r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            }
        }
        r.on_hover_text(if connected { "kliknij, żeby zmienić imię (Enter zapisuje) — na nie reaguje asystent" } else { "imię — zmiana po połączeniu z asystentem" });
        ui.add_space(16.0);

        // mikrofon: pigułka → menu z urządzeniami
        let devices = self.model.devices.clone();
        let current = self.model.current_device;
        let label = |idx: Option<i64>| match idx {
            None => "domyślny mikrofon".to_owned(),
            Some(i) => devices.iter().find(|d| d.index == i).map(|d| d.name.clone()).unwrap_or(format!("[{i}]")),
        };
        let short = {
            let l = label(current);
            let l = l.trim_start_matches("Mikrofon").trim().trim_start_matches('(').trim_end_matches(')').to_owned();
            if l.chars().count() > 34 { format!("{}…", l.chars().take(33).collect::<String>()) } else { l }
        };
        let pill = look::mic_pill(ui, if connected { &short } else { "brak połączenia z asystentem" }, connected);
        let mut picked = current;
        let mut refresh = false;
        egui::Popup::menu(&pill).show(|ui| {
            ui.set_min_width(300.0);
            ui.selectable_value(&mut picked, None, "domyślny systemowy");
            for d in &devices {
                ui.selectable_value(&mut picked, Some(d.index), format!("{}{}", d.name, if d.default { "  ★" } else { "" }));
            }
            ui.separator();
            if ui.button("odśwież listę").clicked() {
                refresh = true;
            }
        });
        if refresh {
            self.send(Command::ListDevices, "odśwież urządzenia");
        }
        if picked != current && self.model.devices_switchable {
            let l = label(picked);
            self.send(Command::SetDevice { index: picked }, &format!("mikrofon → {l}"));
        }
        ui.add_space(10.0);
        if let Some(e) = &self.tray_error {
            look::centered_small(ui, &format!("tray nie wstał: {e}"), look::RED);
        }
        if let Some((t, r)) = &self.cmd_status {
            if now_unix() - t < 4.0 {
                match r {
                    Ok(s) => look::centered_small(ui, &format!("✓ {}", s.trim_start_matches("wysłano: ")), look::FAINT),
                    Err(e) => look::centered_small(ui, &format!("✕ {e}"), look::RED),
                }
            }
        }
    }

    fn controls_ui(&mut self, ui: &mut egui::Ui, wide: bool) {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
        let gap = 26.0;

        // ---------------- mózg
        look::section(ui, "mózg");
        if let Some(b) = self.model.brain.clone() {
            let mut cmd = None;
            ui.horizontal_wrapped(|ui| {
                let kinds = ["claude", "codex"];
                let en: Vec<bool> = kinds.iter().map(|k| b.options.get(*k).is_some_and(|o| !o.is_empty())).collect();
                let sel = kinds.iter().position(|k| *k == b.brain).unwrap_or(0);
                if let Some(i) = look::segmented(ui, &["Claude", "Codex"], sel, &en) {
                    cmd = Some(Command::SetBrain { brain: kinds[i].into(), model: None, effort: None, thinking: None });
                }
                ui.add_space(4.0);
                for m in b.options.get(&b.brain).cloned().unwrap_or_default() {
                    let short = m.strip_prefix("gpt-6-").unwrap_or(&m).to_owned();
                    if look::text_choice(ui, &short, m == b.model).on_hover_text(&m).clicked() && m != b.model {
                        cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(m.clone()), effort: b.effort.clone(), thinking: None });
                    }
                }
                ui.add_space(6.0);
                let think = look::chip(ui, "✦", "myślenie", b.thinking, look::VIOLET)
                    .on_hover_text(if b.thinking { "dokładniej, ale wolniej" } else { "wyłączone: szybsza odpowiedź" });
                if think.clicked() {
                    cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(b.model.clone()), effort: b.effort.clone(), thinking: Some(!b.thinking) });
                }
            });
            let efforts = b.efforts.get(&b.brain).cloned().unwrap_or_default();
            if b.thinking && !efforts.is_empty() {
                ui.horizontal(|ui| {
                    for e in &efforts {
                        if look::text_choice(ui, e, b.effort.as_deref() == Some(e)).on_hover_text("wysiłek").clicked() {
                            cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(b.model.clone()), effort: Some(e.clone()), thinking: None });
                        }
                    }
                });
            }
            if let Some(c) = cmd {
                let what = human(&c);
                self.send(c, &what);
            }
        } else {
            ui.label(egui::RichText::new("czekam na asystenta").color(look::FAINT));
        }
        ui.add_space(gap);

        // ---------------- głos
        match self.model.voice.clone() {
            Some(v) if v.available => {
                let cur = v.voice.clone().unwrap_or_default();
                let gender = if cur.starts_with('M') { "męski" } else { "żeński" };
                look::section(ui, &format!("głos · {cur} {gender}"));
                let mut out = Vec::new();
                ui.horizontal(|ui| {
                    if let Some(pick) = look::voice_dots(ui, &v.voices, &cur) {
                        out.push(Command::SetVoice { voice: Some(pick), speed: None, steps: None });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if look::icon_button(ui, look::Icon::Play, 40.0, true).on_hover_text("posłuchaj").clicked() {
                            out.push(Command::PreviewVoice);
                        }
                    });
                });
                // Własna kopia wartości: trzymamy ją, dopóki asystent nie potwierdzi zmiany (albo 4 s),
                // inaczej suwak w chwili puszczenia myszy wracał do starej wartości i nic nie wysyłał.
                let id = ui.make_persistent_id("voice_sliders");
                let now = now_unix();
                let (mut speed, mut steps, mut at) = ui.data(|d| d.get_temp::<(f32, u32, f64)>(id)).unwrap_or((v.speed, v.steps, 0.0));
                let confirmed = (speed - v.speed).abs() < 0.001 && steps == v.steps;
                if now - at > 4.0 || (confirmed && !ui.ctx().input(|i| i.pointer.any_down())) {
                    (speed, steps) = (v.speed, v.steps);
                }
                let mut ts = look::lin(speed, 0.7, 2.0);
                let mut tq = look::lin(steps as f32, 5.0, 12.0);
                let (r1, r2) = two_cols(ui, wide, |ui| look::slider(ui, "tempo", "tempo", &mut ts, &format!("{speed:.2}×")),
                    |ui| look::slider(ui, "jakosc", "jakość", &mut tq, &format!("{steps}")));
                if r1.dragged() || r1.clicked() {
                    speed = (look::unlin(ts, 0.7, 2.0) * 20.0).round() / 20.0;
                    at = now;
                }
                if r2.dragged() || r2.clicked() {
                    steps = look::unlin(tq, 5.0, 12.0).round() as u32;
                    at = now;
                }
                if (r1.drag_stopped() || r1.clicked()) && (speed - v.speed).abs() > 0.001 {
                    out.push(Command::SetVoice { voice: None, speed: Some(speed), steps: None });
                    at = now;
                }
                if (r2.drag_stopped() || r2.clicked()) && steps != v.steps {
                    out.push(Command::SetVoice { voice: None, speed: None, steps: Some(steps) });
                    at = now;
                }
                ui.data_mut(|d| d.insert_temp(id, (speed, steps, at)));
                for c in out {
                    let what = human(&c);
                    self.send(c, &what);
                }
            }
            Some(v) => {
                look::section(ui, "głos");
                ui.label(egui::RichText::new(format!("{} — serwer głosu nie działa", v.engine)).color(look::FAINT));
            }
            None => {
                look::section(ui, "głos");
                ui.label(egui::RichText::new("czekam na asystenta").color(look::FAINT));
            }
        }
        ui.add_space(gap);

        // ---------------- chmura
        ui.horizontal(|ui| {
            look::section(ui, "chmura");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::icon_button(ui, look::Icon::Reset, 26.0, false).on_hover_text("ustawienia domyślne").clicked() {
                    let addr = self.prefs.addr.clone();
                    self.prefs = Prefs { addr, ..Prefs::default() };
                    self.placed = false;
                }
                if look::icon_button(ui, look::Icon::Corner, 26.0, false).on_hover_text("wróć do rogu ekranu").clicked() {
                    self.prefs.pos = None;
                    self.placed = false;
                }
            });
        });
        {
            let p = &mut self.prefs;
            let mut t_size = look::lin(p.size, 120.0, 900.0);
            let mut t_part = look::logn(p.particles as f32, 4096.0, 262_144.0);
            let mut t_bri = look::logn(p.brightness, 0.05, 2.0);
            let mut t_trail = look::lin(p.trail, 0.0, 0.95);
            let mut t_pt = look::logn(p.point_size, 0.004, 0.04);
            let mut t_spin = look::lin(p.spin, -1.0, 1.0);
            let (size, parts, bri, trail, pt, spin) = (p.size, p.particles, p.brightness, p.trail, p.point_size, p.spin);
            two_cols(ui, wide, |ui| look::slider(ui, "size", "wielkość", &mut t_size, &format!("{size:.0} px")).on_hover_text("wielkość efektu na pulpicie"),
                |ui| look::slider(ui, "parts", "cząstki", &mut t_part, &format!("{}k", parts / 1024)));
            two_cols(ui, wide, |ui| look::slider(ui, "bri", "jasność", &mut t_bri, &format!("{bri:.2}")),
                |ui| look::slider(ui, "trail", "smuga", &mut t_trail, &format!("{trail:.2}")));
            two_cols(ui, wide, |ui| look::slider(ui, "pt", "iskry", &mut t_pt, &format!("{:.1}", pt * 100.0)),
                |ui| look::slider(ui, "spin", "obrót", &mut t_spin, &format!("{spin:+.2}")));
            p.size = look::unlin(t_size, 120.0, 900.0).round();
            p.particles = (look::unlog(t_part, 4096.0, 262_144.0) / 1024.0).round() as u32 * 1024;
            p.brightness = look::unlog(t_bri, 0.05, 2.0);
            p.trail = look::unlin(t_trail, 0.0, 0.95);
            p.point_size = look::unlog(t_pt, 0.004, 0.04);
            p.spin = look::unlin(t_spin, -1.0, 1.0);
            // bez dryfu przy samym wyświetlaniu: zaokrąglenia nie mogą „zmieniać” preferencji co klatkę
            if (p.brightness - bri).abs() < 1e-4 { p.brightness = bri; }
            if (p.trail - trail).abs() < 1e-4 { p.trail = trail; }
            if (p.point_size - pt).abs() < 1e-6 { p.point_size = pt; }
            if (p.spin - spin).abs() < 1e-4 { p.spin = spin; }
            if p.particles.abs_diff(parts) < 1024 { p.particles = parts; }
            if (p.size - size).abs() < 0.5 { p.size = size; }
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let p = &mut self.prefs;
            for (i, name) in wigner_cloud::STYLES.iter().enumerate() {
                if look::chip(ui, "", name, p.style == i as u32, look::VIOLET).clicked() {
                    p.style = i as u32;
                }
            }
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            let p = &mut self.prefs;
            if look::chip(ui, "◉", "widoczna", p.visible, look::ACCENT).clicked() {
                p.visible = !p.visible;
            }
            if look::chip(ui, "CC", "napisy", p.subtitles, look::ACCENT).clicked() {
                p.subtitles = !p.subtitles;
            }
            if look::chip(ui, "◆", "przypnij", p.locked, look::ACCENT).on_hover_text("przypięta: klik przelatuje do pulpitu").clicked() {
                p.locked = !p.locked;
            }
        });
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new("na wierzchu").size(13.0).color(look::DIM));
            ui.add_space(8.0);
            let opts = [Layer::Desktop, Layer::Active, Layer::Top];
            let cur = match self.prefs.layer {
                Layer::Desktop | Layer::Normal => 0,
                Layer::Active => 1,
                Layer::Top => 2,
            };
            let r = look::segmented(ui, &["nigdy", "gdy myśli i mówi", "zawsze"], cur, &[true, true, true]);
            if let Some(i) = r {
                self.prefs.layer = opts[i];
            }
        });
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new("płynność").size(13.0).color(look::DIM))
                .on_hover_text("klatki na sekundę chmury: więcej = gładziej, ale więcej CPU");
            ui.add_space(8.0);
            let opts = [30u32, 60, 120, 240];
            let cur = opts.iter().position(|&f| f >= self.prefs.fps).unwrap_or(3);
            if let Some(i) = look::segmented(ui, &["30", "60", "120", "240"], cur, &[true; 4]) {
                self.prefs.fps = opts[i];
            }
        });
        ui.add_space(gap);

        // ---------------- MCP
        ui.horizontal(|ui| {
            look::section(ui, "integracje");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::icon_button(ui, look::Icon::Plus, 26.0, false).on_hover_text("dodaj / zarządzaj integracjami").clicked() {
                    self.open_integrations(IntegSel::Gallery);
                }
                if look::icon_button(ui, look::Icon::Refresh, 26.0, false).on_hover_text("przeczytaj data/mcp_servers.json od nowa").clicked() {
                    self.send(Command::ReloadMcp, "przeładuj MCP");
                }
            });
        });
        let servers = self.model.mcp.clone();
        let mut mcp_cmd = None;
        let mut open_hue = false;
        let hue_paired = self.model.hue.as_ref().is_some_and(|h| h.paired);
        ui.horizontal_wrapped(|ui| {
            if hue_paired && look::dot_chip(ui, "hue", true, look::GREEN, true).on_hover_text("Philips Hue — kliknij, żeby zobaczyć").clicked() {
                open_hue = true;
            }
            if servers.is_empty() {
                ui.label(egui::RichText::new("czekam na asystenta").color(look::FAINT));
            }
            for s in &servers {
                let dot = match (s.enabled, s.status.as_deref()) {
                    (false, _) => egui::Color32::from_rgb(58, 64, 84),
                    (true, Some("connected")) => look::GREEN,
                    (true, Some("failed")) | (true, Some("authenticationrequired")) => look::RED,
                    _ => look::AMBER,
                };
                let tip = format!(
                    "{}\n{}{}",
                    s.description,
                    s.status.clone().unwrap_or_else(|| if s.enabled { "łączy się…".into() } else { "wyłączony".into() }),
                    if s.tools > 0 { format!(" · {} narzędzi", s.tools) } else { String::new() }
                );
                if look::dot_chip(ui, &s.name, s.enabled, dot, !s.builtin).on_hover_text(tip).clicked() {
                    mcp_cmd = Some(Command::SetMcp { name: s.name.clone(), enabled: !s.enabled });
                }
            }
        });
        if open_hue {
            self.open_integrations(IntegSel::Hue);
        }
        if let Some(c) = mcp_cmd {
            let what = human(&c);
            self.send(c, &what);
        }
        ui.add_space(gap);

        let now = now_unix();
        // ---------------- kontekst (osobna podstrona: sytuacja od mózgu + profil)
        look::section(ui, "kontekst");
        let sit = self.model.situation.clone().filter(|s| s.1 > now);
        let has_prof = self.model.profile.as_ref().is_some_and(|(a, b)| !a.is_empty() || !b.is_empty());
        let sub = match (&sit, has_prof) {
            (Some((t, until, acts)), _) => format!("teraz: {} · {} min · {} akcji", short(t, 34), ((until - now) / 60.0).ceil() as u64, acts.len()),
            (None, true) => "profil ustawiony · brak sytuacji".to_owned(),
            (None, false) => "brak sytuacji · profil pusty".to_owned(),
        };
        let dot = if sit.is_some() { look::VIOLET } else if has_prof { look::GREEN } else { Color32::from_rgb(58, 64, 84) };
        if look::list_row(ui, "mem", look::VIOLET, "Kontekst Wignera", &sub, dot, false)
            .on_hover_text("co Wigner ustawił sobie sam (np. prezentacja i jej szybkie akcje)\noraz Twój stały profil: o Tobie i jak ma gadać")
            .clicked()
        {
            self.ctx_open = true;
        }
        ui.add_space(gap);

        // ---------------- przypomnienia
        look::section(ui, "przypomnienia");
        let mut remove = None;
        for r in self.model.reminders.clone().unwrap_or_default() {
            let left = r.due - now;
            let rep = r.repeat != "none" && !r.repeat.is_empty();
            let head = r.label.strip_suffix(&format!(": {}", r.text)).unwrap_or(&r.label).to_owned();
            let (time, rep_txt) = head.split_once(", ").map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or((head.clone(), String::new()));
            let when = if (0.0..3600.0).contains(&left) && (r.kind == "minutnik" || left < 600.0) {
                format!("{}:{:02}", (left / 60.0) as u64, (left % 60.0) as u64)
            } else {
                time
            };
            let color = if r.kind == "minutnik" { look::AMBER } else if rep { look::ACCENT } else { look::VIOLET };
            let text = if rep_txt.is_empty() { r.text.clone() } else { format!("{} · {rep_txt}", r.text) };
            if look::reminder_row(ui, &when, &text, color) {
                remove = Some(r.id.clone());
            }
        }
        if let Some(id) = remove {
            self.send(Command::RemoveReminder { id }, "usuń przypomnienie");
        }
        ui.add_space(6.0);
        let reps = [("none", "raz"), ("daily", "codziennie"), ("weekdays", "dni robocze"), ("weekly", "co tydzień")];
        let mut add = false;
        look::pill_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let tr = ui.add(look::bare_edit(&mut self.rem_time, egui::FontId::monospace(13.5), 46.0, "18:00").char_limit(5).min_size(egui::vec2(46.0, 36.0)).align(egui::Align2::LEFT_CENTER));
                tr.on_hover_text("godzina (GG:MM)");
                let text_w = (ui.available_width() - 170.0).max(80.0);
                let te = ui.add(look::bare_edit(&mut self.rem_text, egui::FontId::proportional(13.5), text_w, "o czym przypomnieć?").min_size(egui::vec2(text_w, 36.0)).align(egui::Align2::LEFT_CENTER));
                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    add = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if look::icon_button(ui, look::Icon::Plus, 36.0, true).on_hover_text("dodaj").clicked() {
                        add = true;
                    }
                    if look::chip(ui, "↻", reps[self.rem_repeat].1, self.rem_repeat > 0, look::ACCENT).on_hover_text("powtarzanie").clicked() {
                        self.rem_repeat = (self.rem_repeat + 1) % reps.len();
                    }
                });
            });
        });
        if add {
            let text = self.rem_text.trim().to_owned();
            match parse_hhmm(&self.rem_time) {
                Some((h, m)) if !text.is_empty() => {
                    self.send(Command::AddReminder { text: text.clone(), at: format!("{h:02}:{m:02}"), repeat: reps[self.rem_repeat].0.into() }, &format!("przypomnienie {h:02}:{m:02} {text}"));
                    self.rem_text.clear();
                    self.rem_repeat = 0;
                }
                None => self.cmd_status = Some((now_unix(), Err("godzina w formacie GG:MM, np. 18:30".into()))),
                _ => {}
            }
        }
        ui.add_space(gap);

        // ---------------- aktualizacje
        let st = self.updater.status.lock().map(|s| s.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            look::section(ui, "aktualizacje");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::icon_button(ui, look::Icon::Refresh, 26.0, false).on_hover_text("sprawdź teraz").clicked() {
                    self.updater.check_now();
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let (dot, text) = if st.updating {
                (look::ACCENT, "aktualizuję — za chwilę wstanę od nowa".to_owned())
            } else if st.checking {
                (look::AMBER, "sprawdzam…".to_owned())
            } else if let Some(e) = &st.error {
                (look::RED, e.clone())
            } else if st.behind > 0 {
                (look::ACCENT, format!("jest nowa wersja ({} {})", st.behind, if st.behind == 1 { "zmiana" } else { "zmian" }))
            } else if st.checked.is_some() {
                (look::GREEN, "aktualna".to_owned())
            } else {
                (look::FAINT, "sprawdzę za chwilę".to_owned())
            };
            look::dot_chip(ui, &text, true, dot, false);
            if !st.version.is_empty() {
                ui.label(egui::RichText::new(&st.version).font(egui::FontId::monospace(11.5)).color(look::FAINT))
                    .on_hover_text(st.last.as_deref().map(|l| format!("ostatnio: {l}")).unwrap_or_default());
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if look::chip(ui, "↻", "automatycznie", self.prefs.auto_update, look::ACCENT)
                .on_hover_text("nowe wersje z GitHuba instalują się same, gdy nic nie mówisz")
                .clicked()
            {
                self.prefs.auto_update = !self.prefs.auto_update;
            }
            if st.behind > 0 && !st.updating && look::chip(ui, "↓", "aktualizuj teraz", false, look::ACCENT).clicked() {
                let _ = self.prefs.save();
                self.updater.spawn_update(true);
            }
        });
        ui.add_space(gap);

        // ---------------- zaawansowane
        look::section(ui, "zaawansowane");
        let mut fast_cmd = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(on) = self.model.fast_on {
                if look::chip(ui, "⚡", "szybkie komendy", on, look::ACCENT)
                    .on_hover_text("proste polecenia od razu, bez czekania na mózg (~1 s zamiast ~3,5 s):\n\
                                    światła (zgaś / zapal / przyciemnij, cały dom albo pokój), muzyka (pauza, następny),\n\
                                    głośność (głośniej, ciszej, wycisz, na N procent), minutnik (na 5 minut).\n\
                                    Tylko gdy zdanie i tak idzie do asystenta i jest SAMĄ komendą —\n\
                                    „zgaś światło, jak wyjdziesz” albo „czy zgasiłeś światło?” dalej idzie do mózgu.")
                    .clicked()
                {
                    fast_cmd = Some(Command::SetFast { enabled: !on });
                }
            }
            if let Some(on) = self.model.overlay_on {
                if look::chip(ui, "▢", "ramka sterowania", on, look::ACCENT)
                    .on_hover_text("świecąca ramka i pigułka „Wigner steruje komputerem”, gdy operator przejmuje pulpit.\n\
                                    Wyłączona: bez ramki, ale Twój klik albo Esc dalej zatrzymuje AI.")
                    .clicked()
                {
                    fast_cmd = Some(Command::SetOverlay { enabled: !on });
                }
            }
            if look::chip(ui, "⏱", "czasy etapów", self.prefs.debug_timing, look::AMBER)
                .on_hover_text("debug: ile trwał każdy etap odpowiedzi (Whisper, bramka, mózg, głos, akcja)\ni gdzie czkawka — także w linijce pod chmurą")
                .clicked()
            {
                self.prefs.debug_timing = !self.prefs.debug_timing;
            }
        });
        if let Some(c) = fast_cmd {
            let what = match c {
                Command::SetFast { enabled: true } => "szybkie komendy wł.",
                Command::SetFast { .. } => "szybkie komendy wył.",
                Command::SetOverlay { enabled: true } => "ramka sterowania wł.",
                _ => "ramka sterowania wył.",
            };
            self.send(c, what);
        }
        if self.prefs.debug_timing {
            ui.label(egui::RichText::new("rozkład opóźnień jest pod kulą, po lewej (na wąskim oknie: pod imieniem)").size(12.0).color(look::FAINT));
        }
    }
}

/// Kolor etapu w pasku opóźnień.
fn stage_color(name: &str) -> Color32 {
    match name {
        "cisza" => Color32::from_rgb(58, 64, 84),
        "whisper" => look::ACCENT,
        "bramka" => look::VIOLET,
        "kolejka" => look::DIM,
        "mózg / skrót" => Color32::from_rgb(255, 120, 200),
        "mózg" => Color32::from_rgb(255, 120, 200),
        "skrót" => Color32::from_rgb(255, 120, 200),
        "głos" => look::GREEN,
        _ => look::AMBER,
    }
}

fn total_color(s: f32) -> Color32 {
    if s < 3.5 { look::GREEN } else if s < 7.0 { look::AMBER } else { look::RED }
}

/// Tryb debug w preferencjach: ostatnie odpowiedzi rozłożone na etapy, najnowsza na górze.
fn latency_panel(ui: &mut egui::Ui, model: &AssistantModel) {
    if let Some((t, what, desc)) = &model.last_warm {
        let ago = ((now_unix() - t) / 60.0).max(0.0);
        ui.label(egui::RichText::new(format!("podgrzewanie w tle: {what} {desc} · {ago:.0} min temu")).size(12.0).color(look::FAINT));
        ui.add_space(4.0);
    }
    if model.latency.is_empty() {
        ui.label(egui::RichText::new("powiedz coś do asystenta — tu pojawi się, ile trwał każdy etap").color(look::FAINT));
        return;
    }
    let scale = model.latency.iter().rev().take(5).map(|l| l.stages.iter().map(|s| s.s).sum::<f32>()).fold(1.0f32, f32::max);
    for l in model.latency.iter().rev().take(5) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{:>5.1} s", l.total_s)).font(egui::FontId::monospace(13.0)).color(total_color(l.total_s)));
            let ago = (now_unix() - l.t).max(0.0);
            let when = if ago < 90.0 { format!("{ago:.0} s temu") } else { format!("{:.0} min temu", ago / 60.0) };
            let text = if l.silent { format!("„{}” → [cisza]", l.text) } else { format!("„{}”", l.text) };
            ui.label(egui::RichText::new(text).size(13.0).color(look::TEXT2));
            ui.label(egui::RichText::new(when).size(11.5).color(look::FAINT));
        });
        // pasek: etapy po kolei, szerokość ∝ czasowi (wspólna skala dla wszystkich wierszy)
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 14.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 4.0, look::FIELD);
        let mut x = rect.left();
        let mut tip = String::new();
        for s in &l.stages {
            let sw = (s.s / scale * w).max(if s.s > 0.0 { 2.0 } else { 0.0 });
            let r = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(sw, rect.height()));
            p.rect_filled(r.shrink2(egui::vec2(0.5, 0.0)), 3.0, stage_color(&s.name).gamma_multiply(if s.slow { 1.0 } else { 0.55 }));
            if s.slow {
                p.rect_stroke(r, 3.0, egui::Stroke::new(1.5, look::RED), egui::StrokeKind::Inside);
            }
            x += sw;
            tip += &format!("{:<8} {:>5.2} s{}{}\n", s.name, s.s, if s.slow { "  ⚠" } else { "" },
                if s.note.is_empty() { String::new() } else { format!("  — {}", s.note) });
        }
        resp.on_hover_text(egui::RichText::new(tip.trim_end()).font(egui::FontId::monospace(12.0)));
        // co było wolne i dlaczego
        let slow: Vec<_> = l.stages.iter().filter(|s| s.slow).collect();
        if slow.is_empty() {
            ui.label(egui::RichText::new("wszystko w normie").size(12.0).color(look::FAINT));
        }
        for s in slow {
            let note = if s.note.is_empty() { String::new() } else { format!(" · {}", s.note) };
            ui.label(egui::RichText::new(format!("⚠ {} {:.1} s{note}", s.name, s.s)).size(12.0).color(look::RED));
        }
        ui.add_space(8.0);
    }
    // legenda
    ui.horizontal_wrapped(|ui| {
        for n in ["cisza", "whisper", "bramka", "kolejka", "mózg / skrót", "głos", "akcja"] {
            let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 2.0, stage_color(n));
            ui.label(egui::RichText::new(n).size(11.5).color(look::FAINT));
            ui.add_space(6.0);
        }
    });
}

/// Dwa elementy obok siebie (szerokie okno) albo jeden pod drugim.
fn two_cols<A, B>(ui: &mut egui::Ui, wide: bool, a: impl FnOnce(&mut egui::Ui) -> A, b: impl FnOnce(&mut egui::Ui) -> B) -> (A, B) {
    if wide {
        let w = (ui.available_width() - 28.0) / 2.0;
        ui.horizontal(|ui| {
            let ra = ui.allocate_ui(egui::vec2(w, 30.0), a).inner;
            ui.add_space(20.0);
            let rb = ui.allocate_ui(egui::vec2(w, 30.0), b).inner;
            (ra, rb)
        })
        .inner
    } else {
        (a(ui), b(ui))
    }
}

fn parse_hhmm(s: &str) -> Option<(u32, u32)> {
    let s = s.trim().replace('.', ":");
    let (h, m) = s.split_once(':').unwrap_or((&s, "0"));
    let (h, m) = (h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

fn cloud_settings(p: &Prefs) -> CloudSettings {
    CloudSettings {
        particle_count: p.particles,
        point_size: p.point_size,
        brightness: p.brightness,
        trail: p.trail,
        spin: p.spin,
        style: p.style,
        ..CloudSettings::default()
    }
}

impl State {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame, tray: Option<&Tray>) {
        let _p = crate::prof::span("logic");
        crate::prof::frame(frame.info().cpu_usage);
        // „gdy działa”: na wierzch, kiedy myśli/mówi; chwilę po skończeniu wraca na pulpit (bez migania)
        if self.model.connected.is_some()
            && matches!(assistant::mood_from(&self.model), Mood::Pondering | Mood::Thinking | Mood::Speaking)
        {
            self.busy_until = now_unix() + 3.0;
        }
        if crate::prefs_requested(self.prefs_signal) {
            self.prefs_open = true;
            ctx.send_viewport_cmd_to(ViewportId::from_hash_of(PREFS_VIEWPORT), ViewportCommand::Focus);
        }
        // aktualizacje: tylko gdy od 2 min cisza (nie przerywamy rozmowy restartem)
        self.updater.poll(self.prefs.auto_update, now_unix() - self.busy_until > 120.0);
        if self.layer_now() == Layer::Desktop {
            self.win.keep_at_bottom(frame);
        }
        // zasłonięta (np. zmaksymalizowanym oknem)? sprawdzamy co 0,5 s; na wierzchu nic jej nie zasłoni
        if self.last_occlusion_check.elapsed().as_millis() >= 500 {
            self.last_occlusion_check = Instant::now();
            self.occluded = self.prefs.visible && self.layer_now() != Layer::Top && self.win.covered(frame);
        }
        // Mysz łapiemy TYLKO nad samą chmurą (chwyć i przeciągnij); poza nią kliki lecą do pulpitu.
        // Przepuszczanie przełączamy sami (Win32), bo wersja winita zostawia białe tło — patrz zorder.rs.
        let grabbable = !self.prefs.locked && self.prefs.visible;
        let over = grabbable && (self.dragging || self.win.cursor_over_cloud(frame, CLOUD_GRAB_RADIUS));
        if over && !self.hover_cloud {
            self.director.kick(0.15); // chmura „czuje” dotyk
        }
        self.hover_cloud = over;
        let through = !over;
        if !self.win.set_click_through(frame, through) && self.applied_through != Some(through) {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::MousePassthrough(through));
        }
        self.applied_through = Some(through);
        self.handle_tray(ctx, tray);
        self.place_initially(ctx);
        self.apply_window(ctx);
        self.autosave();
        if let Some(t) = tray {
            let name = self.model.name.as_deref().unwrap_or("Wigner");
            let mood = if self.model.connected.is_some() { assistant::mood_from(&self.model) } else { Mood::Dormant };
            t.set_busy(self.model.operating);
            if self.model.operating {
                t.set_tooltip(&format!("🔴 {name} steruje komputerem — klik albo Esc = stop"));
            } else {
                t.set_tooltip(&format!("{name} — {}", mood.label()));
            }
        }
    }

    /// `--screenshot plik.pam`: po N s zapisz bieżący viewport (RGBA + nagłówek PAM) i zamknij widget.
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        if let Some((path, after)) = &self.screenshot {
            if self.started.elapsed().as_secs_f32() > *after {
                let path = path.clone();
                let c2 = ctx.clone();
                self.screenshot = None;
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.size;
                    // zapis jako surowe RGBA + nagłówek PAM (bez dodatkowych crate'ów)
                    let mut out = format!("P7
WIDTH {w}
HEIGHT {h}
DEPTH 4
MAXVAL 255
TUPLTYPE RGB_ALPHA
ENDHDR
").into_bytes();
                    out.extend(img.pixels.iter().flat_map(|c| c.to_array()));
                    let _ = std::fs::write(&path, out);
                    c2.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                });
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::no_frame().show(ui, |ui| { let _p = crate::prof::span("cloud"); self.cloud(ui) });
        let ctx = ui.ctx().clone();
        // przy otwartych preferencjach zrzut robi panel (osobny viewport), nie chmura
        if !self.prefs_open {
            self.take_screenshot(&ctx);
        }
        // nie co vsync, tylko z limitem — przy 60+ FPS sama chmura brała ~14% GPU.
        // Niewidoczna albo zasłonięta chmura: 2 klatki/s, tylko żeby zauważyć, że znów ją widać.
        // panel ma własny rytm (odroczony viewport), więc tu liczy się tylko chmura
        let idle = !self.prefs.visible || self.occluded;
        let ms = if idle { 500 } else { (1000 / self.prefs.fps.clamp(5, 240)).max(1) };
        self.frame_ms.store(ms, std::sync::atomic::Ordering::Relaxed);
        ctx.request_repaint_after(std::time::Duration::from_millis(ms as u64));
    }

}

impl eframe::App for WidgetApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Ok(mut s) = self.st.lock() {
            s.logic(ctx, frame, self.tray.as_ref());
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _p = crate::prof::span("ui_total");
        let open = match self.st.lock() {
            Ok(mut s) => {
                s.ui(ui);
                s.prefs_open
            }
            Err(_) => false,
        };
        // poza blokadą: przy osadzonych viewportach egui wołałoby callback od razu
        if open {
            self.prefs_window(ui.ctx());
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // przezroczyste tło — widać pulpit
    }

    fn on_exit(&mut self) {
        if let Ok(s) = self.st.lock() {
            let _ = s.prefs.save();
        }
    }
}

/// Komenda po ludzku — do krótkiego statusu pod mikrofonem.
/// Skrót do jednej linijki (po znakach, nie bajtach).
fn short(s: &str, n: usize) -> String {
    let s = s.split(['\n', ';']).next().unwrap_or(s).trim();
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>().trim_end())
    }
}

fn human(c: &Command) -> String {
    match c {
        Command::SetBrain { brain, model, thinking: Some(t), .. } => format!("{brain} {} · myślenie {}", model.as_deref().unwrap_or(""), if *t { "wł." } else { "wył." }),
        Command::SetBrain { brain, model, effort, .. } => format!("{brain} {}{}", model.as_deref().unwrap_or(""), effort.as_deref().map(|e| format!(" · {e}")).unwrap_or_default()),
        Command::SetVoice { voice: Some(v), .. } => format!("głos {v}"),
        Command::SetVoice { speed: Some(s), .. } => format!("tempo {s:.2}×"),
        Command::SetVoice { steps: Some(s), .. } => format!("jakość {s}"),
        Command::PreviewVoice => "odsłuch".into(),
        Command::SetMcp { name, enabled } => format!("{name} {}", if *enabled { "włączony" } else { "wyłączony" }),
        other => format!("{other:?}"),
    }
}

// ---------------------------------------------------------------- integracje (lista, galeria, formularze)

#[derive(Clone, PartialEq, Default)]
pub enum IntegSel {
    #[default]
    Gallery,
    Hue,
    New(String),
    Edit(String),
}

#[derive(Clone, Default)]
pub struct IntegForm {
    name: String,
    preset: String,
    description: String,
    command: String,
    env: String,
    url: String,
    token: String,
    folder: String,
    allow: bool,
    url_mode: bool,
}

fn preset_look(preset: &str) -> (&'static str, Color32, &'static str) {
    match preset {
        "hue" => ("hue", look::AMBER, "Philips Hue"),
        "ha" => ("ha", look::GREEN, "Home Assistant"),
        "pc" => ("pc", look::ACCENT, "Komputer"),
        "mem" => ("mem", look::VIOLET, "Pamięć"),
        "files" => ("files", Color32::from_rgb(127, 168, 255), "Pliki"),
        _ => ("custom", Color32::from_rgb(229, 139, 255), "Własny serwer MCP"),
    }
}

fn server_sub(s: &wigner_proto::event::McpServer) -> (String, Color32) {
    if !s.enabled {
        return ("wyłączona".into(), Color32::from_rgb(58, 64, 84));
    }
    match s.status.as_deref() {
        Some("connected") => (if s.tools > 0 { format!("{} narzędzi", s.tools) } else { "połączono".into() }, look::GREEN),
        Some("failed") => ("nie można połączyć".into(), look::RED),
        Some("authenticationrequired") => ("trzeba się zalogować".into(), look::RED),
        _ => ("łączy się…".into(), look::AMBER),
    }
}

impl State {
    fn open_integrations(&mut self, sel: IntegSel) {
        self.integ_open = true;
        self.select(sel);
    }

    fn select(&mut self, sel: IntegSel) {
        self.confirm_remove = false;
        self.form_err_since = now_unix();
        self.form = IntegForm { allow: true, ..Default::default() };
        match &sel {
            IntegSel::New(p) => {
                self.form.preset = p.clone();
                let base = match p.as_str() { "mem" => "pamiec", "files" => "pliki", "ha" => "dom", _ => "" };
                let mut name = base.to_owned();
                let mut i = 2;
                while !name.is_empty() && self.model.mcp.iter().any(|s| s.name == name) {
                    name = format!("{base}{i}");
                    i += 1;
                }
                self.form.name = name;
                if p == "ha" {
                    self.form.url = "http://homeassistant.local:8123/api/mcp".into();
                }
            }
            IntegSel::Edit(n) => {
                if let Some(s) = self.model.mcp.iter().find(|s| &s.name == n) {
                    self.form = IntegForm {
                        name: s.name.clone(),
                        preset: if s.preset.is_empty() { "custom".into() } else { s.preset.clone() },
                        description: s.description.clone(),
                        command: s.command.clone(),
                        env: s.env.clone(),
                        url: s.url.clone(),
                        token: String::new(),
                        folder: s.folder.clone(),
                        allow: s.allow.unwrap_or(true),
                        url_mode: !s.url.is_empty(),
                    };
                }
            }
            _ => {}
        }
        self.integ_sel = sel;
    }

    fn context_ui(&mut self, ui: &mut egui::Ui) {
        // profil z asystenta wchodzi do pól, dopóki ich nie ruszasz
        if !self.prof_dirty {
            if let Some((a, b)) = &self.model.profile {
                self.prof_about = a.clone();
                self.prof_style = b.clone();
            }
        }
        egui::ScrollArea::vertical().id_salt("ctx").auto_shrink([false, false]).show(ui, |ui| {
            let side = if ui.available_width() >= 760.0 { 64 } else { 26 };
            egui::Frame::new().inner_margin(egui::Margin { left: side, right: side, top: 36, bottom: 36 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
                ui.horizontal(|ui| {
                    if look::back_button(ui).on_hover_text("wróć do ustawień").clicked() {
                        self.ctx_open = false;
                    }
                    ui.add_space(6.0);
                    look::title(ui, "Kontekst", 30.0);
                });
                ui.add_space(22.0);
                self.context_situation(ui);
                ui.add_space(30.0);
                self.context_profile(ui);
            });
        });
    }

    fn context_situation(&mut self, ui: &mut egui::Ui) {
        look::section(ui, "teraz · ustawione przez Wignera");
        ui.add_space(4.0);
        let now = now_unix();
        let Some((text, until, actions)) = self.model.situation.clone().filter(|s| s.1 > now) else {
            ui.label(egui::RichText::new("Brak. Wigner ustawi sytuację sam, gdy z rozmowy wyniknie, że coś się zaczęło, \
                                          np. pierwsza prośba o slajd na prezentacji. Wtedy zobaczysz tu jej opis i szybkie akcje.")
                .size(13.5).color(look::FAINT));
            return;
        };
        let left = ((until - now) / 60.0).ceil() as u64;
        ui.label(egui::RichText::new(&text).size(15.0).color(look::TEXT));
        ui.label(egui::RichText::new(format!("wygasa za {left} min · ten opis widzi bramka przy każdej wypowiedzi")).size(12.0).color(look::DIM));
        ui.add_space(12.0);
        if actions.is_empty() {
            ui.label(egui::RichText::new("bez szybkich akcji").size(13.0).color(look::FAINT));
        } else {
            ui.label(egui::RichText::new("szybkie akcje: całe zdanie = fraza → klawisz od razu, po cichu, bez mózgu").size(12.0).color(look::DIM));
            ui.add_space(4.0);
            for a in &actions {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for ph in &a.phrases {
                        look::tag(ui, &format!("„{ph}”"), look::VIOLET, false);
                    }
                    ui.label(egui::RichText::new("→").size(14.0).color(look::FAINT));
                    for k in a.keys.split_whitespace() {
                        look::tag(ui, k, look::ACCENT, true);
                    }
                });
            }
        }
        ui.add_space(14.0);
        if look::danger(ui, "zakończ teraz").clicked() {
            self.send(Command::ClearSituation, "zakończ sytuację");
        }
    }

    fn context_profile(&mut self, ui: &mut egui::Ui) {
        look::section(ui, "profil · zawsze w głowie Wignera");
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Trafia do promptu mózgu (Claude i Codex) przy każdej sesji. Nie zmienia zasad: \
                                      dalej milczy, gdy to nie do niego, i dopytuje przed rzeczami nieodwracalnymi.")
            .size(12.5).color(look::FAINT));
        ui.add_space(10.0);
        let r1 = look::area_field(ui, "o mnie i moim domu", &mut self.prof_about, 4,
            "np. Jestem Ola, mieszkam w Krakowie. W domu jest jeszcze Tomek i kot Mruczek. Pracuję z domu, w gabinecie.");
        ui.add_space(8.0);
        let r2 = look::area_field(ui, "jak ma gadać", &mut self.prof_style, 3,
            "np. Mów na ty, luźno i krótko. Temperatury bez „około”. Żartuj, ale nie przy pracy.");
        if r1.changed() || r2.changed() {
            self.prof_dirty = true;
        }
        let max = 2000;
        let over = self.prof_about.chars().count() > max || self.prof_style.chars().count() > max;
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if self.prof_dirty && !over && look::primary(ui, "zapisz").clicked() {
                let (about, style) = (self.prof_about.clone(), self.prof_style.clone());
                self.send(Command::SetProfile { about, style }, "profil zapisany — nowa sesja mózgu");
                self.prof_dirty = false;
            }
            if self.prof_dirty && look::text_choice(ui, "cofnij", false).clicked() {
                self.prof_dirty = false; // następna klatka wczyta z asystenta
            }
            let msg = if over {
                format!("za długie — najwyżej {max} znaków na pole")
            } else if self.prof_dirty {
                "niezapisane".to_owned()
            } else {
                "zapisane".to_owned()
            };
            ui.label(egui::RichText::new(msg).size(12.0).color(if over { look::RED } else { look::FAINT }));
        });
    }

    fn integrations_ui(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width() >= 760.0;
        if wide {
            let full = ui.available_rect_before_wrap();
            let left = egui::Rect::from_min_size(full.min, egui::vec2(330.0, full.height()));
            let right = egui::Rect::from_min_max(egui::pos2(full.min.x + 330.0, full.min.y), full.max);
            ui.painter().line_segment([egui::pos2(left.max.x, full.min.y + 30.0), egui::pos2(left.max.x, full.max.y - 30.0)],
                egui::Stroke::new(1.0, Color32::from_rgb(17, 20, 30)));
            ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
                egui::ScrollArea::vertical().id_salt("integ_list").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 20, top: 36, bottom: 28 }).show(ui, |ui| self.integ_list(ui));
                });
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                egui::ScrollArea::vertical().id_salt("integ_form").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin { left: 44, right: 48, top: 44, bottom: 36 }).show(ui, |ui| self.integ_detail(ui));
                });
            });
        } else {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(26, 28)).show(ui, |ui| {
                    self.integ_list(ui);
                    ui.add_space(26.0);
                    self.integ_detail(ui);
                });
            });
        }
    }

    fn integ_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if look::back_button(ui).on_hover_text("wróć do ustawień").clicked() {
                self.integ_open = false;
            }
            ui.add_space(6.0);
            look::title(ui, "Integracje", 30.0);
        });
        ui.add_space(18.0);
        let mut pick = None;
        if let Some(h) = self.model.hue.clone().filter(|h| h.paired) {
            let sub = format!("{} lamp · {} pokoi", h.lights, h.rooms.len());
            if look::list_row(ui, "hue", look::AMBER, "Philips Hue", &sub, look::GREEN, self.integ_sel == IntegSel::Hue).clicked() {
                pick = Some(IntegSel::Hue);
            }
        }
        for s in self.model.mcp.clone() {
            let preset = if s.builtin { "pc".to_owned() } else { s.preset.clone() };
            let (glyph, color, _) = preset_look(&preset);
            let (mut sub, dot) = server_sub(&s);
            if s.builtin {
                sub = format!("wbudowane · {sub}");
            }
            let name = if s.builtin { "Komputer".to_owned() } else { s.name.clone() };
            let sel = IntegSel::Edit(s.name.clone());
            if look::list_row(ui, glyph, color, &name, &sub, dot, self.integ_sel == sel).on_hover_text(&s.description).clicked() {
                pick = Some(sel);
            }
        }
        ui.add_space(14.0);
        if look::add_pill(ui, "dodaj integrację", self.integ_sel == IntegSel::Gallery).clicked() {
            pick = Some(IntegSel::Gallery);
        }
        if let Some(p) = pick {
            self.select(p);
        }
    }

    fn integ_detail(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
        match self.integ_sel.clone() {
            IntegSel::Gallery => self.integ_gallery(ui),
            IntegSel::Hue => self.hue_form(ui),
            IntegSel::New(_) | IntegSel::Edit(_) => self.server_form(ui),
        }
    }

    fn integ_gallery(&mut self, ui: &mut egui::Ui) {
        look::section(ui, "dodaj");
        ui.add_space(10.0);
        let hue_paired = self.model.hue.as_ref().is_some_and(|h| h.paired);
        let mut presets = vec![];
        if !hue_paired {
            presets.push(("hue", "światła · parowanie przyciskiem"));
        }
        presets.extend([("ha", "cały dom · adres i token"), ("mem", "fakty o domownikach"), ("files", "wybrany folder"), ("custom", "polecenie albo adres")]);
        let w = ((ui.available_width() - 14.0) / 2.0).max(160.0);
        let mut pick = None;
        for row in presets.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for (p, sub) in row {
                    let (glyph, color, name) = preset_look(p);
                    if look::gallery_tile(ui, glyph, color, name, sub, w).clicked() {
                        pick = Some(*p);
                    }
                }
            });
            ui.add_space(6.0);
        }
        if let Some(p) = pick {
            if p == "hue" {
                self.select(IntegSel::Hue);
                if !self.model.hue.as_ref().is_some_and(|h| matches!(h.state.as_str(), "found" | "searching" | "waiting")) {
                    self.send(Command::HueDiscover, "szukam mostka Hue");
                }
            } else {
                self.select(IntegSel::New(p.to_owned()));
            }
        }
    }

    fn form_header(&mut self, ui: &mut egui::Ui, title: &str, status: &str, color: Color32, back: bool) {
        ui.horizontal(|ui| {
            if back && look::back_button(ui).on_hover_text("galeria").clicked() {
                self.select(IntegSel::Gallery);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(egui::RichText::new(title).size(22.0).color(look::TEXT));
                ui.label(egui::RichText::new(status).size(12.0).color(color));
            });
        });
        ui.add_space(14.0);
    }

    fn hue_form(&mut self, ui: &mut egui::Ui) {
        let h = self.model.hue.clone().unwrap_or_default();
        let state = if h.paired && !matches!(h.state.as_str(), "searching" | "waiting" | "found") { "paired".to_owned() } else { h.state.clone() };
        let (status, col) = match state.as_str() {
            "paired" => (format!("połączono · mostek {}", h.ip.clone().unwrap_or_default()), look::GREEN),
            "searching" => ("szukam mostka w sieci…".into(), look::FAINT),
            "found" | "waiting" => (format!("mostek {}", h.found_ip.clone().unwrap_or_default()), look::FAINT),
            "error" => (h.msg.clone().unwrap_or_else(|| "coś poszło nie tak".into()), look::RED),
            _ => ("nie sparowano".into(), look::FAINT),
        };
        self.form_header(ui, "Philips Hue", &status, col, !h.paired);
        ui.vertical_centered(|ui| {
            ui.add_space(10.0);
            let orb = look::hue_orb(ui, 190.0, &state, self.started.elapsed().as_secs_f32());
            let text = match state.as_str() {
                "paired" => "Wigner widzi Twoje światła.".to_owned(),
                "searching" => "Szukam mostka…".to_owned(),
                "found" => format!("Znaleziono mostek {}. Dotknij, żeby sparować.", h.found_ip.clone().unwrap_or_default()),
                "waiting" => "Naciśnij okrągły przycisk na mostku.".to_owned(),
                "error" => "Dotknij, żeby spróbować jeszcze raz.".to_owned(),
                _ => "Dotknij, żeby poszukać mostka w sieci.".to_owned(),
            };
            ui.add_space(8.0);
            ui.label(egui::RichText::new(text).size(15.0).color(look::TEXT2));
            if orb.clicked() {
                match (state.as_str(), h.found_ip.clone()) {
                    ("found", Some(ip)) | ("error", Some(ip)) => self.send(Command::HuePair { ip }, "parowanie Hue"),
                    ("idle" | "error" | "", _) => self.send(Command::HueDiscover, "szukam mostka Hue"),
                    _ => {}
                }
            }
            if state == "paired" {
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    for r in &h.rooms {
                        look::chip(ui, "", r, true, look::AMBER);
                    }
                });
            }
        });
        if h.paired {
            ui.add_space(30.0);
            let label = if self.confirm_remove { "na pewno odłączyć?" } else { "odłącz" };
            if look::danger(ui, label).clicked() {
                if self.confirm_remove {
                    self.send(Command::HueRemove, "odłącz Hue");
                    self.select(IntegSel::Gallery);
                } else {
                    self.confirm_remove = true;
                }
            }
        }
    }

    fn server_form(&mut self, ui: &mut egui::Ui) {
        let (is_new, key) = match &self.integ_sel {
            IntegSel::New(p) => (true, p.clone()),
            IntegSel::Edit(n) => (false, n.clone()),
            _ => return,
        };
        let server = if is_new { None } else { self.model.mcp.iter().find(|s| s.name == key).cloned() };
        if !is_new && server.is_none() {
            self.select(IntegSel::Gallery); // usunięta
            return;
        }
        let builtin = server.as_ref().is_some_and(|s| s.builtin);
        let preset = if builtin { "pc".to_owned() } else { self.form.preset.clone() };
        let (_, _, pname) = preset_look(&preset);
        let (status, col) = match &server {
            Some(s) => server_sub(s),
            None => ("nowa integracja".into(), look::FAINT),
        };
        let title = if is_new || builtin { pname.to_owned() } else { format!("{pname} · {}", key) };
        self.form_header(ui, &title, &status, col, is_new);

        if builtin {
            ui.label(egui::RichText::new("Wbudowane narzędzia Wignera: komputer, okna, muzyka, notatki, przypomnienia, ekran i sterowanie pulpitem.")
                .size(14.0).color(look::TEXT2));
            return;
        }
        let f = &mut self.form;
        let secret_hint = if server.as_ref().is_some_and(|s| s.has_secret) { "•••• bez zmian" } else { "" };
        match preset.as_str() {
            "mem" => {
                ui.label(egui::RichText::new("Wigner zapamięta, co mu powiesz o sobie i domownikach, i przypomni sobie przy następnej rozmowie.")
                    .size(15.0).color(look::TEXT2));
            }
            "files" => {
                look::field(ui, "folder", &mut f.folder, true, false, "C:\\Users\\…\\Documents");
            }
            "ha" => {
                look::field(ui, "adres", &mut f.url, true, false, "http://homeassistant.local:8123/api/mcp");
                ui.add_space(4.0);
                look::field(ui, "token", &mut f.token, true, true, if secret_hint.is_empty() { "Profil → Tokeny długoterminowe" } else { secret_hint });
            }
            _ => {
                look::field(ui, "nazwa", &mut f.name, false, false, "np. github");
                ui.add_space(4.0);
                ui.label(egui::RichText::new("rodzaj").size(12.0).color(look::DIM));
                if let Some(i) = look::segmented(ui, &["program", "adres"], f.url_mode as usize, &[true, true]) {
                    f.url_mode = i == 1;
                }
                ui.add_space(4.0);
                look::field(ui, "do czego służy (asystent to przeczyta)", &mut f.description, false, false, "np. moje repozytoria i issue");
                ui.add_space(4.0);
                if f.url_mode {
                    look::field(ui, "adres", &mut f.url, true, false, "https://…/mcp");
                    ui.add_space(4.0);
                    look::field(ui, "token", &mut f.token, true, true, secret_hint);
                } else {
                    look::field(ui, "polecenie", &mut f.command, true, false, "npx -y @modelcontextprotocol/server-github");
                    ui.add_space(4.0);
                    look::field(ui, "zmienne środowiskowe", &mut f.env, true, false, "NAZWA=wartość");
                }
            }
        }
        ui.add_space(8.0);
        if look::switch(ui, f.allow, "asystent może używać bez pytania").clicked() {
            f.allow = !f.allow;
        }
        // błąd z asystenta (np. zły folder) — pokazany przy formularzu
        if let Some((t, e)) = &self.model.last_error {
            if *t > self.form_err_since && now_unix() - t < 10.0 {
                ui.add_space(6.0);
                let e = if e.starts_with("komenda ") { e.split_once(": ").map(|x| x.1).unwrap_or(e) } else { e };
                ui.label(egui::RichText::new(format!("✕ {e}")).size(13.0).color(look::RED));
            }
        }
        ui.add_space(22.0);
        let mut save = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            if !is_new {
                let label = if self.confirm_remove { "na pewno usunąć?" } else { "usuń" };
                if look::danger(ui, label).clicked() {
                    if self.confirm_remove {
                        remove = true;
                    } else {
                        self.confirm_remove = true;
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::primary(ui, if is_new { "połącz" } else { "zapisz" }).clicked() {
                    save = true;
                }
            });
        });
        if remove {
            self.send(Command::RemoveIntegration { name: key.clone() }, &format!("usuń {key}"));
            self.select(IntegSel::Gallery);
        }
        if save {
            let f = self.form.clone();
            let preset = if preset == "custom" { "custom".to_owned() } else { preset };
            let cmd = Command::SaveIntegration {
                name: f.name.trim().to_lowercase(),
                old_name: if is_new { None } else { Some(key.clone()) },
                preset,
                description: f.description.clone(),
                command: if f.url_mode { String::new() } else { f.command.clone() },
                env: if f.url_mode { String::new() } else { f.env.clone() },
                url: if f.url_mode || self.form.preset == "ha" { f.url.clone() } else { String::new() },
                token: f.token.clone(),
                folder: f.folder.clone(),
                allow: f.allow,
            };
            let name = f.name.trim().to_lowercase();
            self.send(cmd, &format!("zapis {name}"));
            self.form_err_since = now_unix() - 0.5;
            self.integ_sel = IntegSel::Edit(name);
        }
    }
}
