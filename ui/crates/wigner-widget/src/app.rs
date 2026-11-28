use std::sync::mpsc::Receiver;
use std::time::Instant;

use eframe::egui::{self, Color32, RichText, ViewportCommand, ViewportId};
use wigner_cloud::egui_glue;
use wigner_cloud::{assistant, CloudSettings, Director, Mood};
use wigner_proto::{now_unix, AssistantModel, ClientMsg, Command, Commander};

use crate::prefs::{Layer, Prefs};
use crate::tray::{Tray, TrayAction};

const PREFS_VIEWPORT: &str = "wigner-prefs";
/// Promień „chwytliwej” części chmury jako ułamek boku kwadratu.
const CLOUD_GRAB_RADIUS: f32 = 0.34;

pub struct WidgetApp {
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
    tray: Option<Tray>,
    tray_error: Option<String>,

    prefs_open: bool,
    name_edit: String,
    name_dirty: bool,
    cmd_status: Option<(f64, Result<String, String>)>,
    /// Napis: tekst + kiedy przestał być mówiony (do wygaszania).
    subtitle: Option<(String, Option<f64>)>,
    started: Instant,
    win: crate::zorder::WinTweaks,
    applied_through: Option<bool>,
    hover_cloud: bool,
    dragging: bool,
    screenshot: Option<(std::path::PathBuf, f32)>,
}

