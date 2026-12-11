use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use eframe::egui::{self, Color32, RichText};
use wigner_cloud::{CloudSettings, Director, Mood, RenderStats};
use wigner_proto::model::{AssistantModel, Who};
use wigner_proto::{now_unix, ClientMsg, Command, Commander, EventKind};

use wigner_cloud::egui_glue as cloud_view;
use crate::demo::Demo;
use crate::widgets::{self, *};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Live,
    Demo,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Transcript,
    Interruptions,
    Events,
    Log,
    Raw,
}

struct GpuInfo {
    name: String,
    backend: String,
    device_type: String,
    driver: String,
    format: String,
    max_buffer: u64,
    max_tex: u32,
}

pub struct Screenshot {
    pub path: std::path::PathBuf,
    pub after_s: f32,
    pub requested: bool,
}

pub struct DebugApp {
    started: Instant,
    screenshot: Option<Screenshot>,
    addr: String,
    rx: Receiver<ClientMsg>,
    commander: Commander,
    /// Pole edycji imienia; synchronizowane z asystentem, dopóki user w nim nie grzebie.
    name_edit: String,
    name_edit_dirty: bool,
    /// Wynik ostatniej komendy (ok/błąd + kiedy).
    cmd_status: Option<(f64, Result<String, String>)>,
    live: AssistantModel,
    demo: Demo,
    source: Source,

    director: Director,
    settings: CloudSettings,
    mood_override: Option<Mood>,
    audio_override: Option<f32>,
    last_frame: Instant,
    frame_ms: VecDeque<f32>,
    gpu: Option<GpuInfo>,
    render_stats: RenderStats,

    tab: Tab,
    filter: String,
    show_replay: bool,
    show_speakers: bool,
    #[cfg(windows)]
    recordings: crate::recordings::Recordings,
    hide_logs_in_events: bool,
    timeline_s: f64,
    follow: bool,
}

impl DebugApp {
    pub fn new(cc: &eframe::CreationContext<'_>, addr: String, start_demo: bool, screenshot: Option<Screenshot>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let (rx, commander) = wigner_proto::spawn(addr.clone(), move || ctx.request_repaint());
        let settings = CloudSettings::default();
        let gpu = cc.wgpu_render_state.as_ref().map(|rs| {
            cloud_view::install(rs, &settings);
            let i = rs.adapter.get_info();
            let l = rs.device.limits();
            GpuInfo {
                name: i.name,
                backend: format!("{:?}", i.backend),
                device_type: format!("{:?}", i.device_type),
                driver: format!("{} {}", i.driver, i.driver_info),
                format: format!("{:?}", rs.target_format),
                max_buffer: l.max_storage_buffer_binding_size as u64,
                max_tex: l.max_texture_dimension_2d,
            }
        });
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        Self {
            started: Instant::now(),
            screenshot,
            addr,
            rx,
            commander,
            name_edit: String::new(),
            name_edit_dirty: false,
            cmd_status: None,
            live: AssistantModel::default(),
            demo: Demo::default(),
            source: if start_demo { Source::Demo } else { Source::Live },
            director: Director::default(),
            settings,
            mood_override: None,
            audio_override: None,
            last_frame: Instant::now(),
            frame_ms: VecDeque::new(),
            gpu,
            render_stats: RenderStats::default(),
            tab: Tab::Transcript,
            filter: String::new(),
            show_replay: true,
            show_speakers: true,
            #[cfg(windows)]
            recordings: crate::recordings::Recordings::new(),
            hide_logs_in_events: true,
            timeline_s: 60.0,
            follow: true,
        }
    }

    fn model(&self) -> &AssistantModel {
        match self.source {
            Source::Live => &self.live,
            Source::Demo => &self.demo.model,
        }
    }

    fn model_mut(&mut self) -> &mut AssistantModel {
        match self.source {
            Source::Live => &mut self.live,
            Source::Demo => &mut self.demo.model,
        }
    }

