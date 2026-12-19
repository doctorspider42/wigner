//! Tryb demo: udawany asystent, który w kółko odgrywa scenkę (mowa → Whisper →
//! bramka → Claude → TTS). Dzięki temu można dłubać w wyglądzie chmury bez
//! odpalania całego stosu (Ollama, basal, Whisper, mikrofon).
//! Zdarzenia przechodzą przez ten sam parser co prawdziwe — testujemy też protokół.

use serde_json::json;
use wigner_proto::{now_unix, AssistantModel, ClientMsg, Command, Event};

const CYCLE_S: f64 = 15.0;

const LINES: [(&str, bool, &str); 4] = [
    ("Wigner, jaka jutro pogoda w Krakowie?", true, "Jutro w Krakowie pochmurno, około pięciu stopni, wieczorem może popadać."),
    ("Kochanie, widziałaś moje klucze?", false, ""),
    ("Ustaw minutnik na dziesięć minut, makaron.", true, "Jasne, za dziesięć minut przypomnę o makaronie."),
    ("No i wtedy mówię mu, że to bez sensu.", false, ""),
];

pub struct Demo {
    pub model: AssistantModel,
    started: Option<f64>,
    cycle: u64,
    fired: u32,
    next_level: f64,
    device: Option<i64>,
    voice: (String, f32, u32),
}

impl Default for Demo {
    fn default() -> Self {
        Self { model: AssistantModel::default(), started: None, cycle: 0, fired: 0, next_level: 0.0, device: Some(4), voice: ("M1".into(), 1.05, 8) }
    }
}

impl Demo {
    fn emit(&mut self, v: serde_json::Value) {
        let line = v.to_string();
        let e = Event::parse(&line).expect("demo event");
        self.model.apply(ClientMsg::Event(e));
    }

    pub fn reset(&mut self) {
        *self = Demo::default();
    }

    fn emit_brain(&mut self, brain: &str, model: &str, effort: Option<String>, thinking: bool) {
        self.emit(json!({"t": now_unix(), "type": "brain_config", "brain": brain, "model": model, "effort": effort, "thinking": thinking,
            "options": {"claude": ["sonnet", "haiku", "opus"], "codex": ["gpt-6.1-terra", "gpt-6-luna", "gpt-5.6-luna"]},
            "efforts": {"claude": [], "codex": ["low", "medium", "high"]}}));
    }

    fn emit_voice(&mut self) {
        let (v, sp, st) = self.voice.clone();
        let engine = self.model.voice.as_ref().map_or("supertonic", |v| v.engine.as_str());
        self.emit(json!({"t": now_unix(), "type": "voice_config", "engine": engine, "available": engine == "supertonic",
            "engines": ["supertonic", "phonon"],
            "voices": ["M1", "M2", "M3", "M4", "M5", "F1", "F2", "F3", "F4", "F5"], "voice": v, "speed": sp, "steps": st}));
    }

    fn emit_devices(&mut self) {
        let cur = self.device;
        self.emit(json!({"t": now_unix(), "type": "devices", "switchable": true, "current": cur, "devices": [
            {"index": 1, "name": "Mikrofon (udawany USB)", "default": true},
            {"index": 4, "name": "Mikrofon (udawany NVIDIA Broadcast)", "default": false},
            {"index": 5, "name": "Analogue 1 + 2 (udawany Focusrite)", "default": false},
        ]}));
    }

    /// Udawany asystent odpowiada na komendy tak jak prawdziwy.
    pub fn command(&mut self, cmd: &Command) {
        let now = now_unix();
        match cmd {
            Command::ListDevices => self.emit_devices(),
            Command::SetOutputDevice { .. } => {}
            Command::SetTtsEngine { engine, .. } => {
                if let Some(v) = &mut self.model.voice {
                    v.engine = engine.clone();
                }
                self.emit_voice();
            }
            Command::SetDevice { index } => {
                self.device = *index;
                self.emit(json!({"t": now, "type": "log", "icon": "🎙️", "msg": format!("Demo: mikrofon → {index:?}")}));
                self.emit_devices();
            }
            Command::SetVoice { voice, speed, steps, .. } => {
                if let Some(v) = voice {
                    self.voice.0 = v.clone();
                }
                if let Some(s) = speed {
                    self.voice.1 = *s;
                }
                if let Some(s) = steps {
                    self.voice.2 = *s;
                }
                self.emit_voice();
            }
            Command::PreviewVoice => {
                self.emit(json!({"t": now, "type": "log", "icon": "🔊", "msg": "Demo: odsłuch głosu"}));
            }
            Command::SetListening { enabled } => {
                self.emit(json!({"t": now, "type": "listening_config", "enabled": enabled, "switchable": true}));
            }
            Command::SetBrain { brain, model, effort, thinking } => {
                let model = model.clone().unwrap_or_else(|| if brain == "codex" { "gpt-6-luna".into() } else { "sonnet".into() });
                let effort = if brain == "codex" { Some(effort.clone().unwrap_or_else(|| "low".into())) } else { None };
                self.emit_brain(brain, &model, effort, thinking.unwrap_or(false));
            }
            Command::SetTaskEnabled { .. } | Command::RemoveTask { .. } | Command::EditTask { .. }
            | Command::SetOrderNotifications { .. } | Command::SetChatMic { .. }
            | Command::SetTranscriptPrivacy { .. } | Command::TestTranscriptPrivacy { .. }
            | Command::SetInterjections { .. } | Command::SetSpontaneous { .. } | Command::SetInterjectionLevel { .. }
            | Command::SetRemote { .. } | Command::SetAudioHost { .. }
            | Command::SetMediaCorrections { .. }
            | Command::SetMicProcessing { .. } | Command::RemoveReminder { .. } | Command::AddReminder { .. } | Command::SaveIntegration { .. } | Command::RemoveIntegration { .. } | Command::HueDiscover | Command::HuePair { .. } | Command::HueRemove | Command::AsrList | Command::AsrInstall { .. } | Command::AsrCancel | Command::AsrRemove { .. } | Command::AsrUse { .. } | Command::AsrClean { .. } | Command::SetMcp { .. } | Command::ReloadMcp | Command::Shutdown | Command::ChatInterject | Command::ChatInterrupt | Command::ChatSend { .. } | Command::ChatHistory { .. } | Command::SetFast { .. } | Command::SetOverlay { .. } | Command::SetVoiceReplies { .. } | Command::SetOperator { .. } | Command::PermAnswer { .. } | Command::SetBrainPerms { .. } | Command::RemovePermRule { .. } | Command::SetProfile(_) | Command::SetSituation { .. } | Command::AskSituation { .. } => {
                self.emit(json!({"t": now, "type": "log", "icon": "🧪", "msg": format!("Demo: {cmd:?} (bez efektu)")}));
            }
            Command::ClearSituation => {
                self.emit(json!({"t": now, "type": "situation", "text": "", "until": 0.0, "actions": []}));
            }
            Command::SetName { name } => {
                self.emit(json!({"t": now, "type": "log", "icon": "🏷️", "msg": format!("Od teraz mam na imię {name}")}));
                self.emit(json!({"t": now, "type": "name", "name": name}));
            }
        }
    }