impl WidgetApp {
    pub fn new(cc: &eframe::CreationContext<'_>, prefs: Prefs, open_prefs: bool, screenshot: Option<(std::path::PathBuf, f32)>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let (rx, commander) = wigner_proto::spawn(prefs.addr.clone(), move || ctx.request_repaint());
        if let Some(rs) = cc.wgpu_render_state.as_ref() {
            egui_glue::install(rs, &cloud_settings(&prefs));
        }
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let (tray, tray_error) = match Tray::new(&cc.egui_ctx, prefs.visible, prefs.locked) {
            Ok(t) => (Some(t), None),
            Err(e) => (None, Some(e)),
        };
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
            tray,
            tray_error,
            prefs_open: open_prefs,
            name_edit: String::new(),
            name_dirty: false,
            cmd_status: None,
            subtitle: None,
            started: Instant::now(),
            win: Default::default(),
            applied_through: None,
            hover_cloud: false,
            dragging: false,
            screenshot,
        }
    }

    fn send(&mut self, cmd: Command, what: &str) {
        let r = self.commander.send(&cmd).map(|_| format!("wysłano: {what}"));
        self.cmd_status = Some((now_unix(), r));
    }

    /// Wysyła do okna tylko to, co się zmieniło w preferencjach.
    fn apply_window(&mut self, ctx: &egui::Context) {
        let p = &self.prefs;
        let a = self.applied.as_ref();
        let cmd = |c| ctx.send_viewport_cmd_to(ViewportId::ROOT, c);
        if a.is_none_or(|a| a.layer != p.layer) {
            cmd(ViewportCommand::WindowLevel(p.layer.level()));
        }
        if a.is_none_or(|a| a.window_size() != p.window_size()) {
            cmd(ViewportCommand::InnerSize(p.window_size().into()));
        }
        self.applied = Some(p.clone());
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        let Some(tray) = &self.tray else { return };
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
                    let _ = self.prefs.save();
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                }
            }
        }
        // checkboxy w menu mają odzwierciedlać stan (mógł się zmienić w preferencjach)
        tray.visible.set_checked(self.prefs.visible);
        tray.locked.set_checked(self.prefs.locked);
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

    fn cloud(&mut self, ui: &mut egui::Ui) {
        let dt = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        let full = ui.max_rect();
        let side = full.width();
        let cloud_rect = egui::Rect::from_min_size(full.min, egui::vec2(side, side));

        let mood = assistant::mood_from(&self.model);
        let audio = assistant::audio_from(&self.model, mood);
        let frame = self.director.step(dt, mood, audio);
        if self.prefs.visible {
            egui_glue::paint(ui, cloud_rect, frame, &cloud_settings(&self.prefs));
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

    // ------------------------------------------------------------------ preferencje

    fn prefs_window(&mut self, ctx: &egui::Context) {
        if !self.prefs_open {
            return;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title("Wigner · preferencje")
            .with_inner_size([440.0, 640.0])
            .with_min_inner_size([360.0, 400.0]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of(PREFS_VIEWPORT), builder, |ui, _class| {
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                self.prefs_open = false;
            }
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.prefs_ui(ui));
            });
        });
    }

    fn prefs_ui(&mut self, ui: &mut egui::Ui) {
        let m = &self.model;
        let name = m.name.clone().unwrap_or_else(|| "Wigner".into());
        ui.horizontal(|ui| {
            let mood = assistant::mood_from(m);
            ui.heading(RichText::new(format!("👁 {name}")).strong());
            ui.label(RichText::new(format!("{} {}", mood.icon(), mood.label())).color(egui::Color32::GRAY));
        });
        match m.connected {
            Some(a) => ui.label(RichText::new(format!("🟢 połączony z asystentem ({a})")).small()),
            None => ui.label(RichText::new(format!("🔴 czekam na asystenta na {}", self.prefs.addr)).small().color(Color32::LIGHT_RED)),
        };
        if let Some(e) = &self.tray_error {
            ui.colored_label(Color32::LIGHT_RED, format!("tray nie wstał: {e}"));
        }
        ui.separator();

        ui.heading("☁ Chmura");
        let p = &mut self.prefs;
        ui.checkbox(&mut p.visible, "pokaż chmurę");
        ui.checkbox(&mut p.locked, "zablokuj pozycję (normalnie: chwyć chmurę i przeciągnij)");
        ui.checkbox(&mut p.subtitles, "napisy, gdy asystent mówi");
        ui.label("warstwa:");
        for l in [Layer::Desktop, Layer::Normal, Layer::Top] {
            ui.radio_value(&mut p.layer, l, l.label());
        }
        egui::Grid::new("look").num_columns(2).show(ui, |ui| {
            ui.label("rozmiar");
            ui.add(egui::Slider::new(&mut p.size, 120.0..=900.0).suffix(" pt"));
            ui.end_row();
            ui.label("cząsteczki");
            ui.add(egui::Slider::new(&mut p.particles, 4096..=262_144).logarithmic(true));
            ui.end_row();
            ui.label("jasność");
            ui.add(egui::Slider::new(&mut p.brightness, 0.05..=2.0).logarithmic(true));
            ui.end_row();
            ui.label("wielkość iskier");
            ui.add(egui::Slider::new(&mut p.point_size, 0.004..=0.04).logarithmic(true));
            ui.end_row();
            ui.label("smugi");
            ui.add(egui::Slider::new(&mut p.trail, 0.0..=0.95));
            ui.end_row();
            ui.label("klatki / s");
            ui.add(egui::Slider::new(&mut p.fps, 10..=120));
            ui.end_row();
            ui.label("obrót");
            ui.add(egui::Slider::new(&mut p.spin, -1.0..=1.0));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("↘ wróć do rogu ekranu").clicked() {
                p.pos = None;
                self.placed = false;
            }
            if ui.button("↺ domyślne").clicked() {
                let addr = p.addr.clone();
                *p = Prefs { addr, ..Prefs::default() };
                self.placed = false;
            }
        });

        ui.separator();
        ui.heading("🛠 Asystent");
        self.assistant_ui(ui);

        ui.separator();
        ui.label(RichText::new(format!("preferencje: {}", Prefs::path().display())).small().color(Color32::GRAY));
        ui.label(RichText::new("adres asystenta zmienisz w pliku albo --addr; wymaga restartu widgetu").small().color(Color32::GRAY));
    }

    fn assistant_ui(&mut self, ui: &mut egui::Ui) {
        let connected = self.model.connected.is_some();
        let name = self.model.name.clone();
        let devices = self.model.devices.clone();
        let current = self.model.current_device;
        let switchable = self.model.devices_switchable;
        if !self.name_dirty {
            self.name_edit = name.clone().unwrap_or_default();
        }
        ui.add_enabled_ui(connected, |ui| {
            ui.horizontal(|ui| {
                ui.label("imię");
                let r = ui.add(egui::TextEdit::singleline(&mut self.name_edit).desired_width(160.0));
                if r.changed() {
                    self.name_dirty = true;
                }
                let new = self.name_edit.trim().to_owned();
                let ok = !new.is_empty() && new.chars().count() <= 40 && name.as_deref() != Some(new.as_str());
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.add_enabled(ok, egui::Button::new("💾 ustaw")).clicked() || (enter && ok) {
                    self.send(Command::SetName { name: new.clone() }, &format!("imię → {new}"));
                    self.name_dirty = false;
                }
            });
            ui.horizontal(|ui| {
                ui.label("mikrofon");
                let label = |idx: Option<i64>| match idx {
                    None => "domyślny systemowy".to_owned(),
                    Some(i) => devices.iter().find(|d| d.index == i).map(|d| format!("[{}] {}", d.index, d.name)).unwrap_or(format!("[{i}] ?")),
                };
                let mut picked = current;
                ui.add_enabled_ui(switchable, |ui| {
                    egui::ComboBox::from_id_salt("mic")
                        .width((ui.available_width() - 48.0).max(80.0))
                        .selected_text(label(current))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut picked, None, "domyślny systemowy");
                            for d in &devices {
                                ui.selectable_value(&mut picked, Some(d.index), format!("[{}] {}{}", d.index, d.name, if d.default { "  ★" } else { "" }));
                            }
                        });
                });
                if ui.small_button("🔄").clicked() {
                    self.send(Command::ListDevices, "odśwież urządzenia");
                }
                if picked != current {
                    let l = label(picked);
                    self.send(Command::SetDevice { index: picked }, &format!("mikrofon → {l}"));
                }
            });
            ui.add_space(4.0);
            if let Some(c) = brain_picker(ui, self.model.brain.as_ref()) {
                let what = format!("{c:?}");
                self.send(c, &what);
            }
            ui.add_space(4.0);
            for c in voice_picker(ui, self.model.voice.as_ref()) {
                let what = format!("{c:?}");
                self.send(c, &what);
            }
            ui.add_space(4.0);
            let rem = self.model.reminders.clone();
            for c in reminders_list(ui, rem.as_deref()) {
                let what = format!("{c:?}");
                self.send(c, &what);
            }
            ui.add_space(4.0);
            let mcp = self.model.mcp.clone();
            for c in mcp_list(ui, &mcp) {
                let what = format!("{c:?}");
                self.send(c, &what);
            }
        });
        if let Some((t, r)) = &self.cmd_status {
            if now_unix() - t < 6.0 {
                match r {
                    Ok(s) => ui.colored_label(Color32::LIGHT_GREEN, format!("✔ {s}")),
                    Err(e) => ui.colored_label(Color32::LIGHT_RED, format!("✖ {e}")),
                };
            }
        }
    }
}