    fn pump(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            self.live.apply(msg);
        }
        if self.source == Source::Demo {
            self.demo.tick();
        }
        let fresh = self.model_mut().take_fresh();
        // wyrzuć „świeże” z nieaktywnego źródła, żeby nie kopnęły chmury po przełączeniu
        match self.source {
            Source::Live => drop(self.demo.model.take_fresh()),
            Source::Demo => drop(self.live.take_fresh()),
        }
        wigner_cloud::assistant::react(&mut self.director, &fresh);
    }

    // ------------------------------------------------------------------ panele

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let name = self.model().name.clone().unwrap_or_else(|| "Wigner".into());
            ui.heading(RichText::new(format!("👁 {name} · debug")).strong());
            ui.separator();
            ui.label("źródło:");
            if ui.selectable_value(&mut self.source, Source::Live, "🔌 asystent").clicked() {}
            if ui.selectable_value(&mut self.source, Source::Demo, "🎭 demo").clicked() {}
            if self.source == Source::Demo && ui.small_button("⟲ od nowa").clicked() {
                self.demo.reset();
            }
            ui.separator();
            let addr = self.addr.clone();
            let m = self.model();
            match (m.connected, self.source) {
                (Some(a), Source::Live) => {
                    led(ui, true, GREEN, &format!("połączony z {a}"));
                    if let Some(t) = m.connected_at {
                        ui.label(RichText::new(format!("od {}", fmt_dur(now_unix() - t))).color(DIM));
                    }
                }
                (None, Source::Live) => {
                    led(ui, false, RED, &format!("czekam na {addr}"));
                    if let Some(r) = &m.last_disconnect {
                        ui.label(RichText::new(r).color(DIM).small());
                    }
                }
                (_, Source::Demo) => led(ui, true, AMBER, "demo — udawany asystent"),
            }
            if let Some(pid) = m.pid {
                ui.separator();
                ui.label(format!("PID {pid}"));
                if !m.version.is_empty() {
                    ui.label(RichText::new(&m.version).color(DIM));
                }
            }
            if let Some(s) = &m.boot_status {
                ui.separator();
                ui.spinner();
                ui.label(RichText::new(s).color(AMBER));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let avg = self.frame_ms.iter().sum::<f32>() / self.frame_ms.len().max(1) as f32;
                ui.label(RichText::new(format!("{:.0} FPS · {avg:.2} ms", 1000.0 / avg.max(0.001))).monospace());
                let eps = self.model_mut().events_per_sec();
                ui.label(RichText::new(format!("{eps:.1} zd/s")).monospace().color(DIM));
            });
        });
    }

    /// Komenda do asystenta (albo do udawanego, w trybie demo).
    fn send(&mut self, cmd: Command, what: &str) {
        let res = match self.source {
            Source::Live => self.commander.send(&cmd),
            Source::Demo => {
                self.demo.command(&cmd);
                Ok(())
            }
        };
        self.cmd_status = Some((now_unix(), res.map(|_| format!("wysłano: {what}"))));
    }

    fn settings_section(&mut self, ui: &mut egui::Ui) {
        let (connected, name, devices, current, switchable) = {
            let m = self.model();
            (m.connected.is_some(), m.name.clone(), m.devices.clone(), m.current_device, m.devices_switchable)
        };
        if !self.name_edit_dirty {
            self.name_edit = name.clone().unwrap_or_default();
        }
        egui::CollapsingHeader::new("🛠 Ustawienia asystenta").default_open(true).show(ui, |ui| {
            ui.add_enabled_ui(connected, |ui| {
                // --- imię
                ui.label(RichText::new("imię (na nie reaguje bramka, tak przedstawia się Claude)").small().color(DIM));
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.name_edit).desired_width(160.0).hint_text("np. Wigner"));
                    if r.changed() {
                        self.name_edit_dirty = true;
                    }
                    let new = self.name_edit.trim().to_owned();
                    let valid = !new.is_empty() && new.chars().count() <= 40;
                    let changed = name.as_deref() != Some(new.as_str());
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.add_enabled(valid && changed, egui::Button::new("💾 ustaw")).clicked() || (enter && valid && changed) {
                        self.send(Command::SetName { name: new.clone() }, &format!("imię → {new}"));
                        self.name_edit_dirty = false;
                    }
                    if self.name_edit_dirty && ui.small_button("✖").on_hover_text("cofnij").clicked() {
                        self.name_edit_dirty = false;
                    }
                });

                // --- mikrofon
                ui.add_space(4.0);
                ui.label(RichText::new("źródło dźwięku").small().color(DIM));
                ui.horizontal(|ui| {
                    let label = |idx: Option<i64>| match idx {
                        None => "domyślny systemowy".to_owned(),
                        Some(i) => devices
                            .iter()
                            .find(|d| d.index == i)
                            .map(|d| format!("[{}] {}", d.index, d.name))
                            .unwrap_or_else(|| format!("[{i}] ?")),
                    };
                    let mut picked = current;
                    ui.add_enabled_ui(switchable, |ui| {
                        egui::ComboBox::from_id_salt("mic")
                            .width((ui.available_width() - 48.0).max(80.0))
                            .selected_text(label(current))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut picked, None, "domyślny systemowy");
                                for d in &devices {
                                    let txt = format!("[{}] {}{}", d.index, d.name, if d.default { "  ★" } else { "" });
                                    ui.selectable_value(&mut picked, Some(d.index), txt);
                                }
                            });
                    });
                    if ui.small_button("🔄").on_hover_text("odśwież listę urządzeń").clicked() {
                        self.send(Command::ListDevices, "odśwież urządzenia");
                    }
                    if picked != current {
                        let l = label(picked);
                        self.send(Command::SetDevice { index: picked }, &format!("mikrofon → {l}"));
                    }
                });
                if !switchable && connected {
                    ui.label(RichText::new("asystent leci z pliku (--wav), mikrofonu nie da się zmienić").small().color(AMBER));
                }
                ui.add_space(4.0);
                let brain = self.model().brain.clone();
                if let Some(c) = brain_picker(ui, brain.as_ref()) {
                    let what = format!("{c:?}");
                    self.send(c, &what);
                }
                ui.add_space(4.0);
                let voice = self.model().voice.clone();
                for c in voice_picker(ui, voice.as_ref()) {
                    let what = format!("{c:?}");
                    self.send(c, &what);
                }
                ui.add_space(4.0);
                let rem = self.model().reminders.clone();
                for c in reminders_list(ui, rem.as_deref()) {
                    let what = format!("{c:?}");
                    self.send(c, &what);
                }
                ui.add_space(4.0);
                let mcp = self.model().mcp.clone();
                for c in mcp_list(ui, &mcp) {
                    let what = format!("{c:?}");
                    self.send(c, &what);
                }
            });
            if !connected {
                ui.label(RichText::new("brak połączenia z asystentem").small().color(DIM));
            }
            if let Some((t, r)) = &self.cmd_status {
                if now_unix() - t < 6.0 {
                    match r {
                        Ok(s) => ui.label(RichText::new(format!("✔ {s}")).small().color(GREEN)),
                        Err(e) => ui.label(RichText::new(format!("✖ {e}")).small().color(RED)),
                    };
                }
            }
        });
    }

    fn state_panel(&mut self, ui: &mut egui::Ui) {
        let mood = self.director.mood;
        let col = rgb(mood.look().color_a);
        ui.add_space(4.0);
        ui.label(RichText::new(format!("{} {}", mood.icon(), mood.label().to_uppercase())).size(22.0).strong().color(col));
        ui.label(RichText::new(format!("od {:.1} s{}", self.director.since_change, if self.mood_override.is_some() { " · RĘCZNIE" } else { "" })).color(DIM));
        ui.add_space(6.0);

        self.settings_section(ui);
        let m = self.model();
        egui::CollapsingHeader::new("🚥 Stan").default_open(true).show(ui, |ui| {
            egui::Grid::new("flags").num_columns(2).show(ui, |ui| {
                led(ui, m.connected.is_some(), GREEN, "połączenie");
                led(ui, m.ready, GREEN, "gotowy");
                ui.end_row();
                led(ui, m.vad, CYAN, "VAD: mowa");
                led(ui, m.muted, AMBER, "mikrofon wycisz.");
                ui.end_row();
                led(ui, m.asr_busy, BLUE, "Whisper");
                led(ui, m.gate_busy, AMBER, "bramka");
                ui.end_row();
                led(ui, m.thinking, VIOLET, "Claude myśli");
                led(ui, m.speaking, ORANGE, "TTS mówi");
                ui.end_row();
            });
            if let Some((t, e)) = &m.last_error {
                ui.colored_label(RED, format!("💥 {} — {e}", fmt_clock(*t)));
            }
        });

        egui::CollapsingHeader::new("🎤 Mikrofon").default_open(true).show(ui, |ui| {
            let db = 20.0 * m.level_rms.max(1e-6).log10();
            let live = m.level_live();
            bar(ui, m.level_norm(), if m.muted { DIM } else { CYAN }, None, &format!("RMS {db:>6.1} dBFS{}", if live { "" } else { " (brak danych)" }));
            bar(ui, m.level_peak, CYAN.gamma_multiply(0.6), None, &format!("peak {:.3}", m.level_peak));
            let vals: Vec<f32> = m.levels.iter().map(|(_, r, _)| wigner_proto::model::rms_to_norm(*r)).collect();
            sparkline(ui, 40.0, &vals, 0.0, 1.0, CYAN);
            ui.label(RichText::new("ostatnie 20 s").small().color(DIM));
        });

        egui::CollapsingHeader::new("🚦 Ostatni werdykt bramki").default_open(true).show(ui, |ui| match &m.last_gate {
            Some((text, g)) => {
                ui.label(RichText::new(format!("„{text}”")).italics());
                let verdict = if g.directed { ("🟩 DO MNIE", GREEN) } else { ("⬜ nie do mnie", DIM) };
                ui.colored_label(verdict.1, format!("{}   ({:.0} ms)", verdict.0, g.ms));
                bar(ui, g.p, if g.directed { GREEN } else { DIM }, Some(g.threshold), &format!("p = {:.2}  (próg {:.2})", g.p, g.threshold));
                for (k, v) in &g.signals {
                    let c = if k == "reply_to_human" || k == "phone" { RED } else { AMBER };
                    bar(ui, *v, c, None, &format!("{k} {v:.2}"));
                }
            }
            None => {
                ui.label(RichText::new("jeszcze nic").color(DIM));
            }
        });

        egui::CollapsingHeader::new("⏱ Latencje").default_open(true).show(ui, |ui| {
            egui::Grid::new("lat").num_columns(5).striped(true).show(ui, |ui| {
                for h in ["", "ostatnio", "śr.", "p95", "n"] {
                    ui.label(RichText::new(h).color(DIM));
                }
                ui.end_row();
                for (name, q, unit, k) in [("Whisper", &m.asr_ms, "ms", 1.0), ("bramka", &m.gate_ms, "ms", 1.0), ("Claude", &m.brain_s, "s", 1.0)] {
                    ui.label(name);
                    match summarize(q) {
                        Some(s) => {
                            for v in [s.last, s.avg, s.p95] {
                                ui.label(RichText::new(format!("{:.1} {unit}", v * k)).monospace());
                            }
                            ui.label(s.n.to_string());
                        }
                        None => {
                            for _ in 0..4 {
                                ui.label(RichText::new("—").color(DIM));
                            }
                        }
                    }
                    ui.end_row();
                }
            });
        });

        egui::CollapsingHeader::new("🔢 Liczniki").default_open(false).show(ui, |ui| {
            let c = &m.counters;
            egui::Grid::new("cnt").num_columns(2).striped(true).show(ui, |ui| {
                for (k, v) in [
                    ("zdarzenia", c.events),
                    ("złe linie", c.bad_lines),
                    ("segmenty mowy", c.segments),
                    ("„do mnie”", c.directed),
                    ("„nie do mnie”", c.rejected),
                    ("odpowiedzi", c.replies),
                    ("[CISZA] od Claude'a", c.silent),
                    ("minutniki", c.timers),
                    ("połączenia", c.connects),
                ] {
                    ui.label(k);
                    ui.label(RichText::new(v.to_string()).monospace());
                    ui.end_row();
                }
            });
        });

        egui::CollapsingHeader::new("⏲ Minutniki").default_open(true).show(ui, |ui| {
            let now = now_unix();
            if let Some(rs) = &m.reminders {
                // trwałe minutniki z pliku — pasek dla tych, które wybiją w ciągu godziny
                let soon: Vec<_> = rs.iter().filter(|r| r.due - now < 3600.0).collect();
                if soon.is_empty() {
                    ui.label(RichText::new("nic w ciągu godziny").color(DIM));
                }
                for r in soon {
                    let total = (r.due - r.created).max(0.001);
                    let left = (r.due - now).max(0.0);
                    bar(ui, (1.0 - left / total) as f32, ORANGE, None, &format!("{} — zostało {}", r.text, fmt_dur(left)));
                }
            } else if m.timers.is_empty() {
                ui.label(RichText::new("brak").color(DIM));
            }
            for t in m.timers.iter().filter(|_| m.reminders.is_none()) {
                let total = (t.due - t.started).max(0.001);
                let left = (t.due - now).max(0.0);
                bar(ui, (1.0 - left / total) as f32, ORANGE, None, &format!("{} — zostało {}", t.what, fmt_dur(left)));
            }
        });

        egui::CollapsingHeader::new("⚙ Konfiguracja asystenta").default_open(false).show(ui, |ui| {
            let s = serde_json::to_string_pretty(&m.config).unwrap_or_default();
            ui.label(RichText::new(s).monospace().small());
        });
    }

    fn cloud_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.heading("☁ Chmura");
        ui.label(RichText::new("nastrój").color(DIM));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.mood_override, None, "🤖 auto");
            for md in Mood::ALL {
                ui.selectable_value(&mut self.mood_override, Some(md), format!("{} {}", md.icon(), md.label()));
            }
        });
        ui.horizontal(|ui| {
            let mut manual = self.audio_override.is_some();
            ui.checkbox(&mut manual, "dźwięk ręcznie");
            match (manual, self.audio_override) {
                (true, None) => self.audio_override = Some(0.5),
                (false, Some(_)) => self.audio_override = None,
                _ => {}
            }
            if let Some(a) = &mut self.audio_override {
                ui.add(egui::Slider::new(a, 0.0..=1.0));
            }
        });
        ui.horizontal(|ui| {
            if ui.button("💥 kopnij").clicked() {
                self.director.kick(1.0);
            }
            ui.checkbox(&mut self.settings.paused, "⏸ pauza");
        });
        ui.separator();

        let s = &mut self.settings;
        egui::Grid::new("cloud_settings").num_columns(2).show(ui, |ui| {
            let mut count = s.particle_count;
            ui.label("cząsteczki");
            ui.add(egui::Slider::new(&mut count, 1024..=1_048_576).logarithmic(true));
            ui.end_row();
            if count != s.particle_count {
                s.particle_count = count;
            }
            ui.label("rozmiar");
            ui.add(egui::Slider::new(&mut s.point_size, 0.002..=0.08).logarithmic(true));
            ui.end_row();
            ui.label("jasność");
            ui.add(egui::Slider::new(&mut s.brightness, 0.05..=3.0).logarithmic(true));
            ui.end_row();
            ui.label("smugi");
            ui.add(egui::Slider::new(&mut s.trail, 0.0..=0.97));
            ui.end_row();
            ui.label("ekspozycja");
            ui.add(egui::Slider::new(&mut s.exposure, 0.1..=6.0).logarithmic(true));
            ui.end_row();
            ui.label("kamera: dyst.");
            ui.add(egui::Slider::new(&mut s.camera_distance, 1.5..=10.0));
            ui.end_row();
            ui.label("kamera: FOV");
            ui.add(egui::Slider::new(&mut s.fov_deg, 15.0..=90.0).suffix("°"));
            ui.end_row();
            ui.label("obrót");
            ui.add(egui::Slider::new(&mut s.spin, -1.0..=1.0).suffix(" rad/s"));
            ui.end_row();
            ui.label("tempo czasu");
            ui.add(egui::Slider::new(&mut s.time_scale, 0.05..=4.0).logarithmic(true));
            ui.end_row();
            ui.label("morf (1/s)");
            ui.add(egui::Slider::new(&mut self.director.morph_rate, 0.2..=12.0).logarithmic(true));
            ui.end_row();
        });
        if ui.button("↺ domyślne").clicked() {
            *s = CloudSettings::default();
        }

        egui::CollapsingHeader::new("🎛 Aktualny wygląd").default_open(true).show(ui, |ui| {
            let l = *self.director.look();
            for (name, v) in [("kula", l.weights[0]), ("torus", l.weights[1]), ("pierścienie", l.weights[2]), ("mgławica", l.weights[3])] {
                bar(ui, v, BLUE, None, &format!("{name} {v:.2}"));
            }
            bar(ui, l.energy, AMBER, None, &format!("energia {:.2}", l.energy));
            bar(ui, l.turbulence, AMBER, None, &format!("turbulencja {:.2}", l.turbulence));
            bar(ui, l.swirl, AMBER, None, &format!("wir {:.2}", l.swirl));
            ui.horizontal(|ui| {
                for c in [l.color_a, l.color_b] {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 16.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 3.0, rgb(c));
                }
                ui.label(RichText::new(format!("jasność ×{:.2}", l.brightness)).color(DIM));
            });
        });

        egui::CollapsingHeader::new("🖥 GPU").default_open(true).show(ui, |ui| {
            let rs = &self.render_stats;
            egui::Grid::new("gpu").num_columns(2).striped(true).show(ui, |ui| {
                if let Some(g) = &self.gpu {
                    for (k, v) in [
                        ("karta", g.name.clone()),
                        ("backend", g.backend.clone()),
                        ("typ", g.device_type.clone()),
                        ("sterownik", g.driver.clone()),
                        ("format ekranu", g.format.clone()),
                        ("max storage", format!("{} MB", g.max_buffer / (1 << 20))),
                        ("max tekstura", g.max_tex.to_string()),
                    ] {
                        ui.label(k);
                        ui.label(RichText::new(v).monospace());
                        ui.end_row();
                    }
                }
                for (k, v) in [
                    ("cząsteczki", rs.particles.to_string()),
                    ("workgroupy", format!("{} × 256", rs.workgroups)),
                    ("HDR", format!("{}×{} Rgba16F", rs.hdr_size[0], rs.hdr_size[1])),
                    ("pamięć GPU", format!("{:.1} MB", rs.gpu_bytes as f64 / 1048576.0)),
                    ("prepare CPU", format!("{:.0} µs", rs.prepare_cpu_us)),
                    ("klatki", rs.frames.to_string()),
                    ("realokacje", rs.reallocations.to_string()),
                ] {
                    ui.label(k);
                    ui.label(RichText::new(v).monospace());
                    ui.end_row();
                }
            });
            let ft: Vec<f32> = self.frame_ms.iter().copied().collect();
            ui.label(RichText::new("czas klatki [ms], 0–33").small().color(DIM));
            sparkline(ui, 36.0, &ft, 0.0, 33.3, GREEN);
        });
    }

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Transcript, "📜 Transkrypcja");
            ui.selectable_value(&mut self.tab, Tab::Interruptions, "Wtrącenia");
            ui.selectable_value(&mut self.tab, Tab::Events, "⚡ Zdarzenia");
            ui.selectable_value(&mut self.tab, Tab::Log, "🗒 Log asystenta");
            ui.selectable_value(&mut self.tab, Tab::Raw, "🧾 Złe linie");
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("🔍 filtr").desired_width(180.0));
            ui.checkbox(&mut self.follow, "przewijaj");
            if self.tab == Tab::Transcript {
                ui.checkbox(&mut self.show_speakers, "Pokaż mówców");
            }
            if self.tab == Tab::Events {
                ui.checkbox(&mut self.show_replay, "z powtórką");
                ui.checkbox(&mut self.hide_logs_in_events, "bez `log`");
            }
        });
        ui.separator();
        let filter = self.filter.to_lowercase();
        let pass = |s: &str| filter.is_empty() || s.to_lowercase().contains(&filter);
        let follow = self.follow;
        let m = match self.source {
            Source::Live => &self.live,
            Source::Demo => &self.demo.model,
        };
        let row_h = 18.0;
        let scroll = || egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(follow);
        match self.tab {
            Tab::Transcript => {
                #[cfg(windows)]
                let local = self.source == Source::Live && m.connected.is_some_and(|a| a.ip().is_loopback());
                #[cfg(windows)]
                if local {
                    self.recordings.refresh();
                    if let Some(message) = &self.recordings.error {
                        ui.colored_label(AMBER, message);
                    }
                }
                let rows: Vec<_> = m.transcript.iter().filter(|l| pass(l.caption.as_deref().unwrap_or(&l.text))).collect();
                scroll().show_rows(ui, row_h, rows.len(), |ui, range| {
                    for l in &rows[range] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(fmt_clock(l.t)).monospace().color(DIM));
                            let (who, c) = match l.who {
                                Who::Human => ("🧑", Color32::LIGHT_GRAY),
                                Who::Assistant => ("🤖", ORANGE),
                                Who::System => ("⚙", AMBER),
                            };
                            ui.label(who);
                            #[cfg(windows)]
                            if local && l.who == Who::Human {
                                let path = l.wav.as_deref().and_then(|name| self.recordings.files.get(name));
                                let button = ui.add_enabled(path.is_some(), egui::Button::new("🔊").small())
                                    .on_hover_text("Odtwórz nagranie tego fragmentu")
                                    .on_disabled_hover_text("Nagranie niedostępne");
                                if button.clicked() {
                                    if let Some(path) = path {
                                        self.recordings.error = crate::recordings::play(path).err();
                                    }
                                }
                            }
                            match &l.gate {
                                Some(g) if g.directed => ui.label(RichText::new(format!("🟩 {:.2}", g.p)).monospace().color(GREEN)),
                                Some(g) => ui.label(RichText::new(format!("⬜ {:.2}", g.p)).monospace().color(DIM)),
                                None if l.who == Who::Human => ui.label(RichText::new(" … ").monospace().color(AMBER)),
                                None => ui.label(RichText::new("      ").monospace()),
                            };
                            if self.show_speakers && l.who == Who::Human && !l.speaker_parts.is_empty() {
                                for part in &l.speaker_parts {
                                    ui.label(RichText::new(&part.who).strong().color(CYAN));
                                    ui.label(RichText::new(&part.text).color(c));
                                }
                            } else {
                                if self.show_speakers && l.who == Who::Human {
                                    ui.label(RichText::new("brak oznaczenia").small().color(DIM));
                                }
                                ui.label(RichText::new(l.caption.as_deref().unwrap_or(&l.text)).color(c));
                            }
                            if let (Some(ms), Some(a)) = (l.asr_ms, l.audio_s) {
                                ui.label(RichText::new(format!("[{a:.1} s audio, ASR {ms:.0} ms]")).small().color(DIM));
                            }
                        });
                    }
                });
            }
            Tab::Interruptions => {
                ui.label("Ocena próbna basala · próg przerwania 70%");
                if m.barge_reviews.is_empty() {
                    ui.weak("Wpisy pojawią się, gdy Whisper rozpozna mowę podczas odpowiedzi Wignera.");
                }
                #[cfg(windows)]
                let local = self.source == Source::Live && m.connected.is_some_and(|a| a.ip().is_loopback());
                #[cfg(windows)]
                if local {
                    self.recordings.refresh();
                    if let Some(message) = &self.recordings.error { ui.colored_label(AMBER, message); }
                }
                scroll().show(ui, |ui| {
                    for r in m.barge_reviews.iter().filter(|r| pass(&r.heard) || pass(&r.spoken)) {
                        ui.horizontal_wrapped(|ui| {
                            ui.monospace(fmt_clock(r.sampled));
                            #[cfg(windows)]
                            if local {
                                let path = r.wav.as_ref().and_then(|name| self.recordings.files.get(name));
                                if ui.add_enabled(path.is_some(), egui::Button::new("🔊").small())
                                    .on_hover_text("Odsłuch fragmentu analizowanego przez Whisper")
                                    .on_disabled_hover_text("Nagranie niedostępne").clicked() {
                                    if let Some(path) = path { self.recordings.error = crate::recordings::play(path).err(); }
                                }
                            }
                            ui.strong(&r.heard);
                        });
                        ui.weak(format!("Wigner: {}", if r.spoken.is_empty() { "jeszcze przed odtworzeniem" } else { &r.spoken }));
                        if let (Some(stop), Some(score)) = (r.would_interrupt, r.score) {
                            ui.label(format!("Basal: {} ({:.0}%)", if stop { "przerwałby" } else { "mówiłby dalej" }, 100.0 * score));
                        } else { ui.colored_label(AMBER, format!("Brak oceny: {}", r.error.as_deref().unwrap_or("brak wyniku"))); }
                        ui.label(if r.interrupted { "Wigner przerwał" } else { "Wigner nie przerwał" });
                        if let Some(e) = &r.audio_error { ui.colored_label(AMBER, e); }
                        ui.separator();
                    }
                });
            }
            Tab::Events => {
                let show_replay = self.show_replay;
                let hide_logs = self.hide_logs_in_events;
                let rows: Vec<_> = m
                    .events
                    .iter()
                    .filter(|e| (show_replay || !e.replay) && !(hide_logs && matches!(e.kind, EventKind::Log { .. })) && pass(&e.raw))
                    .collect();
                scroll().show_rows(ui, row_h, rows.len(), |ui, range| {
                    for e in &rows[range] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(fmt_clock(e.t)).monospace().color(DIM));
                            if e.replay {
                                ui.label(RichText::new("↺").color(DIM)).on_hover_text("z powtórki po połączeniu");
                            }
                            ui.label(RichText::new(format!("{:<11}", e.kind.name())).monospace().color(event_color(&e.kind)));
                            ui.label(RichText::new(&e.raw).monospace().small().color(Color32::from_gray(170)));
                        });
                    }
                });
            }
            Tab::Log => {
                let rows: Vec<_> = m.log.iter().filter(|l| pass(&l.msg)).collect();
                scroll().show_rows(ui, row_h, rows.len(), |ui, range| {
                    for l in &rows[range] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(fmt_clock(l.t)).monospace().color(DIM));
                            ui.label(&l.icon);
                            ui.label(RichText::new(&l.msg).monospace());
                        });
                    }
                });
            }
            Tab::Raw => {
                let rows: Vec<_> = m.bad_lines.iter().filter(|(l, _)| pass(l)).collect();
                if rows.is_empty() {
                    ui.label(RichText::new("Żadnych śmieci w protokole. 👌").color(DIM));
                }
                scroll().show_rows(ui, row_h, rows.len(), |ui, range| {
                    for (l, e) in &rows[range] {
                        ui.horizontal(|ui| {
                            ui.colored_label(RED, e);
                            ui.label(RichText::new(l).monospace().small());
                        });
                    }
                });
            }
        }
    }

    fn central(&mut self, ui: &mut egui::Ui, frame_dt: f32) {
        let timeline_h = 150.0;
        let avail = ui.available_rect_before_wrap();
        let cloud_rect = egui::Rect::from_min_max(avail.min, egui::pos2(avail.max.x, (avail.max.y - timeline_h).max(avail.min.y + 80.0)));

        // tło pod chmurą — chmura sama jest przezroczysta (premultiplied), jak będzie w widgecie
        ui.painter().rect_filled(cloud_rect, 8.0, Color32::from_rgb(6, 7, 12));

        let m = self.model();
        let mood = self.mood_override.unwrap_or_else(|| wigner_cloud::assistant::mood_from(m));
        let audio = match self.audio_override {
            Some(a) => Some(a),
            None => wigner_cloud::assistant::audio_from(m, mood),
        };
        let cf = self.director.step(frame_dt, mood, audio);
        cloud_view::paint(ui, cloud_rect, cf, &self.settings);

        // podpis w rogu
        let p = ui.painter_at(cloud_rect);
        p.text(
            cloud_rect.left_top() + egui::vec2(12.0, 10.0),
            egui::Align2::LEFT_TOP,
            format!("{} {}   audio {:.2}   puls {:.2}", mood.icon(), mood.label(), cf.audio, cf.pulse),
            egui::FontId::monospace(12.0),
            Color32::from_gray(150),
        );

        ui.allocate_rect(cloud_rect, egui::Sense::hover());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("🕒 Oś czasu pipeline'u").strong());
            for s in [30.0, 60.0, 120.0, 300.0] {
                ui.selectable_value(&mut self.timeline_s, s, format!("{s:.0} s"));
            }
        });
        let m = self.model();
        widgets::timeline(ui, m, self.timeline_s, now_unix());
    }
}

