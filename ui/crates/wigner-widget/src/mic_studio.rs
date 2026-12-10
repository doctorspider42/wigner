use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

use eframe::egui;
use serde::Deserialize;
use serde_json::{json, Value};
use wigner_proto::event::{AudioDevice, MicProcessing};
use crate::look;

#[derive(Default, Deserialize, Clone)]
#[serde(default)]
struct Reading {
    bands: Vec<f32>,
    peak: f32,
    playing: bool,
    fixed: bool,
    name: String,
    error: String,
}

pub struct Studio {
    child: Child,
    input: ChildStdin,
    reading: Arc<Mutex<Reading>>,
    pub device: Option<i64>,
    dry: bool,
    sent: Option<(MicProcessing, bool)>,
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Studio {
    pub fn open(device: Option<i64>, devices: &[AudioDevice]) -> Result<Self, String> {
        let root = crate::update::find_root().ok_or("Nie znaleziono instalacji Wignera")?;
        let mut cmd = Command::new(root.join(".venv/Scripts/python.exe"));
        cmd.current_dir(root).args(["-X", "utf8", "-u", "mic_studio.py"]);
        if let Some(index) = device {
            let mic = devices.iter().find(|d| d.index == index).ok_or("Wybrany mikrofon jest niedostępny")?;
            cmd.arg(&mic.host).arg(&mic.name);
        } else {
            cmd.arg("default");
        }
        let mut child = crate::update::hidden(&mut cmd)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let input = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let reading = Arc::new(Mutex::new(Reading::default()));
        let latest = Arc::clone(&reading);
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(value) = serde_json::from_str(&line) {
                    *latest.lock().unwrap() = value;
                }
            }
            let mut r = latest.lock().unwrap();
            if r.error.is_empty() { r.error = "Podgląd mikrofonu został zamknięty.".into(); }
        });
        Ok(Self { child, input, reading, device, dry: false, sent: None })
    }

    fn command(&mut self, data: Value) -> bool {
        writeln!(self.input, "{data}").is_ok()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, draft: MicProcessing) {
        use crate::kit;
        let reading = self.reading.lock().unwrap().clone();
        // widmo w ciemnej „studni”, szczyt w rogu
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 78.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 12, kit::DEEP);
        p.rect_stroke(r, 12, egui::Stroke::new(1.0, egui::Color32::from_rgb(19, 22, 34)), egui::StrokeKind::Inside);
        let graph = r.shrink2(egui::vec2(12.0, 10.0));
        let step = graph.width() / reading.bands.len().max(1) as f32;
        for (i, &amplitude) in reading.bands.iter().enumerate() {
            let level = ((20.0 * amplitude.max(1e-6).log10() + 80.0) / 80.0).clamp(0.0, 1.0);
            let x = graph.left() + i as f32 * step;
            let bar = egui::Rect::from_min_max(egui::pos2(x, graph.bottom() - graph.height() * level), egui::pos2(x + (step - 1.5).max(0.5), graph.bottom()));
            p.rect_filled(bar, 1.5, look::ACCENT.gamma_multiply(0.35 + 0.65 * level));
        }
        let peak = if reading.peak > 0.00001 { format!("peak {:.1} dBFS", 20.0 * reading.peak.log10()) } else { "peak −∞".into() };
        p.text(egui::pos2(r.max.x - 10.0, r.min.y + 8.0), egui::Align2::RIGHT_TOP, peak, egui::FontId::monospace(10.5), look::ACCENT);
        p.text(egui::pos2(r.min.x + 10.0, r.max.y - 6.0), egui::Align2::LEFT_BOTTOM, "60 Hz", egui::FontId::proportional(10.0), kit::MUTED);
        p.text(egui::pos2(r.max.x - 10.0, r.max.y - 6.0), egui::Align2::RIGHT_BOTTOM, "16 kHz", egui::FontId::proportional(10.0), kit::MUTED);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if kit::chip(ui, "po obróbce", !self.dry).on_hover_text("tak słyszy Wigner").clicked() {
                self.dry = false;
            }
            if kit::chip(ui, "surowy", self.dry).on_hover_text("sygnał prosto z mikrofonu").clicked() {
                self.dry = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let tip = if reading.playing { "zatrzymaj" } else if reading.fixed { "odtwórz plik" } else { "odsłuch na żywo" };
                if kit::round_btn(ui, if reading.playing { "stop" } else { "headphones" }, 32.0, tip, true).clicked() {
                    self.command(json!({"action": if reading.playing { "stop" } else { "play" }}));
                }
                if kit::ghost_icon(ui, "folder", "wczytaj nagranie…", false).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Audio", &["wav", "flac", "mp3", "ogg", "m4a"]).pick_file() {
                        self.command(json!({"action": "file", "path": path}));
                    }
                }
                if reading.fixed && kit::ghost_icon(ui, "mic", "wróć do mikrofonu", false).clicked() {
                    self.command(json!({"action": "live"}));
                }
            });
        });
        if self.sent != Some((draft, self.dry)) && self.command(json!({"action":"settings","processing":draft,"dry":self.dry})) {
            self.sent = Some((draft, self.dry));
        }
        if !reading.error.is_empty() {
            ui.colored_label(look::RED, reading.error);
        } else if reading.name.is_empty() {
            kit::note(ui, "otwieram mikrofon…");
        }
    }
}