fn cloud_settings(p: &Prefs) -> CloudSettings {
    CloudSettings {
        particle_count: p.particles,
        point_size: p.point_size,
        brightness: p.brightness,
        trail: p.trail,
        spin: p.spin,
        ..CloudSettings::default()
    }
}

impl eframe::App for WidgetApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.prefs.layer == Layer::Desktop {
            self.win.keep_at_bottom(frame);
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
        while let Ok(msg) = self.rx.try_recv() {
            self.model.apply(msg);
        }
        let fresh = self.model.take_fresh();
        assistant::react(&mut self.director, &fresh);
        self.handle_tray(ctx);
        self.place_initially(ctx);
        self.apply_window(ctx);
        self.autosave();
        if let Some(t) = &self.tray {
            let name = self.model.name.as_deref().unwrap_or("Wigner");
            let mood = if self.model.connected.is_some() { assistant::mood_from(&self.model) } else { Mood::Dormant };
            t.set_tooltip(&format!("{name} — {}", mood.label()));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::no_frame().show(ui, |ui| self.cloud(ui));
        let ctx = ui.ctx().clone();
        self.prefs_window(&ctx);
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
        // nie co vsync, tylko z limitem — przy 60+ FPS sama chmura brała ~14% GPU
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(1.0 / self.prefs.fps.clamp(5, 144) as f32));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // przezroczyste tło — widać pulpit
    }

    fn on_exit(&mut self) {
        let _ = self.prefs.save();
    }
}

