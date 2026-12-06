use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};
use serde::Deserialize;
use serde_json::{json, Value};
use wigner_proto::event::MicProcessing;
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
    pub fn open(device: Option<i64>) -> Result<Self, String> {
        let root = crate::update::find_root().ok_or("Nie znaleziono instalacji Wignera")?;
        let mut cmd = Command::new(root.join(".venv/Scripts/python.exe"));
        let mut child = crate::update::hidden(&mut cmd)
            .current_dir(root).args(["-X", "utf8", "-u", "mic_studio.py"])
            .arg(device.map_or_else(|| "default".into(), |d| d.to_string()))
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
        let reading = self.reading.lock().unwrap().clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("WIDMO").monospace().color(look::DIM));
            let peak = if reading.peak > 0.00001 { format!("{:.1}", 20.0 * reading.peak.log10()) } else { "−∞".into() };
            ui.label(RichText::new(format!("Peak  {peak} dBFS")).monospace().color(look::ACCENT));
        });
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 88.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 7.0, look::FIELD);
        let graph = r.shrink2(egui::vec2(8.0, 7.0));
        for i in 1..4 {
            let y = graph.bottom() - graph.height() * i as f32 / 4.0;
            p.hline(graph.x_range(), y, (1.0, look::LINE));
        }
        let step = graph.width() / reading.bands.len().max(1) as f32;
        for (i, &amplitude) in reading.bands.iter().enumerate() {
            let level = ((20.0 * amplitude.max(1e-6).log10() + 80.0) / 80.0).clamp(0.0, 1.0);
            let x = graph.left() + i as f32 * step;
            let bar = egui::Rect::from_min_max(egui::pos2(x, graph.bottom()-graph.height()*level), egui::pos2(x+(step-1.0).max(0.5), graph.bottom()));
            p.rect_filled(bar, 1.0, look::ACCENT.gamma_multiply(0.55 + 0.45 * level));
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("60 Hz").small().color(look::DIM));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new("16 kHz").small().color(look::DIM)); });
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.dry, false, "Po obróbce");
            ui.selectable_value(&mut self.dry, true, "Surowy sygnał");
        });
        if self.sent != Some((draft, self.dry)) && self.command(json!({"action":"settings","processing":draft,"dry":self.dry})) {
            self.sent = Some((draft, self.dry));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(if reading.playing { "■  Zatrzymaj" } else if reading.fixed { "▶  Odtwórz plik" } else { "▶  Odsłuch na żywo" }).clicked() {
                self.command(json!({"action":if reading.playing { "stop" } else { "play" }}));
            }
            if reading.fixed && ui.button("Wróć do mikrofonu").clicked() { self.command(json!({"action":"live"})); }
            if ui.button("Wczytaj nagranie…").clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("Audio", &["wav","flac","mp3","ogg","m4a"]).pick_file() {
                    self.command(json!({"action":"file","path":path}));
                }
            }
        });
        if !reading.error.is_empty() { ui.colored_label(look::RED, reading.error); }
        else { ui.small(if reading.name.is_empty() { "Otwieranie mikrofonu…" } else { &reading.name }); }
    }
}