    pub fn tick(&mut self) {
        let now = now_unix();
        let start = match self.started {
            Some(s) => s,
            None => {
                self.model.apply(ClientMsg::Connected { addr: "127.0.0.1:0".parse().unwrap() });
                self.emit(json!({"t": now, "type": "hello", "pid": std::process::id(), "version": "demo",
                    "config": {"źródło": "tryb demo (udawany asystent)", "whisper": "large-v3-turbo", "model": "sonnet", "threshold": 0.3}}));
                self.emit(json!({"t": now, "type": "name", "name": "Wigner"}));
                self.emit_devices();
                self.emit_brain("claude", "sonnet", None, false);
                self.emit_voice();
                self.emit(json!({"t": now, "type": "ready"}));
                self.emit(json!({"t": now, "type": "log", "icon": "🟢", "msg": "Demo: gotowy"}));
                self.started = Some(now);
                now
            }
        };
        let elapsed = now - start;
        let cycle = (elapsed / CYCLE_S) as u64;
        if cycle != self.cycle {
            self.cycle = cycle;
            self.fired = 0;
        }
        let local = elapsed - cycle as f64 * CYCLE_S;
        let (said, directed, reply) = LINES[(cycle % LINES.len() as u64) as usize];
        let speech = (1.0..2.8).contains(&local);

        // (offset, czy tylko gdy „do mnie”, zdarzenie)
        let script: [(f64, bool, serde_json::Value); 11] = [
            (1.0, false, json!({"type": "vad", "active": true})),
            (2.8, false, json!({"type": "vad", "active": false})),
            (2.8, false, json!({"type": "segment", "dur_s": 1.8})),
            (3.3, false, json!({"type": "asr", "text": said, "dur_s": 1.8, "ms": 470 + cycle % 5 * 31})),
            (3.31, false, json!({"type": "speaker_turns", "parts": [{"who": format!("głos {}", cycle % 2 + 1), "text": said}]})),
            (3.65, false, json!({"type": "gate", "text": said, "p": if directed {0.87} else {0.08}, "directed": directed, "threshold": 0.3,
                "signals": {"directed": if directed {0.91} else {0.12}, "to_assistant": if directed {0.88} else {0.05},
                            "reply_to_human": if directed {0.04} else {0.71}, "phone": 0.02}, "ms": 340 + cycle % 3 * 17})),
            (3.8, true, json!({"type": "brain_start"})),
            (8.2, true, json!({"type": "brain_end", "reply": reply, "silent": false, "secs": 4.4})),
            (8.3, true, json!({"type": "tts_start", "text": reply})),
            (12.3, true, json!({"type": "tts_end"})),
            (12.4, true, json!({"type": "log", "icon": "🤖", "msg": reply})),
        ];
        for (i, (off, only_directed, ev)) in script.into_iter().enumerate() {
            let bit = 1u32 << i;
            if local >= off && self.fired & bit == 0 {
                self.fired |= bit;
                if only_directed && !directed {
                    continue;
                }
                let mut ev = ev;
                ev["t"] = json!(now);
                self.emit(ev);
            }
        }

        if now >= self.next_level {
            self.next_level = now + 1.0 / 15.0;
            let speaking = (8.3..12.3).contains(&local) && directed;
            let rms = if speech {
                let syl = ((now * 23.0).sin() * 0.5 + 0.5) * ((now * 5.3).sin() * 0.5 + 0.5);
                0.01 + 0.12 * syl
            } else {
                0.002 + 0.002 * ((now * 7.0).sin() * 0.5 + 0.5)
            };
            self.emit(json!({"t": now, "type": "level", "rms": rms, "peak": (rms * 2.5).min(1.0), "muted": speaking}));
        }
    }
}