/// Wybór mózgu (Claude / Codex), modelu i effortu. Zwraca komendę, jeśli user coś zmienił.
pub fn brain_picker(ui: &mut egui::Ui, info: Option<&wigner_proto::model::BrainInfo>) -> Option<wigner_proto::Command> {
    let Some(b) = info else {
        ui.label(egui::RichText::new("mózg: czekam na asystenta…").small().weak());
        return None;
    };
    let mut cmd = None;
    ui.horizontal(|ui| {
        ui.label("mózg");
        for (kind, label) in [("claude", "🟠 Claude"), ("codex", "🟢 Codex")] {
            let has = b.options.get(kind).is_some_and(|o| !o.is_empty());
            if ui.add_enabled(has, egui::Button::selectable(b.brain == kind, label)).clicked() && b.brain != kind {
                cmd = Some(wigner_proto::Command::SetBrain { brain: kind.into(), model: None, effort: None, thinking: None });
            }
        }
    });
    let models = b.options.get(&b.brain).cloned().unwrap_or_default();
    let efforts = b.efforts.get(&b.brain).cloned().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("model");
        let mut m = b.model.clone();
        egui::ComboBox::from_id_salt("brain_model").selected_text(&m).show_ui(ui, |ui| {
            for o in &models {
                ui.selectable_value(&mut m, o.clone(), o);
            }
        });
        if m != b.model {
            cmd = Some(wigner_proto::Command::SetBrain { brain: b.brain.clone(), model: Some(m), effort: b.effort.clone(), thinking: None });
        }
        if !efforts.is_empty() && b.thinking {
            ui.label("effort");
            let mut e = b.effort.clone().unwrap_or_default();
            egui::ComboBox::from_id_salt("brain_effort").selected_text(&e).show_ui(ui, |ui| {
                for o in &efforts {
                    ui.selectable_value(&mut e, o.clone(), o);
                }
            });
            if Some(&e) != b.effort.as_ref() {
                cmd = Some(wigner_proto::Command::SetBrain { brain: b.brain.clone(), model: Some(b.model.clone()), effort: Some(e), thinking: None });
            }
        }
    });
    let mut think = b.thinking;
    if ui.checkbox(&mut think, "myślenie (wolniej, dokładniej)").changed() {
        cmd = Some(wigner_proto::Command::SetBrain {
            brain: b.brain.clone(),
            model: Some(b.model.clone()),
            effort: b.effort.clone(),
            thinking: Some(think),
        });
    }
    cmd
}

/// Głos: wybór stylu, tempo, jakość i odsłuch. Suwaki wysyłają dopiero po puszczeniu.
pub fn voice_picker(ui: &mut egui::Ui, info: Option<&wigner_proto::model::VoiceInfo>) -> Vec<wigner_proto::Command> {
    use wigner_proto::Command;
    let mut out = Vec::new();
    let Some(v) = info else {
        ui.label(egui::RichText::new("głos: czekam na asystenta…").small().weak());
        return out;
    };
    if !v.available {
        ui.label(egui::RichText::new(format!("głos: {} (serwer TTS nie działa — bez wyboru głosu)", v.engine)).small().weak());
        return out;
    }
    let label = |s: &str| match s.chars().next() {
        Some('M') => format!("{s} · męski"),
        Some('F') => format!("{s} · żeński"),
        _ => s.to_owned(),
    };
    ui.horizontal(|ui| {
        ui.label("głos");
        let cur = v.voice.clone().unwrap_or_default();
        let mut pick = cur.clone();
        egui::ComboBox::from_id_salt("voice_style").selected_text(label(&cur)).show_ui(ui, |ui| {
            for s in &v.voices {
                ui.selectable_value(&mut pick, s.clone(), label(s));
            }
        });
        if pick != cur {
            out.push(Command::SetVoice { voice: Some(pick), speed: None, steps: None });
        }
        if ui.button("🔊 posłuchaj").clicked() {
            out.push(Command::PreviewVoice);
        }
    });
    let id = ui.make_persistent_id("voice_sliders");
    let (mut speed, mut steps) = ui.data(|d| d.get_temp::<(f32, u32)>(id)).unwrap_or((v.speed, v.steps));
    if !ui.ctx().input(|i| i.pointer.any_down()) {
        (speed, steps) = (v.speed, v.steps); // poza przeciąganiem pokazujemy to, co ma asystent
    }
    let r1 = ui.add(egui::Slider::new(&mut speed, 0.7..=2.0).step_by(0.05).text("tempo").custom_formatter(|x, _| format!("{x:.2}×")));
    let r2 = ui.add(egui::Slider::new(&mut steps, 5..=12).text("jakość (kroki)"));
    ui.data_mut(|d| d.insert_temp(id, (speed, steps)));
    if (r1.drag_stopped() || (r1.changed() && !r1.dragged())) && (speed - v.speed).abs() > 0.001 {
        out.push(Command::SetVoice { voice: None, speed: Some(speed), steps: None });
    }
    if (r2.drag_stopped() || (r2.changed() && !r2.dragged())) && steps != v.steps {
        out.push(Command::SetVoice { voice: None, speed: None, steps: Some(steps) });
    }
    out
}


