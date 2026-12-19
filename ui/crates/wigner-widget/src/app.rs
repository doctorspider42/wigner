use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Color32, ViewportCommand, ViewportId};
use wigner_cloud::egui_glue;
use wigner_cloud::{assistant, CloudSettings, Director, Mood};
use wigner_proto::model::TranscriptEraseOutcome;
use wigner_proto::{now_unix, AssistantModel, ClientMsg, Command, Commander, EventKind};

use crate::look;
use crate::prefs::{Layer, Prefs};
use crate::tray::{Tray, TrayAction, TrayLook};

const PREFS_VIEWPORT: &str = "wigner-prefs";

fn transcript_feedback(outcome: TranscriptEraseOutcome) -> (&'static str, Color32) {
    match outcome {
        TranscriptEraseOutcome::Done { deleted: 0, .. } => ("Hasło trafione · brak wpisów", look::AMBER),
        TranscriptEraseOutcome::Done { .. } => ("Usunięto transkrypcję", look::GREEN),
        TranscriptEraseOutcome::Failed => ("Błąd kasowania transkrypcji", look::RED),
    }
}

#[path = "prefs_pages.rs"]
mod pages;
#[path = "perm_window.rs"]
mod perm_window;
#[path = "chat_window.rs"]
mod chat_window;
#[path = "shutdown.rs"]
mod shutdown;
use pages::Page;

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
    quitting: Option<Receiver<Result<(), String>>>,
    model: AssistantModel,
    studio: Option<Result<crate::mic_studio::Studio, String>>,
    listening_change: bool,
    remote_draft: (String, bool),
    audio_draft: String,
    mic_draft: Option<(wigner_proto::event::MicProcessing, Instant)>,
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
    /// Strona okna ustawień (pasek nawigacji po lewej).
    page: Page,
    task_form: Option<pages::TaskForm>,
    /// Personalizacja: lokalna kopia pól tekstowych (imię, o mnie, instrukcje), dopóki nie zapisane.
    prof: wigner_proto::event::Profile,
    prof_dirty: bool,
    /// Szukajka w nagłówku okna ustawień.
    search: String,
    /// Teraz: edytowana akcja (indeks; == liczba akcji → nowa) + szkic frazy i klawisza.
    sit_edit: Option<usize>,
    sit_draft_phr: String,
    sit_draft_key: String,
    /// „Co teraz robisz?”
    ask_text: String,
    /// Uprawnienia mózgu: folder agenta w edycji.
    agent_dir_edit: String,
    agent_dir_dirty: bool,
    privacy_draft: Option<(bool, String, u32)>,
    /// Przykładowa prośba o zgodę do zrzutu ekranu (WIGNER_PERM_DEMO).
    perm_demo: Option<wigner_proto::model::PermReq>,
    integ_sel: IntegSel,
    form: IntegForm,
    form_err_since: f64,
    confirm_remove: bool,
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
    /// Do kiedy (unix s) asystent liczy się jako „zajęty” na potrzeby aktualizacji.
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
    /// Proces do zrzutu ekranu (test UI): okna poza ekranem, bez zapisu preferencji.
    shooting: bool,
    /// Czat wysuwany obok chmury.
    chat: chat_window::Chat,
    /// Globalny skrót Ctrl+Alt+Space (zapala wątek skrótu).
    hotkey: Arc<std::sync::atomic::AtomicBool>,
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
            .with_icon(crate::app_icon())
            .with_inner_size([960.0, 760.0])
            .with_min_inner_size([380.0, 480.0]);
        let shooting = self.st.lock().map(|s| s.shooting).unwrap_or(false);
        let builder = if shooting { builder.with_position([-4000.0, -4000.0]) } else { builder };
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
        let shooting = screenshot.is_some();
        let ctx = cc.egui_ctx.clone();
        let frame_ms = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(33));
        let fm = frame_ms.clone();
        // nie „rysuj natychmiast”, tylko „najpóźniej przy następnej klatce” — egui bierze najbliższy termin,
        // więc wiadomości nie zwiększają FPS, a przy zwolnionym tempie budzą najwyżej z jego opóźnieniem
        let (rx, commander) = wigner_proto::spawn(prefs.addr.clone(), move || {
            ctx.request_repaint_after_for(std::time::Duration::from_millis(fm.load(std::sync::atomic::Ordering::Relaxed) as u64), ViewportId::ROOT)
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
            quitting: None,
            model: AssistantModel::default(),
            director: Director::default(),
            last_frame: Instant::now(),
            tray_error,
            prefs_open: open_prefs,
            name_edit: String::new(),
            name_dirty: false,
            cmd_status: None,
            studio: None,
            listening_change: false,
            remote_draft: Default::default(),
            audio_draft: String::new(),
            mic_draft: None,
            rem_time: "18:00".into(),
            rem_text: String::new(),
            rem_repeat: 0,
            page: Page::from_env(),
            task_form: None,
            prof: Default::default(),
            prof_dirty: false,
            search: String::new(),
            sit_edit: None,
            sit_draft_phr: String::new(),
            sit_draft_key: "right".into(),
            ask_text: String::new(),
            agent_dir_edit: String::new(),
            agent_dir_dirty: false,
            perm_demo: None,
            integ_sel: IntegSel::Gallery,
            privacy_draft: None,
            form: IntegForm::default(),
            form_err_since: 0.0,
            confirm_remove: false,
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
            shooting,
            chat: Default::default(),
            hotkey: crate::hotkey::spawn(&cc.egui_ctx, !shooting),
        }
        .with_perm_demo()
        .with_chat_demo()
    }

    fn send(&mut self, cmd: Command, what: &str) {
        let r = self.commander.send(&cmd).map(|_| format!("wysłano: {what}"));
        self.cmd_status = Some((now_unix(), r));
    }

    /// Warstwa okna teraz (tryb „gdy działa” zależy od nastroju asystenta).
    fn layer_now(&self) -> Layer {
        self.prefs.current_layer(&self.model)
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

    fn set_listening(&mut self, enabled: bool) {
        if self.listening_change {
            return;
        }
        let result = self.commander.send(&Command::SetListening { enabled });
        self.listening_change = result.is_ok();
        if let Err(error) = result {
            self.cmd_status = Some((now_unix(), Err(error)));
        } else {
            self.studio = None;
        }
    }

    fn handle_tray(&mut self, ctx: &egui::Context, tray: Option<&Tray>) {
        let Some(tray) = tray else { return };
        for a in tray.poll() {
            match a {
                TrayAction::Prefs => self.prefs_open = true,
                TrayAction::Chat => {
                    if !self.chat.open {
                        self.toggle_chat(ctx);
                    }
                }
                TrayAction::ToggleVisible => self.prefs.visible = !self.prefs.visible,
                TrayAction::ToggleLocked => self.prefs.locked = !self.prefs.locked,
                TrayAction::ToggleVoice => {
                    // menu samo przestawia ptaszek; prawdę mówi asystent (voice_replies_config)
                    let on = !self.model.voice_replies.unwrap_or(true);
                    tray.voice_check_reset();
                    self.send(Command::SetVoiceReplies { enabled: on }, if on { "odpowiedzi głosem" } else { "bez głosu, same napisy" });
                }
                TrayAction::ToggleListening => {
                    tray.listening_check_reset();
                    if let Some(on) = self.model.listening {
                        self.set_listening(!on);
                    }
                }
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
                TrayAction::Quit if self.quitting.is_none() => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.quitting = Some(rx);
                    let addr = self.prefs.addr.clone();
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(shutdown::request(&addr));
                        ctx.request_repaint();
                    });
                }
                TrayAction::Quit => {}
            }
        }
        // checkboxy w menu mają odzwierciedlać stan (mógł się zmienić w preferencjach)
        tray.set_checks(self.prefs.visible, self.prefs.locked);
    }

    fn autosave(&mut self) {
        if self.shooting {
            return;
        }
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
        if !self.prefs.visible {
            self.dragging = false;
            return;
        }
        if !self.occluded || self.layer_now() == Layer::Top {
            egui_glue::paint(ui, cloud_rect, frame, &cloud_settings(&self.prefs));
        }

        // debug: ile trwała ostatnia odpowiedź i co było wolne — u góry kwadratu z chmurą, 20 s
        if self.prefs.debug_timing {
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

        let now = now_unix();
        let feedback = self.model.recent_transcript_erase(now).map(transcript_feedback);
        let caption = feedback.map(|(text, color)| (text, 1.0, color)).or_else(|| {
            self.prefs.subtitles.then(|| self.model.subtitle(now)).flatten()
                .map(|(text, alpha)| (text, alpha, Color32::WHITE))
        });
        if let Some((text, alpha, color)) = caption {
            let reserved = if self.prefs.subtitles { 0.04 } else { 0.16 };
            let r = egui::Rect::from_min_max(egui::pos2(full.left() + 8.0, cloud_rect.bottom() - side * reserved), full.max - egui::vec2(8.0, 4.0));
            let font = egui::FontId::proportional((side * 0.05).clamp(12.0, 22.0));
            let galley = ui.painter().layout(text.to_owned(), font, color.gamma_multiply(alpha), r.width());
            // Przy dłuższej odpowiedzi przewijaj napis do najnowszego zdania.
            let y = r.top().min(r.bottom() - galley.size().y);
            let pos = egui::pos2(r.center().x - galley.size().x / 2.0, y);
            let bg = egui::Rect::from_min_size(pos, galley.size()).intersect(r).expand(4.0);
            ui.painter().rect_filled(bg, 8.0, Color32::from_black_alpha((140.0 * alpha) as u8));
            ui.painter().with_clip_rect(r).galley(pos, galley, color);
        }

        // klik w chmurę = czat; przy odblokowanej pozycji chwyć i przeciągnij; prawy klik = preferencje.
        // Okno łapie mysz tylko nad samą chmurą, poza nią kliki lecą do pulpitu.
        if self.hover_cloud {
            let grab = egui::Rect::from_center_size(cloud_rect.center(), egui::Vec2::splat(side * CLOUD_GRAB_RADIUS * 2.0));
            let movable = !self.prefs.locked;
            let resp = ui.interact(grab, ui.scope_id().with("drag"), if movable { egui::Sense::click_and_drag() } else { egui::Sense::click() });
            if movable && resp.drag_started() {
                self.dragging = true;
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            if !ui.ctx().input(|i| i.pointer.primary_down()) {
                self.dragging = false;
            }
            if resp.clicked() {
                let ctx = ui.ctx().clone();
                self.toggle_chat(&ctx);
            }
            if resp.secondary_clicked() {
                self.prefs_open = true;
            }
            ui.ctx().set_cursor_icon(if self.dragging { egui::CursorIcon::Grabbing } else if movable { egui::CursorIcon::Grab } else { egui::CursorIcon::PointingHand });
            if !self.chat.open && !self.dragging {
                // podpowiedź pod kulą: „napisz”
                let g = ui.painter().layout_no_wrap("napisz".into(), egui::FontId::proportional((side * 0.045).clamp(11.0, 15.0)), look::TEXT);
                let c = egui::pos2(cloud_rect.center().x, grab.bottom() + g.size().y);
                let pill = egui::Rect::from_center_size(c, g.size() + egui::vec2(20.0, 8.0));
                ui.painter().rect_filled(pill, pill.height() / 2.0, Color32::from_rgba_unmultiplied(12, 14, 22, 220));
                ui.painter().rect_stroke(pill, pill.height() / 2.0, egui::Stroke::new(1.0, look::LINE), egui::StrokeKind::Inside);
                ui.painter().galley(c - g.size() / 2.0, g, look::TEXT);
            }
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
        let mut x = row.left() + 2.0; // strona Wygląd: przy lewej krawędzi, jak reszta
        let _ = total;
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

    fn hero_ui(&mut self, ui: &mut egui::Ui, orb: f32, full: bool) {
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
            }
            _ => {
                let alive = connected && assistant::mood_from(&self.model) != Mood::Dormant;
                look::orb(ui, orb, self.started.elapsed().as_secs_f32(), alive);
            }
        }
        if !full {
            return;
        }
        ui.add_space(8.0);
        let name_font = if orb > 200.0 { 40.0 } else if orb > 150.0 { 32.0 } else { 26.0 };

        let name = self.model.name.clone();
        if !self.name_dirty {
            self.name_edit = name.clone().unwrap_or_else(|| "Wigner".into());
        }
        let r = ui.add_enabled(
            connected,
            look::bare_edit(&mut self.name_edit, look::light(name_font), if orb > 150.0 { 300.0 } else { 170.0 }, "imię")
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
            let font = look::light(name_font);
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
        ui.add_space(12.0);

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
            let max = if orb > 150.0 { 34 } else { 20 };
            if l.chars().count() > max { format!("{}…", l.chars().take(max - 1).collect::<String>()) } else { l }
        };
        let mic_label = if !connected { "brak połączenia z asystentem" }
            else if self.model.listening == Some(false) { "Nasłuch wyłączony" }
            else { &short };
        let pill = look::mic_pill(ui, mic_label, connected && self.model.listening != Some(false));
        let mut picked = current;
        let mut refresh = false;
        egui::Popup::menu(&pill).show(|ui| {
            ui.set_min_width(300.0);
            ui.selectable_value(&mut picked, None, "domyślny systemowy");
            for d in &devices {
                ui.selectable_value(&mut picked, Some(d.index), format!("{} {}{}", d.name, d.host, if d.default { "  ★" } else { "" }));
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
        // Zasłonięte okno może dostać samą logikę, bez klatki do narysowania.
        while let Ok(msg) = self.rx.try_recv() {
            if matches!(&msg, ClientMsg::Disconnected { .. })
                || matches!(&msg, ClientMsg::Event(e) if !e.replay && matches!(e.kind, EventKind::ListeningConfig { .. }))
            {
                self.listening_change = false;
            }
            self.receive_dictation(&msg);
            self.model.apply(msg);
        }
        // Ostatnia aktywność odracza automatyczną aktualizację widżetu.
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
        if self.hotkey.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.toggle_chat(ctx);
        }
        let grabbable = self.prefs.visible;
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
        if let Some(rx) = &self.quitting {
            use std::sync::mpsc::TryRecvError::{Disconnected, Empty};
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(Disconnected) => Some(Err("przerwany wątek".into())),
                Err(Empty) => None,
            };
            if let Some(result) = result {
                self.quitting = None;
                if let Err(err) = result {
                    self.cmd_status = Some((now_unix(), Err(format!("Nie udało się zamknąć Wignera: {err}"))));
                    self.prefs_open = true;
                } else {
                    let _ = self.prefs.save();
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                }
            }
        }
        self.place_initially(ctx);
        self.apply_window(ctx);
        self.autosave();
        if let Some(t) = tray {
            let name = self.model.name.as_deref().unwrap_or("Wigner");
            let mood = if self.model.connected.is_some() { assistant::mood_from(&self.model) } else { Mood::Dormant };
            let look = match mood {
                Mood::Dormant => TrayLook::Off,
                Mood::Hearing | Mood::Pondering => TrayLook::Hearing,
                Mood::Thinking => TrayLook::Thinking,
                Mood::Speaking => TrayLook::Speaking,
                _ => TrayLook::Idle,
            };
            t.set_look(look, self.model.operating);
            t.set_voice(if self.model.connected.is_some() { self.model.voice_replies } else { None });
            t.set_listening(if self.model.connected.is_some() && !self.listening_change { self.model.listening } else { None });
            if self.model.operating {
                t.set_tooltip(&format!("🔴 {name} steruje komputerem — klik albo Esc = stop"));
            } else if self.model.connected.is_some() && self.model.listening == Some(false) {
                t.set_tooltip(&format!("{name} — nasłuch wyłączony"));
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
        if !self.prefs_open && self.perm_open().is_none() && !self.chat.open {
            self.take_screenshot(&ctx);
        }
        // nie co vsync, tylko z limitem — przy 60+ FPS sama chmura brała ~14% GPU.
        // Niewidoczna albo zasłonięta chmura: 2 klatki/s, tylko żeby zauważyć, że znów ją widać.
        // panel ma własny rytm (odroczony viewport), więc tu liczy się tylko chmura
        let idle = !self.prefs.visible || (self.occluded && self.layer_now() != Layer::Top);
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
        let (open, perm, chat) = match self.st.lock() {
            Ok(mut s) => {
                s.ui(ui);
                if !s.prefs_open || s.page != Page::Assistant || s.model.connected.is_none() || !s.model.devices_switchable { s.studio = None; }
                let ctx = ui.ctx().clone();
                s.chat.apply_visibility(&ctx);
                (s.prefs_open, s.perm_open().is_some(), s.chat.created)
            }
            Err(_) => (false, false, false),
        };
        if chat {
            self.chat_window(ui.ctx());
        }
        // poza blokadą: przy osadzonych viewportach egui wołałoby callback od razu
        if open {
            self.prefs_window(ui.ctx());
        }
        if perm {
            self.perm_window(ui.ctx());
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // przezroczyste tło — widać pulpit
    }

    fn on_exit(&mut self) {
        if let Ok(s) = self.st.lock() {
            // zrzut (--screenshot) ma podmienione addr / pozycję — nie może nadpisać prawdziwych preferencji
            if !s.shooting {
                let _ = s.prefs.save();
            }
        }
    }
}

/// Komenda po ludzku — do krótkiego statusu pod mikrofonem.
fn human(c: &Command) -> String {
    match c {
        Command::SetBrain { brain, model, thinking: Some(t), .. } => format!("{brain} {} · myślenie {}", model.as_deref().unwrap_or(""), if *t { "wł." } else { "wył." }),
        Command::SetBrain { brain, model, effort, .. } => format!("{brain} {}{}", model.as_deref().unwrap_or(""), effort.as_deref().map(|e| format!(" · {e}")).unwrap_or_default()),
        Command::SetVoice { voice: Some(v), .. } => format!("głos {v}"),
        Command::SetVoice { speed: Some(s), .. } => format!("tempo {s:.2}×"),
        Command::SetVoice { steps: Some(s), .. } => format!("jakość {s}"),
        Command::PreviewVoice => "odsłuch".into(),
        Command::SetTtsEngine { engine, .. } => format!("wybór syntezatora {engine}"),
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
        "zitter" => ("zitter", look::ACCENT, "Zitter"),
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
    fn select(&mut self, sel: IntegSel) {
        self.confirm_remove = false;
        self.form_err_since = now_unix();
        self.form = IntegForm { allow: true, ..Default::default() };
        match &sel {
            IntegSel::New(p) => {
                self.form.preset = p.clone();
                let base = match p.as_str() {
                    "mem" => "pamiec", "files" => "pliki", "ha" => "dom", "zitter" => "zitter-browser", _ => "",
                };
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

    /// Strona „Dom i integracje”: siatka kafelków z lewej, szczegóły / formularz w karcie z prawej.
    fn integrations_ui(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width() >= 700.0;
        if wide {
            let panel = 320.0f32.min(ui.available_width() * 0.42);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                let lw = ui.available_width() - panel - 18.0;
                ui.allocate_ui_with_layout(egui::vec2(lw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(lw);
                    self.integ_list(ui);
                });
                ui.allocate_ui_with_layout(egui::vec2(panel, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(panel);
                    crate::kit::card_frame().inner_margin(22).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.integ_detail(ui);
                    });
                });
            });
        } else {
            self.integ_list(ui);
            ui.add_space(14.0);
            crate::kit::card_frame().inner_margin(20).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.integ_detail(ui);
            });
        }
    }

    fn integ_list(&mut self, ui: &mut egui::Ui) {
        // (wybór, ikona, kolor, nazwa, podpis, kropka, podpowiedź)
        let mut tiles: Vec<(IntegSel, &str, Color32, String, String, Color32, String)> = vec![];
        if let Some(h) = self.model.hue.clone().filter(|h| h.paired) {
            tiles.push((IntegSel::Hue, "hue", look::AMBER, "Philips Hue".into(), format!("{} lamp · {} pokoi", h.lights, h.rooms.len()), look::GREEN, String::new()));
        }
        for s in self.model.mcp.clone() {
            let preset = if s.builtin { "pc".to_owned() } else { s.preset.clone() };
            let (glyph, color, _) = preset_look(&preset);
            let (mut sub, dot) = server_sub(&s);
            if s.builtin {
                sub = format!("wbudowane · {sub}");
            }
            let name = if s.builtin { "Komputer".to_owned() } else { s.name.clone() };
            tiles.push((IntegSel::Edit(s.name.clone()), glyph, color, name, sub, dot, s.description.clone()));
        }
        let gap = 12.0;
        let n = crate::kit::fit(ui, 150.0, 4, gap);
        let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor();
        let mut pick = None;
        let count = tiles.len() + 1;
        for start in (0..count).step_by(n) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for i in start..(start + n).min(count) {
                    if let Some((sel, glyph, color, name, sub, dot, tip)) = tiles.get(i) {
                        let r = crate::kit::item_tile(ui, w, glyph, *color, name, sub, *dot, self.integ_sel == *sel);
                        let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
                        if r.clicked() {
                            pick = Some(sel.clone());
                        }
                    } else if crate::kit::add_tile(ui, w, 124.0, self.integ_sel == IntegSel::Gallery).clicked() {
                        pick = Some(IntegSel::Gallery);
                    }
                }
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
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
        presets.extend([("ha", "cały dom · adres i token"), ("zitter", "karty i formularze"),
                        ("mem", "fakty o domownikach"), ("files", "wybrany folder"), ("custom", "polecenie albo adres")]);
        let per = if ui.available_width() >= 330.0 { 2 } else { 1 };
        let w = ((ui.available_width() - 14.0 * (per as f32 - 1.0)) / per as f32).floor();
        let mut pick = None;
        for row in presets.chunks(per) {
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
            let orb = look::hue_orb(ui, 160.0, &state, self.started.elapsed().as_secs_f32());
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
            "zitter" => {
                ui.label(egui::RichText::new("Włącz Zitter Browser Bridge w menu rozszerzeń wybranego profilu. Wigner będzie mógł czytać i obsługiwać karty, także na stronach po zalogowaniu.")
                    .size(15.0).color(look::TEXT2));
            }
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