impl DebugApp {
    fn maybe_screenshot(&mut self, ctx: &egui::Context) {
        let Some(sh) = &mut self.screenshot else { return };
        if sh.requested || self.started.elapsed().as_secs_f32() < sh.after_s {
            return;
        }
        sh.requested = true;
        let path = sh.path.clone();
        let ctx2 = ctx.clone();
        ctx.request_screenshot(move |img| {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            match image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|i| i.save(&path)) {
                Some(Ok(())) => eprintln!("zrzut: {}", path.display()),
                Some(Err(e)) => eprintln!("zrzut się nie zapisał: {e}"),
                None => eprintln!("zrzut: zły rozmiar bufora"),
            }
            ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx2.request_repaint();
        });
    }
}

fn event_color(k: &EventKind) -> Color32 {
    match k {
        EventKind::Vad { .. } | EventKind::Segment { .. } => CYAN,
        EventKind::Asr { .. } => BLUE,
        EventKind::Gate { directed: true, .. } => GREEN,
        EventKind::Gate { .. } => AMBER,
        EventKind::BrainStart | EventKind::BrainEnd { .. } => VIOLET,
        EventKind::TtsStart { .. } | EventKind::TtsEnd => ORANGE,
        EventKind::Error { .. } => RED,
        EventKind::Hello { .. } | EventKind::Ready | EventKind::Status { .. } => GREEN,
        _ => Color32::GRAY,
    }
}

