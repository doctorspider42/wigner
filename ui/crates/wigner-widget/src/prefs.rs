//! Preferencje widgetu — JSON w %APPDATA%\Wigner\widget.json.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// Pod wszystkimi oknami — jak naklejka na tapecie.
    Desktop,
    /// Zwykłe okno.
    Normal,
    /// Zawsze na wierzchu.
    Top,
    /// Na pulpicie, ale wyskakuje na wierzch, podczas wybranej aktywności.
    Active,
}

impl Layer {
    /// Warstwa w tej chwili: `Active` zamienia się w `Top`/`Desktop` zależnie od tego, czy asystent działa.
    pub fn effective(self, active: bool) -> Layer {
        match self {
            Layer::Active if active => Layer::Top,
            Layer::Active => Layer::Desktop,
            l => l,
        }
    }

    pub fn level(self) -> eframe::egui::WindowLevel {
        use eframe::egui::WindowLevel;
        match self {
            Layer::Desktop => WindowLevel::AlwaysOnBottom,
            Layer::Normal => WindowLevel::Normal,
            Layer::Top => WindowLevel::AlwaysOnTop,
            Layer::Active => WindowLevel::AlwaysOnBottom,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Bok kwadratu z chmurą [punkty].
    pub size: f32,
    /// Lewy górny róg okna [punkty ekranu]. `None` = prawy dolny róg monitora.
    pub pos: Option<[f32; 2]>,
    pub layer: Layer,
    pub visible: bool,
    pub show_on_speech: bool,
    /// Zablokowana pozycja: chmury nie da się przeciągnąć i nigdy nie łapie myszy.
    /// Odblokowana: chwytasz za chmurę i przeciągasz; poza chmurą kliki lecą do pulpitu.
    pub locked: bool,
    /// Napisy z tym, co asystent mówi.
    pub subtitles: bool,
    pub particles: u32,
    pub brightness: f32,
    pub point_size: f32,
    pub trail: f32,
    pub spin: f32,
    /// Limit klatek — chmura to tło, nie gra; GPU przyda się Whisperowi i bramce.
    pub fps: u32,
    /// Styl animacji (wigner_cloud::STYLES).
    pub style: u32,
    pub addr: String,
    /// Sam pobiera i instaluje nowe wersje z GitHuba (gdy asystent nic nie robi).
    pub auto_update: bool,
    /// Tryb debug: rozkład opóźnień odpowiedzi (preferencje + linijka pod chmurą).
    pub debug_timing: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            size: 300.0,
            pos: None,
            layer: Layer::Desktop,
            visible: true,
            show_on_speech: false,
            locked: false,
            subtitles: true,
            particles: 49_152,
            brightness: 0.9,
            point_size: 0.012,
            trail: 0.6,
            spin: 0.12,
            fps: 60,
            style: 0,
            addr: wigner_proto::DEFAULT_ADDR.to_owned(),
            auto_update: true,
            debug_timing: false,
        }
    }
}

impl Prefs {
    pub fn current_layer(&self, model: &wigner_proto::AssistantModel) -> Layer {
        let active = self.visible && model.connected.is_some()
            && (model.thinking || model.speaking || (self.subtitles && model.subtitle(wigner_proto::now_unix()).is_some())
                || model.recent_transcript_erase(wigner_proto::now_unix()).is_some()
                || (self.show_on_speech && model.vad));
        self.layer.effective(active)
    }

    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        base.join("Wigner").join("widget.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(p, serde_json::to_string_pretty(self).unwrap_or_default())
    }

    /// Wysokość okna: kwadrat + pasek na napisy.
    pub fn window_size(&self) -> [f32; 2] {
        let extra = if self.subtitles { self.size * 0.28 } else { 0.0 };
        [self.size, self.size + extra]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_mode_shows_thinking_and_replies_with_optional_user_speech() {
        let mut prefs: Prefs = serde_json::from_str(r#"{"layer":"active"}"#).unwrap();
        let mut model = wigner_proto::AssistantModel::default();
        model.connected = Some("127.0.0.1:47800".parse().unwrap());
        for (vad, asr, gate, thinking, speaking) in [
            (false, false, false, false, false),
            (true, false, false, false, false),
            (false, true, true, false, false),
            (false, false, false, true, false),
            (false, false, false, false, true),
        ] {
            (model.vad, model.asr_busy, model.gate_busy, model.thinking, model.speaking) =
                (vad, asr, gate, thinking, speaking);
            for speech in [false, true] {
                prefs.show_on_speech = speech;
                let expected = if thinking || speaking || (vad && speech) { Layer::Top } else { Layer::Desktop };
                assert_eq!(prefs.current_layer(&model), expected);
            }
        }
        model.thinking = true;
        model.connected = None;
        assert_eq!(prefs.current_layer(&model), Layer::Desktop);
        prefs.layer = Layer::Desktop;
        assert_eq!(prefs.current_layer(&model), Layer::Desktop);
        prefs.visible = false;
        assert_eq!(prefs.current_layer(&model), Layer::Desktop);
    }
}
