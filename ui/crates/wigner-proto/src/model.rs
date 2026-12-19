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
    pub caption: Option<String>,
    pub gate: Option<GateInfo>,
    pub asr_ms: Option<f32>,
    pub audio_s: Option<f32>,
    pub wav: Option<String>,
    pub speaker_parts: Vec<crate::event::SpeakerPart>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceInfo {
    pub engines: Vec<String>,
    pub loading: Option<String>,
    pub engine_error: Option<String>,
    pub engine: String,
    pub available: bool,
    pub voices: Vec<String>,
    pub voice: Option<String>,
    pub speed: f32,
    pub steps: u32,
    /// Głośność mowy, 0–100 %.
    pub volume: u32,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptEraseOutcome {
    Done { seconds: u32, deleted: u32 },
    Failed,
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
    /// Stan przełącznika nasłuchu; brak wartości, gdy asystent nie obsługuje zmiany.
    pub listening: Option<bool>,
    pub last_error: Option<(f64, String)>,

    /// Imię asystenta (bramka + prompt Claude'a). `None` = asystent jeszcze nie powiedział.
    pub name: Option<String>,
    pub devices: Vec<AudioDevice>,
    pub outputs: Vec<AudioDevice>,
    pub current_output: Option<i64>,
    pub mic_processing: Option<crate::event::MicProcessing>,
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
    pub speaking_chat_t: Option<f64>,
    subtitle_ended: Option<f64>,

    pub level_rms: f32,
    pub level_peak: f32,
    /// (t, rms, peak)
    pub levels: VecDeque<(f64, f32, f32)>,
    pub last_event_at: Option<f64>,

    pub barge_reviews: VecDeque<crate::event::BargeReview>,
    pub transcript: Vec<Line>,
    pending_wav: Option<String>,
    pending_speaker_line: Option<usize>,
    pub last_gate: Option<(String, GateInfo)>,
    /// Potwierdzenie na żywo, że wypowiedź trafiła do asystenta.
    pub addressed_at: Option<f64>,
    pub spans: VecDeque<Span>,
    pub timers: Vec<Timer>,
    /// Przypomnienia i minutniki (trwałe, z pliku asystenta). Gdy przyszła ta lista, `timers` jest zbędne.
    pub watchers: Option<Vec<crate::event::Watcher>>,
    pub standing_orders: Vec<crate::event::StandingOrder>,
    pub reminders: Option<Vec<crate::event::Reminder>>,
    pub mcp: Vec<crate::event::McpServer>,
    pub hue: Option<crate::event::HueState>,
    /// Modele mowy (strona „Słuch”).
    pub asr: Option<crate::event::AsrModels>,
    pub events: VecDeque<Event>,
    pub log: VecDeque<LogLine>,
    pub bad_lines: VecDeque<(String, String)>,

    /// Tryb debug: ostatnie rozkłady opóźnień (najnowszy na końcu).
    pub latency: VecDeque<LatencyTrace>,
    /// Szybkie komendy włączone (None = asystent jeszcze nie powiedział).
    pub fast_on: Option<bool>,
    pub interjections_on: Option<bool>,
    pub spontaneous: Option<bool>,
    pub interjection_level: Option<u8>,
    pub remote: Option<crate::event::RemoteConfig>,
    pub audio: Option<crate::event::AudioConfig>,
    pub media_corrections: Option<bool>,
    /// Ramka „Wigner steruje komputerem” widoczna (None = asystent jeszcze nie powiedział).
    pub overlay_on: Option<bool>,
    /// Odpowiedzi głosem (None = asystent jeszcze nie powiedział).
    pub voice_replies: Option<bool>,
    pub chat_mic_since: Option<f64>,
    /// Operator pulpitu: (osobny model?, model) dla bieżącego mózgu.
    pub operator: Option<(bool, String)>,
    /// Uprawnienia mózgu: (internet, agent, folder, reguły „zawsze”).
    pub agent_mode: String,
    pub boss: String,
    pub last_voice: String,
    pub voice_label: String,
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
    /// Czat: linie z bufora transkrypcji (posortowane po czasie, bez dubli).
    pub chat: Vec<crate::event::ChatItem>,
    /// Czy przyszła już historia (`chat_history`) w tym połączeniu.
    pub chat_loaded: bool,
    /// Czy w buforze jest coś starszego niż najstarsza wczytana linia.
    pub chat_more: bool,
    /// Czekamy na stronę historii (żeby nie słać prośby co klatkę).
    pub chat_loading: bool,
    /// Ochrona transkrypcji (włączona, słowo, sekundy).
    pub transcript_privacy: Option<(bool, String, u32)>,
    pub privacy_test: Option<String>,
    pub privacy_test_preview: Option<(String, bool)>,
    pub last_transcript_erase: Option<(f64, TranscriptEraseOutcome)>,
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
    pub fn recent_transcript_erase(&self, now: f64) -> Option<TranscriptEraseOutcome> {
        self.last_transcript_erase
            .filter(|(at, _)| (0.0..7.0).contains(&(now - at)))
            .map(|(_, outcome)| outcome)
    }

    /// Dokłada linie czatu (historia i na żywo mogą się nakładać — dubel po czasie wylatuje).
    pub fn chat_merge(&mut self, items: &[crate::event::ChatItem]) {
        for it in items {
            match self.chat.binary_search_by(|l| l.t.total_cmp(&it.t)) {
                Ok(i) => {
                    let to_me = self.chat[i].to_me || it.to_me;
                    self.chat[i] = crate::event::ChatItem { to_me, ..it.clone() };
                }
                Err(i) => self.chat.insert(i, it.clone()),
            }
        }
        let cut = now_unix() - 24.0 * 3600.0;
        let old = self.chat.partition_point(|l| l.t < cut);
        self.chat.drain(..old);
    }

    pub fn subtitle(&self, now: f64) -> Option<(&str, f32)> {
        let age = self.subtitle_ended.map_or(0.0, |end| (now - end).max(0.0));
        let alpha = (1.0 - age / 2.5).clamp(0.0, 1.0) as f32;
        self.speaking_text.as_deref().filter(|_| alpha > 0.0).map(|text| (text, alpha))
    }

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
                self.chat_mic_since = None;
                self.vad = false;
                self.asr_busy = false;
                self.gate_busy = false;
                self.addressed_at = None;
                self.thinking = false;
                self.speaking = false;
                self.speaking_text = None;
                self.subtitle_ended = None;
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
            match &e.kind {
                EventKind::Gate { directed: true, .. } | EventKind::Fast { .. } => self.addressed_at = Some(t),
                EventKind::ChatLine(item) if item.kind == "typed" => self.addressed_at = Some(t),
                // Po odrzuceniu bramka czasem jeszcze prosi model o ocenę słabej transkrypcji.
                EventKind::Gate { directed: false, .. } if !self.thinking => self.addressed_at = None,
                EventKind::TranscriptErased { .. } => self.addressed_at = None,
                _ => {}
            }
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
            EventKind::Segment { dur_s, wav } => {
                self.pending_wav.clone_from(wav);
                self.pending_speaker_line = None;
                self.counters.segments += 1;
                self.asr_busy = true;
                self.open(SpanKind::Asr, t, format!("{dur_s:.1} s audio"));
            }
            EventKind::Asr { text, caption, dur_s, ms } => {
                let wav = self.pending_wav.take();
                self.pending_speaker_line = (!text.is_empty()).then_some(self.transcript.len());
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
                        caption: caption.clone(),
                        gate: None,
                        asr_ms: Some(*ms),
                        audio_s: Some(*dur_s),
                        wav,
                        speaker_parts: Vec::new(),
                    });
                }
            }
            EventKind::SpeakerTurns { parts } => {
                if let Some(i) = self.pending_speaker_line.take() {
                    self.transcript[i].speaker_parts.clone_from(parts);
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
                    self.transcript.push(Line { t, who: Who::Assistant, text: reply.clone(), caption: None, gate: None, asr_ms: None, audio_s: None, wav: None, speaker_parts: Vec::new() });
                }
            }
            EventKind::SoundDetected { inline: true, .. } => {}
            EventKind::Burp { .. } | EventKind::SoundDetected { .. } => {
                let label = match &e.kind {
                    EventKind::SoundDetected { label, caption, .. } => caption.as_deref().unwrap_or(label),
                    _ => "beknięcie", // starsze logi
                };
                self.transcript.push(Line { t, who: Who::System, text: format!("[{label}]"), caption: None, gate: None, asr_ms: None, audio_s: None, wav: None, speaker_parts: Vec::new() });
            }
            EventKind::TtsStart { text, chat_t } => {
                self.speaking_chat_t = *chat_t;
                self.subtitle_ended = None;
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
                self.subtitle_ended = Some(t);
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
                self.transcript.push(Line { t, who: Who::System, text: format!("⏰ {what}"), caption: None, gate: None, asr_ms: None, audio_s: None, wav: None, speaker_parts: Vec::new() });
            }
            EventKind::Watchers { items, orders } => {
                self.watchers = Some(items.clone());
                self.standing_orders.clone_from(orders);
            }
            EventKind::Reminders { items } => self.reminders = Some(items.clone()),
            EventKind::Mcp { servers, .. } => self.mcp = servers.clone(),
            EventKind::HueState(h) => self.hue = Some(h.clone()),
            EventKind::AsrModels(a) => self.asr = Some(a.clone()),
            EventKind::AsrProgress(p) => {
                if let Some(a) = &mut self.asr {
                    a.busy = Some(p.clone());
                }
            }
            EventKind::ChatLine(item) => self.chat_merge(std::slice::from_ref(item)),
            EventKind::ChatMark { t } => {
                if let Some(l) = self.chat.iter_mut().rev().find(|l| (l.t - t).abs() < 1e-6) {
                    l.to_me = true;
                }
            }
            EventKind::ChatHistory { items, more, .. } => {
                self.chat_merge(items);
                self.chat_loaded = true;
                self.chat_more = *more;
                self.chat_loading = false;
            }
            EventKind::TranscriptErased { since, seconds, deleted } => {
                self.chat.retain(|line| line.t < *since);
                self.latency.retain(|trace| trace.t < *since);
                self.speaking_text = None;
                self.last_transcript_erase = Some((t, TranscriptEraseOutcome::Done { seconds: *seconds, deleted: *deleted }));
            }
            EventKind::TranscriptEraseFailed => {
                self.last_transcript_erase = Some((t, TranscriptEraseOutcome::Failed));
            }
            EventKind::TranscriptPrivacy { enabled, word, seconds } => {
                self.transcript_privacy = Some((*enabled, word.clone(), *seconds));
            }
            EventKind::PrivacyTest { result } => {
                if result == "listening" {
                    self.privacy_test_preview = None;
                }
                self.privacy_test = Some(result.clone());
            }
            EventKind::PrivacyTestPreview { text, partial } => {
                if !e.replay {
                    self.privacy_test_preview = Some((text.clone(), *partial));
                }
                return;
            }
            EventKind::Latency { text, total_s, silent, stages } => push_capped(
                &mut self.latency,
                LatencyTrace { t: e.t, text: text.clone(), total_s: *total_s, silent: *silent, stages: stages.clone() },
                20,
            ),
            EventKind::FastConfig { enabled } => self.fast_on = Some(*enabled),
            EventKind::InterjectionsConfig { enabled, media, spontaneous, level } => {
                self.spontaneous = *spontaneous;
                self.interjection_level = *level;
                self.interjections_on = Some(*enabled);
                self.media_corrections = *media;
            }
            EventKind::OverlayConfig { enabled } => self.overlay_on = Some(*enabled),
            EventKind::ChatDictation { .. } => return,
            EventKind::ChatMic { armed } => self.chat_mic_since = armed.then_some(t),
            EventKind::ListeningConfig { enabled, switchable } => {
                self.listening = switchable.then_some(*enabled);
                if !enabled {
                    self.chat_mic_since = None;
                    self.vad = false;
                    self.asr_busy = false;
                    self.gate_busy = false;
                }
            }
            EventKind::VoiceRepliesConfig { enabled } => self.voice_replies = Some(*enabled),
            EventKind::RemoteConfig(config) => self.remote = Some(config.clone()),
            EventKind::AudioConfig(config) => self.audio = Some(config.clone()),
            EventKind::OperatorConfig { separate, model, .. } => self.operator = Some((*separate, model.clone())),
            EventKind::BrainPerms { web, agent, dir, rules, mode, boss, last_voice, voice_label } => {
                self.brain_perms = Some((*web, *agent, dir.clone(), rules.clone()));
                self.agent_mode.clone_from(mode);
                self.boss.clone_from(boss);
                self.last_voice.clone_from(last_voice);
                self.voice_label.clone_from(voice_label);
            }
            EventKind::PermRequest { id, tool, title, detail, note, always } => {
                if !self.perm_requests.iter().any(|r| r.id == *id) {
                    self.perm_requests.push(PermReq { id: id.clone(), tool: tool.clone(), title: title.clone(), detail: detail.clone(),
                        note: note.clone(), always: always.clone() });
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
            EventKind::Devices { devices, current, switchable, processing, outputs, current_output } => {
                self.outputs.clone_from(outputs);
                self.current_output = *current_output;
                self.mic_processing = *processing;
                self.devices = devices.clone();
                self.current_device = *current;
                self.devices_switchable = *switchable;
            }
            EventKind::Name { name } => self.name = Some(name.clone()),
            EventKind::VoiceConfig { engine, engines, loading, engine_error, available, voices, voice, speed, steps, volume } => {
                self.voice = Some(VoiceInfo {
                    engines: engines.clone(),
                    loading: loading.clone(),
                    engine_error: engine_error.clone(),
                    engine: engine.clone(),
                    available: *available,
                    voices: voices.clone(),
                    voice: voice.clone(),
                    speed: *speed,
                    steps: *steps,
                    volume: *volume,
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
            EventKind::BargeReview(review) => push_capped(&mut self.barge_reviews, review.clone(), 150),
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
    fn audio_selection_is_independent_of_fallback() {
        let mut model = AssistantModel::default();
        model.apply(ev(r#"{"t":1,"type":"audio_config","hosts":["node"],"diar":{"selected":"node","active":"","device":"cpu","state":"fallback"},"phonon":{"selected":"node","active":"node","device":"cuda","state":"ready"},"replay":true}"#));
        let audio = model.audio.unwrap();
        assert_eq!(audio.diar.selected, "node");
        assert!(audio.diar.active.is_empty());
        assert_eq!(audio.phonon.active, "node");
        let cmd = crate::Command::SetAudioHost { action: "diar".into(), host: "".into() };
        assert_eq!(serde_json::to_value(cmd).unwrap(), serde_json::json!({"cmd":"set_audio_host","action":"diar","host":""}));
    }

    #[test]
    fn remote_gate_status_survives_reconnect() {
        let mut model = AssistantModel::default();
        model.apply(ev(r#"{"t":1,"type":"remote_config","hosts":[{"host":"node","windows":true,"ready":false}],"enabled":true,"replay":true}"#));
        let status = model.remote.unwrap();
        assert!(status.enabled && !status.hosts[0].ready);
        assert_eq!(status.hosts[0].host, "node");
        let cmd = crate::Command::SetRemote { enabled: false, hosts: status.hosts, whisper: "node".into(), remote_asr_model: "cohere-transcribe-2".into() };
        let request = serde_json::to_value(cmd).unwrap();
        assert_eq!(request["cmd"], "set_remote");
        assert_eq!(request["whisper"], "node");
        assert_eq!(request["remote_asr_model"], "cohere-transcribe-2");
        assert_eq!(request["hosts"][0]["windows"], true);
    }

    #[test]
    fn interjections_follow_backend_on_reconnect() {
        let mut model = AssistantModel::default();
        assert_eq!(model.interjections_on, None);
        model.apply(ev(r#"{"t":1,"type":"interjections_config","enabled":true,"media":true,"spontaneous":true,"level":2,"replay":true}"#));
        assert_eq!(model.interjection_level, Some(2));
        assert_eq!(model.media_corrections, Some(true));
        assert_eq!(model.spontaneous, Some(true));
        assert_eq!(model.interjections_on, Some(true));
        model.apply(ev(r#"{"t":2,"type":"interjections_config","enabled":false}"#));
        assert_eq!(model.interjections_on, Some(false));
        assert_eq!(model.media_corrections, None);
        assert_eq!(model.spontaneous, None);
    }

    #[test]
    fn reconnect_restores_listening_switch() {
        let mut model = AssistantModel::default();
        model.apply(ClientMsg::Connected { addr: "127.0.0.1:47800".parse().unwrap() });
        model.apply(ev(r#"{"t":1,"type":"listening_config","enabled":false,"switchable":true,"replay":true}"#));
        assert_eq!(model.listening, Some(false));
        model.apply(ev(r#"{"t":2,"type":"listening_config","enabled":true,"switchable":true}"#));
        assert_eq!(model.listening, Some(true));
    }

    #[test]
    fn transcript_feedback_distinguishes_erasure_empty_range_and_failure() {
        let mut model = AssistantModel::default();
        model.apply(ev(r#"{"t":10,"type":"transcript_erased","since":0,"seconds":45,"deleted":9}"#));
        assert_eq!(model.recent_transcript_erase(12.0), Some(TranscriptEraseOutcome::Done { seconds: 45, deleted: 9 }));
        assert_eq!(model.recent_transcript_erase(17.0), None);
        model.apply(ev(r#"{"t":18,"type":"transcript_erased","since":0,"seconds":45,"deleted":0}"#));
        assert_eq!(model.recent_transcript_erase(19.0), Some(TranscriptEraseOutcome::Done { seconds: 45, deleted: 0 }));
        model.apply(ev(r#"{"t":20,"type":"transcript_erase_failed"}"#));
        assert_eq!(model.recent_transcript_erase(21.0), Some(TranscriptEraseOutcome::Failed));
    }

    #[test]
    fn text_only_reply_survives_start_and_end_between_frames() {
        let mut model = AssistantModel::default();
        model.apply(ev(r#"{"t":1,"type":"tts_start","text":"Raz","silent":true}"#));
        model.apply(ev(r#"{"t":1,"type":"tts_text","text":"Raz dwa"}"#));
        model.apply(ev(r#"{"t":1,"type":"tts_end"}"#));
        assert!(!model.speaking);
        assert_eq!(model.subtitle(1.0), Some(("Raz dwa", 1.0)));
        assert!(model.subtitle(3.49).is_some());
        assert!(model.subtitle(3.5).is_none());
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
    fn inline_sound_is_displayed_once_and_gate_uses_plain_text() {
        let mut m = AssistantModel::default();
        m.apply(ev(r#"{"t":1,"type":"sound_detected","label":"śmiech","score":0.8,"inline":true}"#));
        m.apply(ev(r#"{"t":2,"type":"asr","text":"Wigner, patrz!","caption":"Wigner, [śmiech] patrz!","dur_s":2,"ms":100}"#));
        m.apply(ev(r#"{"t":3,"type":"gate","text":"Wigner, patrz!","p":1,"directed":true,"threshold":0.3,"signals":{},"ms":0}"#));
        assert_eq!(m.transcript.len(), 1);
        assert_eq!(m.transcript[0].caption.as_deref(), Some("Wigner, [śmiech] patrz!"));
        assert!(m.transcript[0].gate.as_ref().unwrap().directed);
    }

    #[test]
    fn speaker_parts_belong_to_the_current_asr_line() {
        let mut m = AssistantModel::default();
        let asr = r#"{"t":1,"type":"asr","text":"Tak. Tak.","dur_s":2,"ms":200}"#;
        let turns = r#"{"t":2,"type":"speaker_turns","parts":[{"who":"głos 1","text":"Tak."},{"who":"Anna (głos 2)","text":"Tak."}]}"#;
        m.apply(ev(turns)); // powtórka może zaczynać się w połowie fragmentu
        m.apply(ev(asr));
        m.apply(ev(asr));
        m.apply(ev(turns));
        assert!(m.transcript[0].speaker_parts.is_empty());
        assert_eq!(m.transcript[1].speaker_parts[1].who, "Anna (głos 2)");
        assert_eq!(m.transcript[1].text, "Tak. Tak.");
    }

    #[test]
    fn audio_belongs_only_to_its_segment() {
        let mut m = AssistantModel::default();
        let audio = r#"{"t":1,"type":"segment","dur_s":2,"wav":"a.wav"}"#;
        let speech = r#"{"t":2,"type":"asr","text":"Tak","dur_s":2,"ms":200}"#;
        m.apply(ev(audio));
        m.apply(ev(speech));
        m.apply(ev(audio));
        m.apply(ev(r#"{"t":3,"type":"asr","text":"","dur_s":2,"ms":200}"#));
        m.apply(ev(speech));
        assert_eq!(m.transcript[0].wav.as_deref(), Some("a.wav"));
        assert!(m.transcript[1].wav.is_none());
    }

    #[test]
    fn rms_scale() {
        assert_eq!(rms_to_norm(0.0), 0.0);
        assert!(rms_to_norm(0.05) > 0.5);
        assert_eq!(rms_to_norm(1.0), 1.0);
    }
}
