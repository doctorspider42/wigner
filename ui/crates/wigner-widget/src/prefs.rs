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
    /// Zachowujemy klucz starszych ustawień. Teraz reaguje na potwierdzenie, nie sam dźwięk.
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
        self.layer_at(model, wigner_proto::now_unix())
    }

    fn layer_at(&self, model: &wigner_proto::AssistantModel, now: f64) -> Layer {
        let engaged = if self.show_on_speech {
            model.addressed_at.is_some_and(|at| model.thinking || (0.0..2.0).contains(&(now - at)))
        } else {
            model.thinking
        };
        let active = self.visible && model.connected.is_some()
            && (engaged || model.speaking || (self.subtitles && model.subtitle(now).is_some())
                || model.recent_transcript_erase(now).is_some());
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
    fn active_mode_never_raises_for_unclassified_speech() {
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
                let expected = if (thinking && !speech) || speaking { Layer::Top } else { Layer::Desktop };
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

    #[test]
    fn directed_mode_waits_for_live_verdict_and_holds_during_reply() {
        let prefs: Prefs = serde_json::from_str(r#"{"layer":"active","show_on_speech":true}"#).unwrap();
        let mut model = wigner_proto::AssistantModel::default();
        model.connected = Some("127.0.0.1:47800".parse().unwrap());
        let event = |s| wigner_proto::Event::parse(s).unwrap();
        model.apply_event(event(r#"{"t":1,"type":"gate","text":"hej","directed":true,"p":1,"ms":0,"replay":true}"#));
        assert_eq!(prefs.layer_at(&model, 1.1), Layer::Desktop);
        model.apply_event(event(r#"{"t":2,"type":"gate","text":"pralka","directed":false,"p":0.1,"ms":400}"#));
        model.apply_event(event(r#"{"t":2,"type":"brain_start"}"#));
        assert_eq!(prefs.layer_at(&model, 2.1), Layer::Desktop);
        model.thinking = false;
        model.apply_event(event(r#"{"t":3,"type":"gate","text":"Wigner","directed":true,"p":1,"ms":0}"#));
        assert_eq!(prefs.layer_at(&model, 3.1), Layer::Top);
        assert_eq!(prefs.layer_at(&model, 5.1), Layer::Desktop);
        model.apply_event(event(r#"{"t":6,"type":"gate","text":"pytanie","directed":true,"p":0.4,"ms":250}"#));
        model.apply_event(event(r#"{"t":6,"type":"brain_start"}"#));
        assert_eq!(prefs.layer_at(&model, 12.0), Layer::Top);
    }
}
