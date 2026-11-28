use std::sync::mpsc::Receiver;
use std::time::Instant;

use eframe::egui::{self, Color32, ViewportCommand, ViewportId};
use wigner_cloud::egui_glue;
use wigner_cloud::{assistant, CloudSettings, Director, Mood};
use wigner_proto::{now_unix, AssistantModel, ClientMsg, Command, Commander};

use crate::look;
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
    rem_time: String,
    rem_text: String,
    rem_repeat: usize,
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
}

impl WidgetApp {
    pub fn new(cc: &eframe::CreationContext<'_>, prefs: Prefs, open_prefs: bool, screenshot: Option<(std::path::PathBuf, f32)>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let (rx, commander) = wigner_proto::spawn(prefs.addr.clone(), move || ctx.request_repaint());
        if let Some(rs) = cc.wgpu_render_state.as_ref() {
            egui_glue::install(rs, &cloud_settings(&prefs));
        }
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        look::install_fonts(&cc.egui_ctx);
        look::install_style(&cc.egui_ctx);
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
            rem_time: "18:00".into(),
            rem_text: String::new(),
            rem_repeat: 0,
            subtitle: None,
            started: Instant::now(),
            win: Default::default(),
            applied_through: None,
            hover_cloud: false,
            dragging: false,
            screenshot,
            render_state: cc.wgpu_render_state.clone(),
            cloud_frame: None,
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
        self.cloud_frame = Some(frame);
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

    // ------------------------------------------------------------------ preferencje („2099”)

    fn prefs_window(&mut self, ctx: &egui::Context) {
        if !self.prefs_open {
            return;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title("Wigner")
            .with_inner_size([960.0, 760.0])
            .with_min_inner_size([380.0, 480.0]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of(PREFS_VIEWPORT), builder, |ui, _class| {
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                self.prefs_open = false;
            }
            // kula oddycha, odliczanie minutników leci
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(look::BG))
                .show(ui, |ui| self.prefs_ui(ui));
        });
    }

    fn prefs_ui(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width() >= 760.0;
        if wide {
            let full = ui.available_rect_before_wrap();
            let left = egui::Rect::from_min_size(full.min, egui::vec2(380.0, full.height()));
            let right = egui::Rect::from_min_max(egui::pos2(full.min.x + 380.0, full.min.y), full.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Center)), |ui| {
                ui.add_space(((full.height() - 470.0) / 2.0).max(24.0));
                self.hero_ui(ui, 280.0);
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin { left: 8, right: 48, top: 44, bottom: 40 })
                        .show(ui, |ui| self.controls_ui(ui, true));
                });
            });
        } else {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    self.hero_ui(ui, 170.0);
                });
                egui::Frame::new()
                    .inner_margin(egui::Margin { left: 30, right: 30, top: 18, bottom: 32 })
                    .show(ui, |ui| self.controls_ui(ui, false));
            });
        }
    }

    /// Kula, imię (edytowane w miejscu) i mikrofon.
    fn hero_ui(&mut self, ui: &mut egui::Ui, orb: f32) {
        let connected = self.model.connected.is_some();
        // podgląd = prawdziwa chmura z GPU (osobne cząstki, te same ustawienia i nastrój), nie atrapa
        match (&self.render_state, self.cloud_frame) {
            (Some(rs), Some(frame)) => {
                let settings = cloud_settings(&self.prefs);
                if !egui_glue::has_slot(rs, 1) {
                    egui_glue::install_slot(rs, 1, &settings);
                }
                let (rect, _) = ui.allocate_exact_size(egui::vec2(orb, orb), egui::Sense::hover());
                egui_glue::paint_slot(ui, rect, frame, &settings, 1);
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
        r.on_hover_text("imię — na nie reaguje asystent");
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
            two_cols(ui, wide, |ui| look::slider(ui, "size", "rozmiar", &mut t_size, &format!("{size:.0}")),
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
            if look::chip(ui, "◉", "widoczna", p.visible, look::ACCENT).clicked() {
                p.visible = !p.visible;
            }
            if look::chip(ui, "CC", "napisy", p.subtitles, look::ACCENT).clicked() {
                p.subtitles = !p.subtitles;
            }
            let top = p.layer == Layer::Top;
            if look::chip(ui, "▲", "na wierzchu", top, look::ACCENT).on_hover_text("inaczej: pod oknami, na pulpicie").clicked() {
                p.layer = if top { Layer::Desktop } else { Layer::Top };
            }
            if look::chip(ui, "◆", "przypnij", p.locked, look::ACCENT).on_hover_text("przypięta: klik przelatuje do pulpitu").clicked() {
                p.locked = !p.locked;
            }
        });
        ui.add_space(gap);

        // ---------------- MCP
        ui.horizontal(|ui| {
            look::section(ui, "serwery mcp");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::icon_button(ui, look::Icon::Refresh, 26.0, false).on_hover_text("przeczytaj data/mcp_servers.json od nowa").clicked() {
                    self.send(Command::ReloadMcp, "przeładuj MCP");
                }
            });
        });
        let servers = self.model.mcp.clone();
        let mut mcp_cmd = None;
        ui.horizontal_wrapped(|ui| {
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
        if let Some(c) = mcp_cmd {
            let what = human(&c);
            self.send(c, &what);
        }
        ui.add_space(gap);

        // ---------------- przypomnienia
        look::section(ui, "przypomnienia");
        let now = now_unix();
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
    }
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

/// Komenda po ludzku — do krótkiego statusu pod mikrofonem.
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