/// Przypomnienia i minutniki: co i kiedy, z przyciskiem usunięcia.
pub fn reminders_list(ui: &mut egui::Ui, items: Option<&[wigner_proto::event::Reminder]>) -> Vec<wigner_proto::Command> {
    use wigner_proto::Command;
    let mut out = Vec::new();
    ui.label(egui::RichText::new("przypomnienia i minutniki").small().weak());
    let Some(items) = items else {
        ui.label(egui::RichText::new("czekam na asystenta…").small().weak());
        return out;
    };
    if items.is_empty() {
        ui.label(egui::RichText::new("brak — powiedz np. „przypomnij mi jutro o dziewiątej o lekach”").small().weak());
    }
    let now = wigner_proto::now_unix();
    for r in items {
        ui.horizontal(|ui| {
            if ui.small_button("🗑").on_hover_text("usuń").clicked() {
                out.push(Command::RemoveReminder { id: r.id.clone() });
            }
            let icon = if r.kind == "minutnik" { "⏲" } else if r.repeat != "none" && !r.repeat.is_empty() { "🔁" } else { "⏰" };
            let left = r.due - now;
            let when = if left < 3600.0 {
                format!("za {}:{:02}", (left.max(0.0) / 60.0) as u64, (left.max(0.0) % 60.0) as u64)
            } else {
                r.label.split(':').take(2).collect::<Vec<_>>().join(":")
            };
            ui.label(egui::RichText::new(when).monospace());
            ui.label(format!("{icon} {}", r.text));
        });
    }
    out
}

/// Serwery MCP: stan w sesji mózgu, włącz/wyłącz własne, przeładuj plik.
pub fn mcp_list(ui: &mut egui::Ui, servers: &[wigner_proto::event::McpServer]) -> Vec<wigner_proto::Command> {
    use wigner_proto::Command;
    let mut out = Vec::new();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("serwery MCP (data/mcp_servers.json)").small().weak());
        if ui.small_button("🔄").on_hover_text("przeczytaj plik od nowa (nowa sesja mózgu)").clicked() {
            out.push(Command::ReloadMcp);
        }
    });
    if servers.is_empty() {
        ui.label(egui::RichText::new("czekam na asystenta…").small().weak());
    }
    for s in servers {
        ui.horizontal(|ui| {
            let mut on = s.enabled;
            let r = ui.add_enabled(!s.builtin, egui::Checkbox::without_text(&mut on));
            if r.changed() {
                out.push(Command::SetMcp { name: s.name.clone(), enabled: on });
            }
            let (dot, col) = match (s.enabled, s.status.as_deref()) {
                (false, _) => ("○", egui::Color32::GRAY),
                (true, Some("connected")) => ("●", egui::Color32::from_rgb(110, 220, 140)),
                (true, Some("failed")) | (true, Some("authenticationrequired")) => ("●", egui::Color32::from_rgb(240, 100, 100)),
                _ => ("◌", egui::Color32::from_rgb(240, 190, 90)),
            };
            ui.colored_label(col, dot).on_hover_text(s.status.clone().unwrap_or_else(|| "jeszcze nie wiadomo".into()));
            ui.label(egui::RichText::new(&s.name).strong());
            if s.tools > 0 {
                ui.label(egui::RichText::new(format!("{} narzędzi", s.tools)).small().weak());
            }
        })
        .response
        .on_hover_text(&s.description);
    }
    out
}
