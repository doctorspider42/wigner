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
}

impl Layer {
    pub fn label(self) -> &'static str {
        match self {
            Layer::Desktop => "🖼 na pulpicie (pod oknami)",
            Layer::Normal => "🪟 zwykłe okno",
            Layer::Top => "📌 zawsze na wierzchu",
        }
    }

    pub fn level(self) -> eframe::egui::WindowLevel {
        use eframe::egui::WindowLevel;
        match self {
            Layer::Desktop => WindowLevel::AlwaysOnBottom,
            Layer::Normal => WindowLevel::Normal,
            Layer::Top => WindowLevel::AlwaysOnTop,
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
    pub addr: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            size: 300.0,
            pos: None,
            layer: Layer::Desktop,
            visible: true,
            locked: false,
            subtitles: true,
            particles: 49_152,
            brightness: 0.9,
            point_size: 0.012,
            trail: 0.6,
            spin: 0.12,
            fps: 30,
            addr: wigner_proto::DEFAULT_ADDR.to_owned(),
        }
    }
}

impl Prefs {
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