impl eframe::App for DebugApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        if self.frame_ms.len() >= 240 {
            self.frame_ms.pop_front();
        }
        self.frame_ms.push_back(dt * 1000.0);

        self.pump();
        if let Some(rs) = frame.wgpu_render_state() {
            if let Some(s) = cloud_view::stats(rs) {
                self.render_stats = s;
            }
        }

        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        egui::Panel::left("state").resizable(true).default_size(340.0).size_range(260.0..=560.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.state_panel(ui));
        });
        egui::Panel::right("cloud").resizable(true).default_size(330.0).size_range(260.0..=520.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.cloud_panel(ui));
        });
        egui::Panel::bottom("bottom").resizable(true).default_size(240.0).show(ui, |ui| self.bottom_panel(ui));
        egui::CentralPanel::default().show(ui, |ui| self.central(ui, dt));

        self.maybe_screenshot(ui.ctx());
        // chmura żyje cały czas
        ui.ctx().request_repaint();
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
    crate::tts_picker::show(ui, v, &mut out);
    if !v.available || v.engine == "phonon" {
        ui.label(egui::RichText::new(format!("głos: {}", v.engine)).small().weak());
        if ui.button("🔊 posłuchaj").clicked() {
            out.push(Command::PreviewVoice);
        }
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
            out.push(Command::SetVoice { voice: Some(pick), speed: None, steps: None, volume: None });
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
        out.push(Command::SetVoice { voice: None, speed: Some(speed), steps: None, volume: None });
    }
    if (r2.drag_stopped() || (r2.changed() && !r2.dragged())) && steps != v.steps {
        out.push(Command::SetVoice { voice: None, speed: None, steps: Some(steps), volume: None });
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
