//! Model stanu asystenta złożony ze strumienia zdarzeń. Wspólny dla okna debug
//! i przyszłego widgetu — UI tylko czyta, nic tu nie wie o rysowaniu.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;

use crate::client::ClientMsg;
use crate::event::{now_unix, AudioDevice, Event, EventKind, HelloState};

const LEVEL_HISTORY_S: f64 = 20.0;
const MAX_EVENTS: usize = 5000;
const MAX_LOG: usize = 2000;
const MAX_SPANS: usize = 600;
const MAX_LATENCIES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpanKind {
    Speech,
    Asr,
    Gate,
    Brain,
    Tts,
}

impl SpanKind {
    pub const ALL: [SpanKind; 5] = [SpanKind::Speech, SpanKind::Asr, SpanKind::Gate, SpanKind::Brain, SpanKind::Tts];

    pub fn label(self) -> &'static str {
        match self {
            SpanKind::Speech => "mowa (VAD)",
            SpanKind::Asr => "Whisper",
            SpanKind::Gate => "bramka",
            SpanKind::Brain => "Claude",
            SpanKind::Tts => "TTS",
        }
    }
}

/// Odcinek czasu na osi (np. „Claude myślał od-do”).
#[derive(Clone, Debug)]
pub struct Span {
    pub kind: SpanKind,
    pub start: f64,
    pub end: Option<f64>,
    pub label: String,
    /// Dla bramki: czy „do mnie”.
    pub good: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct GateInfo {
    pub p: f32,
    pub directed: bool,
    pub threshold: f32,
    pub signals: BTreeMap<String, f32>,
    pub ms: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Human,
    Assistant,
    System,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub t: f64,
    pub who: Who,
    pub text: String,
    pub gate: Option<GateInfo>,
    pub asr_ms: Option<f32>,
    pub audio_s: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceInfo {
    pub engine: String,
    pub available: bool,
    pub voices: Vec<String>,
    pub voice: Option<String>,
    pub speed: f32,
    pub steps: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrainInfo {
    pub brain: String,
    pub model: String,
    pub effort: Option<String>,
    pub thinking: bool,
    pub options: BTreeMap<String, Vec<String>>,
    pub efforts: BTreeMap<String, Vec<String>>,
}

/// Prośba mózgu o zgodę (okienko w widgecie).
#[derive(Clone, Debug)]
pub struct PermReq {
    pub id: String,
    pub tool: String,
    pub title: String,
    pub detail: String,
    pub note: String,
    pub always: Option<String>,
    /// unix s — po tym czasie asystent sam odmawia
    pub deadline: f64,
    pub timeout_s: f32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub what: String,
    pub started: f64,
    pub due: f64,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub t: f64,
    pub icon: String,
    pub msg: String,
}

#[derive(Clone, Debug, Default)]
pub struct Counters {
    pub events: u64,
    pub bad_lines: u64,
    pub segments: u64,
    pub directed: u64,
    pub rejected: u64,
    pub replies: u64,
    pub silent: u64,
    pub timers: u64,
    pub connects: u64,
}

#[derive(Debug, Default)]
pub struct AssistantModel {
    pub connected: Option<SocketAddr>,
    pub connected_at: Option<f64>,
    pub last_disconnect: Option<String>,
    pub pid: Option<u32>,
    pub version: String,
    pub config: serde_json::Value,
    pub boot_status: Option<String>,

    pub ready: bool,
    pub vad: bool,
    pub asr_busy: bool,
    pub gate_busy: bool,
    pub thinking: bool,
    pub speaking: bool,
    pub muted: bool,
    pub last_error: Option<(f64, String)>,

    /// Imię asystenta (bramka + prompt Claude'a). `None` = asystent jeszcze nie powiedział.
    pub name: Option<String>,
    pub devices: Vec<AudioDevice>,
    /// Aktualny mikrofon; `None` = domyślny systemowy.
    pub current_device: Option<i64>,
    /// Czy asystent w ogóle może zmienić wejście (nie może w trybie `--wav`).
    pub devices_switchable: bool,
    /// Mózg: "claude" / "codex", model, effort + listy do wyboru.
    pub brain: Option<BrainInfo>,
    /// Głos syntezatora — wybór i ustawienia.
    pub voice: Option<VoiceInfo>,

    /// Amplituda głosu asystenta (z syntezatora) i kiedy przyszła (czas lokalny UI).
    pub voice_rms: f32,
    pub voice_at: Option<f64>,
    /// Co asystent właśnie mówi (do napisów).
    pub speaking_text: Option<String>,

    pub level_rms: f32,
    pub level_peak: f32,
    /// (t, rms, peak)
    pub levels: VecDeque<(f64, f32, f32)>,
    pub last_event_at: Option<f64>,

    pub transcript: Vec<Line>,
    pub last_gate: Option<(String, GateInfo)>,
    pub spans: VecDeque<Span>,
    pub timers: Vec<Timer>,
    /// Przypomnienia i minutniki (trwałe, z pliku asystenta). Gdy przyszła ta lista, `timers` jest zbędne.
    pub reminders: Option<Vec<crate::event::Reminder>>,
    pub mcp: Vec<crate::event::McpServer>,
    pub hue: Option<crate::event::HueState>,
    pub events: VecDeque<Event>,
    pub log: VecDeque<LogLine>,
    pub bad_lines: VecDeque<(String, String)>,

    /// Tryb debug: ostatnie rozkłady opóźnień (najnowszy na końcu).
    pub latency: VecDeque<LatencyTrace>,
    /// Szybkie komendy włączone (None = asystent jeszcze nie powiedział).
    pub fast_on: Option<bool>,
    /// Ramka „Wigner steruje komputerem” widoczna (None = asystent jeszcze nie powiedział).
    pub overlay_on: Option<bool>,
    /// Odpowiedzi głosem (None = asystent jeszcze nie powiedział).
    pub voice_replies: Option<bool>,
    /// Operator pulpitu: (osobny model?, model) dla bieżącego mózgu.
    pub operator: Option<(bool, String)>,
    /// Uprawnienia mózgu: (internet, agent, folder, reguły „zawsze”).
    pub brain_perms: Option<(bool, bool, String, Vec<String>)>,
    /// Otwarte prośby o zgodę (najstarsza pierwsza).
    pub perm_requests: Vec<PermReq>,
    /// Personalizacja. `None` = asystent jeszcze nie powiedział.
    pub profile: Option<crate::event::Profile>,
    /// Operator trzyma teraz pulpit (mysz i klawiatura) — czerwona kropka w trayu.
    pub operating: bool,
    /// Sytuacja ustawiona przez mózg: (opis, do kiedy [unix s], szybkie akcje). `None` = brak.
    pub situation: Option<(String, f64, Vec<crate::event::SituationAction>)>,
    /// Od kiedy trwa bieżąca sytuacja [unix s] (0 = nie wiadomo).
    pub situation_since: f64,
    /// Mózg właśnie układa sytuację z „Co teraz robisz?” (tekst prośby).
    pub situation_asking: Option<String>,
    /// Ostatnie podgrzewanie w tle: (t, co, opis).
    pub last_warm: Option<(f64, String, String)>,
    pub asr_ms: VecDeque<f32>,
    pub gate_ms: VecDeque<f32>,
    pub brain_s: VecDeque<f32>,
    pub counters: Counters,
    /// Zdarzenia, które właśnie przyszły „na żywo” (nie z powtórki) — UI może na nie reagować
    /// (np. kopnąć chmurę). Czyszczone przez [`AssistantModel::take_fresh`].
    fresh: Vec<EventKind>,
    rate_window: VecDeque<f64>,
}

/// Jedna odpowiedź rozłożona na etapy (zdarzenie `latency`).
#[derive(Clone, Debug, PartialEq)]
pub struct LatencyTrace {
    pub t: f64,
    pub text: String,
    pub total_s: f32,
    pub silent: bool,
    pub stages: Vec<crate::event::LatencyStage>,
}

fn push_capped<T>(q: &mut VecDeque<T>, v: T, cap: usize) {
    if q.len() >= cap {
        q.pop_front();
    }
    q.push_back(v);
}

impl AssistantModel {
    pub fn apply(&mut self, msg: ClientMsg) {
        match msg {
            ClientMsg::Connected { addr } => {
                // świeże połączenie = asystent mógł się zrestartować, zaczynamy od czystej karty
                *self = AssistantModel {
                    counters: Counters {
                        connects: self.counters.connects + 1,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                self.connected = Some(addr);
                self.connected_at = Some(now_unix());
            }
            ClientMsg::Disconnected { reason } => {
                if self.connected.is_some() {
                    self.close_open_spans(now_unix());
                }
                self.connected = None;
                self.connected_at = None;
                self.vad = false;
                self.asr_busy = false;
                self.gate_busy = false;
                self.thinking = false;
                self.speaking = false;
                self.operating = false;   // asystent padł = operator też (pc_tools to jego dziecko)
                self.perm_requests.clear();
                self.last_disconnect = Some(reason);
            }
            ClientMsg::BadLine { line, err } => {
                self.counters.bad_lines += 1;
                push_capped(&mut self.bad_lines, (line, err), 200);
            }
            ClientMsg::Event(e) => self.apply_event(e),
        }
    }

    fn open(&mut self, kind: SpanKind, t: f64, label: impl Into<String>) {
        push_capped(
            &mut self.spans,
            Span { kind, start: t, end: None, label: label.into(), good: None },
            MAX_SPANS,
        );
    }

    fn close(&mut self, kind: SpanKind, t: f64) -> Option<&mut Span> {
        let s = self.spans.iter_mut().rev().find(|s| s.kind == kind && s.end.is_none())?;
        s.end = Some(t);
        Some(s)
    }

    fn close_open_spans(&mut self, t: f64) {
        for s in self.spans.iter_mut().filter(|s| s.end.is_none()) {
            s.end = Some(t);
        }
    }

    pub fn apply_event(&mut self, e: Event) {
        let t = e.t;
        self.counters.events += 1;
        self.last_event_at = Some(t);
        if !e.replay {
            push_capped(&mut self.rate_window, now_unix(), 4096);
        }
        match &e.kind {
            EventKind::Hello { pid, version, config, state } => {
                self.pid = Some(*pid);
                self.operating = false;   // powtórka zaraz po hello odtworzy operator_start, jeśli trwa
                self.version = version.clone();
                self.config = config.clone();
                let HelloState { ready, vad, thinking, speaking, muted } = state.clone();
                self.ready = ready;
                self.vad = vad;
                self.thinking = thinking;
                self.speaking = speaking;
                self.muted = muted;
            }
            EventKind::Status { msg } => self.boot_status = Some(msg.clone()),
            EventKind::Ready => {
                self.ready = true;
                self.boot_status = None;
            }
            EventKind::Level { rms, peak, muted } => {
                self.level_rms = *rms;
                self.level_peak = *peak;
                self.muted = *muted;
                push_capped(&mut self.levels, (t, *rms, *peak), 4096);
                while self.levels.front().is_some_and(|(lt, _, _)| t - lt > LEVEL_HISTORY_S) {
                    self.levels.pop_front();
                }
                return; // poziomy nie lądują w logu zdarzeń — byłby to wodospad
            }
            EventKind::Voice { rms } => {
                self.voice_rms = *rms;
                self.voice_at = Some(now_unix());
                return; // jak `level` — za gęste na log zdarzeń
            }
            EventKind::Vad { active } => {
                self.vad = *active;
                if *active {
                    self.open(SpanKind::Speech, t, "");
                } else {
                    self.close(SpanKind::Speech, t);
                }
            }
            EventKind::Segment { dur_s } => {
                self.counters.segments += 1;
                self.asr_busy = true;
                self.open(SpanKind::Asr, t, format!("{dur_s:.1} s audio"));
            }
            EventKind::Asr { text, dur_s, ms } => {
                self.asr_busy = false;
                push_capped(&mut self.asr_ms, *ms, MAX_LATENCIES);
                if let Some(s) = self.close(SpanKind::Asr, t) {
                    s.label = text.clone();
                }
                if !text.is_empty() {
                    self.gate_busy = true;
                    self.open(SpanKind::Gate, t, text.clone());
                    self.transcript.push(Line {
                        t,
                        who: Who::Human,
                        text: text.clone(),
                        gate: None,
                        asr_ms: Some(*ms),
                        audio_s: Some(*dur_s),
                    });
                }
            }
            EventKind::Gate { text, p, directed, threshold, signals, ms } => {
                self.gate_busy = false;
                push_capped(&mut self.gate_ms, *ms, MAX_LATENCIES);
                if *directed {
                    self.counters.directed += 1;
                } else {
                    self.counters.rejected += 1;
                }
                let info = GateInfo { p: *p, directed: *directed, threshold: *threshold, signals: signals.clone(), ms: *ms };
                if let Some(s) = self.close(SpanKind::Gate, t) {
                    s.good = Some(*directed);
                    s.label = format!("p={p:.2} {text}");
                }
                if let Some(l) = self.transcript.iter_mut().rev().find(|l| l.who == Who::Human && l.text == *text) {
                    l.gate = Some(info.clone());
                }
                self.last_gate = Some((text.clone(), info));
            }
            EventKind::BrainStart => {
                self.thinking = true;
                self.open(SpanKind::Brain, t, "myśli…");
            }
            EventKind::BrainEnd { reply, silent, secs } => {
                self.thinking = false;
                push_capped(&mut self.brain_s, *secs, MAX_LATENCIES);
                if *silent {
                    self.counters.silent += 1;
                } else {
                    self.counters.replies += 1;
                }
                if let Some(s) = self.close(SpanKind::Brain, t) {
                    s.good = Some(!silent);
                    s.label = if *silent { "[CISZA]".into() } else { reply.clone() };
                }
                if !silent {
                    self.transcript.push(Line { t, who: Who::Assistant, text: reply.clone(), gate: None, asr_ms: None, audio_s: None });
                }
            }
            EventKind::TtsStart { text } => {
                self.speaking = true;
                self.speaking_text = Some(text.clone());
                self.open(SpanKind::Tts, t, text.clone());
            }
            EventKind::TtsText { text } => {
                self.speaking_text = Some(text.clone());
                if let Some(s) = self.spans.iter_mut().rev().find(|s| s.kind == SpanKind::Tts && s.end.is_none()) {
                    s.label = text.clone();
                }
            }
            EventKind::TtsEnd => {
                self.speaking = false;
                self.speaking_text = None;
                self.close(SpanKind::Tts, t);
            }
            EventKind::Timer { secs, what } => {
                self.counters.timers += 1;
                self.timers.push(Timer { what: what.clone(), started: t, due: t + *secs as f64 });
            }
            EventKind::TimerRing { what } => {
                if let Some(i) = self.timers.iter().position(|x| x.what == *what) {
                    self.timers.remove(i);
                }
                self.transcript.push(Line { t, who: Who::System, text: format!("⏰ {what}"), gate: None, asr_ms: None, audio_s: None });
            }
            EventKind::Reminders { items } => self.reminders = Some(items.clone()),
            EventKind::Mcp { servers, .. } => self.mcp = servers.clone(),
            EventKind::HueState(h) => self.hue = Some(h.clone()),
            EventKind::Latency { text, total_s, silent, stages } => push_capped(
                &mut self.latency,
                LatencyTrace { t: e.t, text: text.clone(), total_s: *total_s, silent: *silent, stages: stages.clone() },
                20,
            ),
            EventKind::FastConfig { enabled } => self.fast_on = Some(*enabled),
            EventKind::OverlayConfig { enabled } => self.overlay_on = Some(*enabled),
            EventKind::VoiceRepliesConfig { enabled } => self.voice_replies = Some(*enabled),
            EventKind::OperatorConfig { separate, model, .. } => self.operator = Some((*separate, model.clone())),
            EventKind::BrainPerms { web, agent, dir, rules } => self.brain_perms = Some((*web, *agent, dir.clone(), rules.clone())),
            EventKind::PermRequest { id, tool, title, detail, note, always, timeout_s } => {
                let deadline = t + (*timeout_s).max(1.0) as f64;
                if deadline > now_unix() && !self.perm_requests.iter().any(|r| r.id == *id) {
                    self.perm_requests.push(PermReq { id: id.clone(), tool: tool.clone(), title: title.clone(), detail: detail.clone(),
                        note: note.clone(), always: always.clone(), deadline, timeout_s: *timeout_s });
                }
            }
            EventKind::PermDone { id, .. } => self.perm_requests.retain(|r| r.id != *id),
            EventKind::Profile(p) => self.profile = Some(p.clone()),
            EventKind::OperatorStart { .. } => self.operating = true,
            EventKind::OperatorEnd => self.operating = false,
            EventKind::Fast { .. } => {}
            EventKind::Situation { text, until, since, actions } => {
                self.situation = (!text.is_empty()).then(|| (text.clone(), *until, actions.clone()));
                self.situation_since = *since;
            }
            EventKind::SituationAsking { text } => self.situation_asking = (!text.is_empty()).then(|| text.clone()),
            EventKind::Warm { what, ms, why, error } => {
                let desc = match (error, ms, why) {
                    (Some(err), _, _) => format!("błąd: {err}"),
                    (_, Some(ms), _) => format!("{ms:.0} ms"),
                    (_, _, Some(why)) => why.clone(),
                    _ => String::new(),
                };
                self.last_warm = Some((e.t, what.clone(), desc));
            }
            EventKind::Log { icon, msg } => {
                push_capped(&mut self.log, LogLine { t, icon: icon.clone(), msg: msg.clone() }, MAX_LOG);
            }
            EventKind::Error { msg } => {
                self.last_error = Some((t, msg.clone()));
                push_capped(&mut self.log, LogLine { t, icon: "💥".into(), msg: msg.clone() }, MAX_LOG);
            }
            EventKind::Devices { devices, current, switchable } => {
                self.devices = devices.clone();
                self.current_device = *current;
                self.devices_switchable = *switchable;
            }
            EventKind::Name { name } => self.name = Some(name.clone()),
            EventKind::VoiceConfig { engine, available, voices, voice, speed, steps } => {
                self.voice = Some(VoiceInfo {
                    engine: engine.clone(),
                    available: *available,
                    voices: voices.clone(),
                    voice: voice.clone(),
                    speed: *speed,
                    steps: *steps,
                });
            }
            EventKind::BrainConfig { brain, model, effort, thinking, options, efforts } => {
                self.brain = Some(BrainInfo {
                    brain: brain.clone(),
                    model: model.clone(),
                    effort: effort.clone(),
                    thinking: *thinking,
                    options: options.clone(),
                    efforts: efforts.clone(),
                });
            }
            EventKind::Unknown => {}
        }
        if !e.replay {
            self.fresh.push(e.kind.clone());
        }
        push_capped(&mut self.events, e, MAX_EVENTS);
    }

    /// Zdarzenia na żywo od ostatniego wywołania.
    pub fn take_fresh(&mut self) -> Vec<EventKind> {
        std::mem::take(&mut self.fresh)
    }

    /// Zdarzeń na sekundę (ostatnie 5 s, bez powtórki).
    pub fn events_per_sec(&mut self) -> f32 {
        let now = now_unix();
        while self.rate_window.front().is_some_and(|t| now - t > 5.0) {
            self.rate_window.pop_front();
        }
        self.rate_window.len() as f32 / 5.0
    }

    /// Poziom mikrofonu w skali 0..1 (z dB, -60..-10 dBFS).
    pub fn level_norm(&self) -> f32 {
        rms_to_norm(self.level_rms)
    }

    /// Czy poziom jest świeży (asystent wysyła go tylko, gdy słucha).
    pub fn level_live(&self) -> bool {
        self.levels.back().is_some_and(|(t, _, _)| now_unix() - t < 0.5)
    }
}

impl AssistantModel {
    /// Czy mamy świeżą amplitudę głosu asystenta (ostatnie 0,3 s).
    pub fn voice_live(&self) -> bool {
        self.voice_at.is_some_and(|t| now_unix() - t < 0.3)
    }

    /// Głos asystenta 0..1 — głośniej niż mikrofon, więc inna skala (-45..-5 dBFS).
    pub fn voice_norm(&self) -> f32 {
        let db = 20.0 * self.voice_rms.max(1e-6).log10();
        ((db + 45.0) / 40.0).clamp(0.0, 1.0)
    }
}

pub fn rms_to_norm(rms: f32) -> f32 {
    let db = 20.0 * rms.max(1e-6).log10();
    ((db + 60.0) / 50.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(line: &str) -> ClientMsg {
        ClientMsg::Event(Event::parse(line).unwrap())
    }

    #[test]
    fn pipeline_builds_spans_and_transcript() {
        let mut m = AssistantModel::default();
        m.apply(ClientMsg::Connected { addr: "127.0.0.1:1".parse().unwrap() });
        m.apply(ev(r#"{"t":1,"type":"vad","active":true}"#));
        m.apply(ev(r#"{"t":2,"type":"vad","active":false}"#));
        m.apply(ev(r#"{"t":2,"type":"segment","dur_s":1.0}"#));
        assert!(m.asr_busy);
        m.apply(ev(r#"{"t":2.5,"type":"asr","text":"Wigner, która godzina?","dur_s":1.0,"ms":480}"#));
        assert!(m.gate_busy);
        m.apply(ev(r#"{"t":2.9,"type":"gate","text":"Wigner, która godzina?","p":0.9,"directed":true,"threshold":0.3,"signals":{},"ms":350}"#));
        m.apply(ev(r#"{"t":3,"type":"brain_start"}"#));
        assert!(m.thinking);
        m.apply(ev(r#"{"t":9,"type":"brain_end","reply":"Jest 12:00.","silent":false,"secs":6}"#));
        assert_eq!(m.transcript.len(), 2);
        assert!(m.transcript[0].gate.as_ref().unwrap().directed);
        assert!(m.spans.iter().all(|s| s.end.is_some()));
        assert_eq!(m.counters.directed, 1);
        assert_eq!(m.take_fresh().len(), 7);
    }

    #[test]
    fn rms_scale() {
        assert_eq!(rms_to_norm(0.0), 0.0);
        assert!(rms_to_norm(0.05) > 0.5);
        assert_eq!(rms_to_norm(1.0), 1.0);
    }
}
