use eframe::egui;
use wigner_proto::{Command, model::VoiceInfo};

fn label(engine: &str) -> &str {
    match engine {
        "supertonic" => "Supertonic 3",
        "phonon" => "Phonon PL",
        other => other,
    }
}

pub fn show(ui: &mut egui::Ui, voice: &VoiceInfo, commands: &mut Vec<Command>) {
    if voice.engines.is_empty() {
        return;
    }
    if voice.engine == "phonon" && voice.available {
        let current = voice.voice.as_deref().unwrap_or_default();
        egui::ComboBox::from_label("Głos").selected_text(current).show_ui(ui, |ui| {
            for name in &voice.voices {
                let label = match name.as_str() {
                    "Karolina" | "Marta" | "Natalia" => format!("{name} · żeński"),
                    "Paweł" | "Łukasz" | "Michał" => format!("{name} · męski"),
                    _ => name.clone(),
                };
                if ui.selectable_label(current == name, label).clicked() && name != current {
                    commands.push(Command::SetVoice { voice: Some(name.clone()), speed: None, steps: None, volume: None });
                }
            }
        });
    }
    ui.add_enabled_ui(voice.loading.is_none(), |ui| {
        egui::ComboBox::from_label("Syntezator").selected_text(label(&voice.engine)).show_ui(ui, |ui| {
            for id in &voice.engines {
                let active = id == &voice.engine;
                let row = ui.selectable_label(active, label(id));
                let row = if id == "phonon" {
                    row.on_hover_text("Polski · CPU · CC BY-NC 4.0. Pierwsze użycie pobiera wagi z Hugging Face.")
                } else { row };
                if row.clicked() && (!active || voice.engine_error.is_some()) {
                    commands.push(Command::SetTtsEngine { engine: id.clone(), token: None });
                }
            }
        });
    });
    if let Some(id) = &voice.loading {
        ui.label(format!("Przygotowuję {}…", label(id)));
    }
    if let Some(error) = &voice.engine_error {
        ui.colored_label(ui.visuals().error_fg_color, error);
        if error.contains("huggingface.co/gradium/phonon-40m-pl") {
            ui.hyperlink_to("1. Zaakceptuj warunki Phonon PL", "https://huggingface.co/gradium/phonon-40m-pl");
            ui.hyperlink_to("2. Utwórz token do odczytu", "https://huggingface.co/settings/tokens");
            let id = ui.make_persistent_id("phonon_download_token");
            let mut input = ui.data_mut(|d| d.remove_temp::<String>(id)).unwrap_or_default();
            ui.add(egui::TextEdit::singleline(&mut input).password(true).hint_text("Token Hugging Face (hf_…)"));
            let token = input.trim();
            let valid = token.strip_prefix("hf_").is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()));
            if ui.add_enabled(valid, egui::Button::new("Pobierz i włącz Phonon PL")).clicked() {
                commands.push(Command::SetTtsEngine {
                    engine: "phonon".into(),
                    token: Some(wigner_proto::event::HuggingFaceToken(token.to_owned())),
                });
            } else if !input.is_empty() {
                ui.data_mut(|d| d.insert_temp(id, input));
            }
        }
    }
}
