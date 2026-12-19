//! Protokół: asystent (Python) wystawia serwer TCP na 127.0.0.1 i pluje JSON-em,
//! jedna linia = jedno zdarzenie. Każde ma `t` (unix, sekundy) i `type`.
//! Po połączeniu leci `hello` ze stanem + powtórka ostatnich zdarzeń z `"replay": true`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const DEFAULT_ADDR: &str = "127.0.0.1:47800";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct HelloState {
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub vad: bool,
    #[serde(default)]
    pub thinking: bool,
    #[serde(default)]
    pub speaking: bool,
    #[serde(default)]
    pub muted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AudioDevice {
    #[serde(default)]
    pub host: String,
    pub index: i64,
    pub name: String,
    #[serde(default)]
    pub default: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct MicProcessing {
    pub gain_db: f32,
    pub threshold_db: f32,
    pub ratio: f32,
    pub ceiling_db: f32,
    pub channel: u8,
}

/// Personalizacja: szybkie wybory (puste = domyślnie) + własny tekst. Ten sam kształt w zdarzeniu i komendzie.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Profile {
    /// imię użytkownika (jak Wigner ma się zwracać)
    #[serde(default)]
    pub name: String,
    /// „o mnie i moim domu”
    #[serde(default)]
    pub about: String,
    /// „własne instrukcje”
    #[serde(default)]
    pub style: String,
    /// "" | warm | matter | playful | blunt
    #[serde(default)]
    pub tone: String,
    /// "" | low | high
    #[serde(default)]
    pub enthusiasm: String,
    /// "" | short | long
    #[serde(default)]
    pub length: String,
    /// "" (na ty) | pan | pani
    #[serde(default)]
    pub address: String,
}

/// Szybka akcja bieżącej sytuacji: fraza (np. „dalej”) → klawisze w aktywnym oknie.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SituationAction {
    pub phrases: Vec<String>,
    pub keys: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Watcher {
    pub id: String,
    pub name: String,
    pub pattern: String,
    #[serde(default)]
    pub columns: Vec<String>,
    pub file: String,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OrderOptions {
    pub thinking: Option<bool>,
    pub context_min: u16,
    pub previous_entry: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StandingOrder {
    #[serde(flatten)]
    pub options: OrderOptions,
    #[serde(default = "task_enabled")]
    pub notify: bool,
    pub id: String,
    #[serde(default = "task_enabled")]
    pub enabled: bool,
    pub name: String,
    pub task: String,
    pub file: String,
    pub every_min: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SpeakerPart {
    pub who: String,
    pub text: String,
}

/// Linia czatu / historii: wypowiedź z bufora transkrypcji (365 dni).
/// `kind`: "heard" (mikrofon) / "typed" (czat) / "assistant" / "sound".
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChatItem {
    pub t: f64,
    pub kind: String,
    /// Kto mówił po ludzku („Józef (głos 2)”), "" gdy nie wiadomo.
    #[serde(default)]
    pub who: String,
    pub text: String,
    /// Do asystenta (bramka / imię / czat) — reszta to rozmowa w pokoju.
    #[serde(default)]
    pub to_me: bool,
}

/// Przypomnienie / minutnik z data/reminders.json (przeżywa restart asystenta).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Reminder {
    pub id: String,
    pub text: String,
    /// Unix timestamp terminu.
    pub due: f64,
    /// none / daily / weekdays / weekly
    #[serde(default)]
    pub repeat: String,
    /// "przypomnienie" albo "minutnik"
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub created: f64,
    /// Gotowy opis po polsku („14:00, codziennie: leki”).
    #[serde(default)]
    pub label: String,
}

/// Serwer MCP podpięty do mózgu: wbudowany „pc” albo własny z data/mcp_servers.json.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct McpServer {
    pub name: String,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub enabled: bool,
    /// connected / failed / pending / … (`None` = mózg jeszcze nie zgłosił).
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tools: u32,
    /// Gotowiec: mem / files / ha / custom (pusty dla wbudowanego).
    #[serde(default)]
    pub preset: String,
    /// Wolno używać bez pytania (`None` = tak).
    #[serde(default)]
    pub allow: Option<bool>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub folder: String,
    /// Polecenie (własny serwer stdio), np. `npx -y @modelcontextprotocol/server-github`.
    #[serde(default)]
    pub command: String,
    /// Zmienne „NAZWA=••••” — wartości nigdy nie przychodzą do UI.
    #[serde(default)]
    pub env: String,
    #[serde(default)]
    pub has_secret: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct RemoteHost {
    pub host: String,
    pub windows: bool,
    pub ready: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct AudioRoute {
    pub selected: String,
    pub active: String,
    pub device: String,
    pub state: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct AudioConfig {
    pub hosts: Vec<String>,
    pub diar: AudioRoute,
    pub phonon: AudioRoute,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct RemoteConfig {
    pub hosts: Vec<RemoteHost>,
    pub enabled: bool,
    #[serde(default)]
    pub whisper: String,
    #[serde(default)]
    pub whisper_ready: bool,
    #[serde(default)]
    pub whisper_active: bool,
    #[serde(default)]
    pub remote_asr_model: String,
}

/// Etap odpowiedzi w trybie debug (zdarzenie `latency`): ile trwał i czy przekroczył budżet.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct LatencyStage {
    pub name: String,
    pub s: f32,
    #[serde(default)]
    pub slow: bool,
    #[serde(default)]
    pub note: String,
}

/// Model mowy z asr_models.json i jego stan na tym komputerze.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct AsrModel {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub size_gb: f32,
    #[serde(default)]
    pub vram_gb: f32,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default)]
    pub installed: bool,
    /// Ile dojdzie za silnik (Cohere: osobny venv z PyTorchem), gdy jeszcze go nie ma.
    #[serde(default)]
    pub engine_gb: f32,
    #[serde(default)]
    pub disk_gb: f32,
    #[serde(default)]
    pub active: bool,
    /// Ile GB VRAM brakuje, żeby ten model w ogóle wstał (None = wejdzie)
    #[serde(default)]
    pub vram_short: Option<f32>,
}

/// Postęp pobierania modelu mowy.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct AsrProgress {
    pub id: String,
    /// start / engine / model / done
    #[serde(default)]
    pub stage: String,
    #[serde(default)]
    pub frac: f32,
    #[serde(default)]
    pub done_gb: f32,
    #[serde(default)]
    pub total_gb: f32,
}

/// Wszystkie modele mowy, aktywny, trwające pobieranie i przełączanie.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct AsrModels {
    #[serde(default)]
    pub models: Vec<AsrModel>,
    #[serde(default)]
    pub active: String,
    #[serde(default)]
    pub busy: Option<AsrProgress>,
    #[serde(default)]
    pub switching: Option<String>,
    #[serde(default)]
    pub clean: bool,
    /// Cohere kompiluje kubełki długości w tle: [gotowe, wszystkie]; do tego czasu zdania idą wolniejszą ścieżką
    #[serde(default)]
    pub warming: Option<[u32; 2]>,
}

/// Stan Philips Hue: sparowanie z UI (wyszukiwanie mostka, czekanie na przycisk).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct HueState {
    #[serde(default)]
    pub paired: bool,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub lights: u32,
    #[serde(default)]
    pub rooms: Vec<String>,
    /// idle / searching / found / waiting / paired / error
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub found_ip: Option<String>,
    #[serde(default)]
    pub msg: Option<String>,
}

fn task_enabled() -> bool { true }

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind { Watcher, Order }

#[derive(Clone, Serialize, PartialEq)]
#[serde(transparent)]
pub struct HuggingFaceToken(pub String);

impl std::fmt::Debug for HuggingFaceToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[ukryty]")
    }
}

/// Komendy UI → asystent (kanał zwrotny, ta sama linia JSON).
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    ListDevices,
    SetOrderNotifications { id: String, enabled: bool },
    SetTaskEnabled { kind: TaskKind, id: String, enabled: bool },
    RemoveTask { kind: TaskKind, id: String },
    EditTask { kind: TaskKind, id: String, name: String, rule: String, file: String,
               #[serde(flatten)] options: Option<OrderOptions>,
               #[serde(skip_serializing_if = "Option::is_none")] columns: Option<Vec<String>>, every_min: Option<f64> },
    SetDevice { index: Option<i64> },
    SetOutputDevice { index: Option<i64> },
    SetMicProcessing { processing: MicProcessing },
    SetName { name: String },
    /// Szybkie komendy (światła, muzyka, głośność, minutnik od razu, bez mózgu).
    SetFast { enabled: bool },
    SetInterjections { enabled: bool },
    SetSpontaneous { enabled: bool },
    /// Czułość wtrąceń i zagadywania: 0 rzadko, 1 normalnie, 2 często, 3 non stop.
    SetInterjectionLevel { level: u8 },
    SetRemote { enabled: bool, hosts: Vec<RemoteHost>, whisper: String, #[serde(default)] remote_asr_model: String },
    SetAudioHost { action: String, host: String },
    SetMediaCorrections { enabled: bool },
    /// Ramka „Wigner steruje komputerem” przy operatorze (wyłączona = bez ramki, klik/Esc dalej hamuje).
    SetOverlay { enabled: bool },
    /// Odpowiedzi głosem (wyłączone = tylko napisy; przypomnienia mówią zawsze).
    SetVoiceReplies { enabled: bool },
    /// Operator pulpitu: osobny (mocniejszy) model czy ten sam co rozmowa; `model` dla bieżącego mózgu.
    SetOperator { separate: Option<bool>, model: Option<String> },
    /// Odpowiedź na prośbę o zgodę: "allow" | "always" | "deny".
    PermAnswer { id: String, decision: String },
    /// Uprawnienia mózgu: internet (WebFetch), pełny agent (Bash, pliki) i jego folder.
    SetBrainPerms {
        web: Option<bool>, agent: Option<bool>, dir: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        boss: Option<String>,
    },
    /// Usuń zapamiętaną zgodę „zawsze” (indeks z listy `brain_perms.rules`).
    RemovePermRule { index: usize },
    /// Mózg: "claude" albo "codex", model z listy, effort (tylko Codex).
    SetBrain { brain: String, model: Option<String>, effort: Option<String>, thinking: Option<bool> },
    /// Głos syntezatora: styl (np. "F3"), tempo 0,7–2,0, jakość (kroki syntezy 5–12), głośność 0–100 %. Wszystko opcjonalne.
    SetVoice {
        voice: Option<String>,
        speed: Option<f32>,
        steps: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        volume: Option<u32>,
    },
    /// Powiedz zdanie próbne aktualnym głosem.
    PreviewVoice,
    SetTtsEngine {
        engine: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        token: Option<HuggingFaceToken>,
    },
    /// Dodaj przypomnienie: `at` = "GG:MM" (najbliższa taka godzina) albo "RRRR-MM-DD GG:MM";
    /// `repeat` = none / daily / weekdays / weekly.
    AddReminder { text: String, at: String, repeat: String },
    /// Usuń przypomnienie (po id).
    RemoveReminder { id: String },
    /// Zakończ bieżącą sytuację (np. tryb prezentacji) przed czasem.
    ClearSituation,
    /// Personalizacja (cały profil). Nowa sesja mózgu po 2 s spokoju.
    SetProfile(Profile),
    /// Sytuacja z okna „Teraz”: edycja albo ręczne ustawienie (te same bezpieczniki klawiszy).
    SetSituation { text: String, minutes: f32, actions: Vec<SituationAction> },
    /// „Co teraz robisz?” — mózg sam układa sytuację i akcje (odpowiada tagiem, nic nie mówi).
    AskSituation { text: String },
    /// Włącz/wyłącz własny serwer MCP (restart sesji mózgu).
    SetMcp { name: String, enabled: bool },
    /// Przeczytaj data/mcp_servers.json od nowa (nowa sesja mózgu).
    ReloadMcp,
    /// Dodaj / zmień integrację (gotowiec albo własny serwer MCP). Puste `token`/`env` = bez zmian.
    SaveIntegration {
        name: String,
        old_name: Option<String>,
        preset: String,
        description: String,
        command: String,
        env: String,
        url: String,
        token: String,
        folder: String,
        allow: bool,
    },
    RemoveIntegration { name: String },
    /// Philips Hue: szukaj mostka w sieci / sparuj (czeka na przycisk) / odłącz.
    HueDiscover,
    /// Modele mowy: lista, pobranie, anulowanie, usunięcie, przełączenie, tryb „bez yyy” (Cohere).
    AsrList,
    AsrInstall { id: String },
    AsrCancel,
    AsrRemove { id: String },
    AsrUse { id: String },
    AsrClean { enabled: bool },
    HuePair { ip: String },
    HueRemove,
    /// Zamknij cały stos (asystent + jego procesy, serwer głosu, bramka) — „Zakończ” w trayu.
    Shutdown,
    /// Wiadomość wpisana w czacie (bez bramki, jak „Wigner, …”).
    ChatSend { text: String, #[serde(default, skip_serializing_if = "Option::is_none")] image_jpeg: Option<String> },
    ChatInterject,
    ChatInterrupt,
    SetChatMic { armed: bool },
    SetListening { enabled: bool },
    SetTranscriptPrivacy { enabled: bool, word: String, seconds: u32 },
    TestTranscriptPrivacy { word: String },
    /// Poproś o stronę historii z bufora: `limit` linii starszych niż `before` (brak = najnowsze).
    /// `all` = też rozmowa w pokoju (domyślnie tylko to, co do asystenta, i jego odpowiedzi).
    /// Odpowiedź: `chat_history`.
    ChatHistory { before: Option<f64>, limit: Option<u32>, all: bool },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BargeReview {
    pub sampled: f64,
    pub heard: String,
    pub spoken: String,
    pub interrupted: bool,
    pub would_interrupt: Option<bool>,
    pub score: Option<f32>,
    pub wav: Option<String>,
    pub error: Option<String>,
    pub audio_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    BargeReview(BargeReview),
    Hello {
        pid: u32,
        #[serde(default)]
        version: String,
        #[serde(default)]
        config: serde_json::Value,
        #[serde(default)]
        state: HelloState,
    },
    /// Etap startu („ładuję Whispera…”).
    Status { msg: String },
    /// Wszystko wstało, słuchamy.
    Ready,
    /// Poziom mikrofonu, ~15 razy na sekundę.
    Level {
        rms: f32,
        peak: f32,
        #[serde(default)]
        muted: bool,
    },
    /// Silero VAD: początek / koniec mowy.
    Vad { active: bool },
    /// Wycięty segment mowy idzie do Whispera.
    Segment { dur_s: f32, #[serde(default)] wav: Option<String> },
    /// Whisper skończył.
    Asr { text: String, caption: Option<String>, dur_s: f32, ms: f32 },
    SpeakerTurns { parts: Vec<SpeakerPart> },
    /// Werdykt bramki basala.
    Gate {
        text: String,
        p: f32,
        directed: bool,
        #[serde(default)]
        threshold: f32,
        #[serde(default)]
        signals: BTreeMap<String, f32>,
        ms: f32,
    },
    /// Amplituda głosu asystenta podczas mówienia (~30 Hz), gdy syntezator ją zna.
    Voice { rms: f32 },
    BrainStart,
    BrainEnd {
        reply: String,
        silent: bool,
        secs: f32,
    },
    Burp { score: f32 },
    SoundDetected { label: String, score: f32, caption: Option<String>, #[serde(default)] inline: bool },
    TtsStart { text: String, chat_t: Option<f64> },
    /// Odpowiedź strumieniem: to, co asystent już powiedział (rośnie zdanie po zdaniu).
    TtsText { text: String },
    TtsEnd,
    Timer { secs: f32, what: String },
    TimerRing { what: String },
    /// Aktualna lista przypomnień (po każdej zmianie pliku).
    Reminders { items: Vec<Reminder> },
    Watchers { items: Vec<Watcher>, #[serde(default)] orders: Vec<StandingOrder> },
    /// Philips Hue: sparowane? i stan parowania z UI.
    HueState(HueState),
    /// Modele mowy (asr_models.json) i ich stan.
    AsrModels(AsrModels),
    AsrProgress(AsrProgress),
    /// Nowa linia w buforze transkrypcji (czat w widgecie).
    ChatLine(ChatItem),
    /// Linia o czasie `t` okazała się „do asystenta”.
    ChatMark { t: f64 },
    TranscriptErased { since: f64, seconds: u32, deleted: u32 },
    TranscriptEraseFailed,
    /// Strona historii z bufora (na prośbę `chat_history`); `more` = jest coś starszego.
    ChatHistory {
        items: Vec<ChatItem>,
        #[serde(default)]
        before: Option<f64>,
        #[serde(default)]
        more: bool,
        #[serde(default)]
        all: bool,
    },
    /// Rozkład opóźnienia jednej odpowiedzi: od końca mowy do pierwszego dźwięku / akcji.
    Latency {
        text: String,
        total_s: f32,
        #[serde(default)]
        silent: bool,
        stages: Vec<LatencyStage>,
    },
    /// Czy szybkie komendy są włączone (przyklejone — nowy klient dostaje od razu).
    FastConfig { enabled: bool },
    InterjectionsConfig { enabled: bool, #[serde(default)] media: Option<bool>, #[serde(default)] spontaneous: Option<bool>, #[serde(default)] level: Option<u8> },
    /// Czy ramka sterowania pulpitem jest widoczna (sticky).
    OverlayConfig { enabled: bool },
    /// Czy Wigner odpowiada głosem (sticky).
    VoiceRepliesConfig { enabled: bool },
    RemoteConfig(RemoteConfig),
    AudioConfig(AudioConfig),
    ChatMic { armed: bool },
    ListeningConfig { enabled: bool, switchable: bool },
    TranscriptPrivacy { enabled: bool, word: String, seconds: u32 },
    PrivacyTest { result: String },
    PrivacyTestPreview { text: String, partial: bool },
    ChatDictation { text: String },
    /// Uprawnienia mózgu (sticky).
    BrainPerms {
        #[serde(default)]
        mode: String,
        #[serde(default)]
        boss: String,
        #[serde(default)]
        last_voice: String,
        #[serde(default)]
        voice_label: String,
        web: bool,
        agent: bool,
        #[serde(default)]
        dir: String,
        #[serde(default)]
        rules: Vec<String>,
    },
    /// Mózg (tryb agenta) prosi o zgodę — okienko w widgecie.
    PermRequest {
        id: String,
        #[serde(default)]
        tool: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        detail: String,
        #[serde(default)]
        note: String,
        /// Napis reguły „zawsze” albo brak, gdy byłaby za szeroka.
        #[serde(default)]
        always: Option<String>,
    },
    /// Prośba rozstrzygnięta (klik, głos, reguła albo anulowanie).
    PermDone {
        id: String,
        #[serde(default)]
        decision: String,
    },
    /// Operator pulpitu dla bieżącego mózgu (sticky).
    OperatorConfig {
        separate: bool,
        #[serde(default)]
        brain: String,
        #[serde(default)]
        model: String,
    },
    /// Personalizacja (sticky).
    Profile(Profile),
    /// Operator przejął pulpit / oddał go.
    OperatorStart {
        #[serde(default)]
        task: String,
    },
    OperatorEnd,
    /// Wykonano szybką komendę (bez mózgu).
    Fast { what: String, say: String },
    /// Sytuacja ustawiona przez mózg (kontekst bramki + szybkie akcje). Puste `text` = brak.
    Situation {
        #[serde(default)]
        text: String,
        #[serde(default)]
        until: f64,
        /// od kiedy trwa [unix s]
        #[serde(default)]
        since: f64,
        #[serde(default)]
        actions: Vec<SituationAction>,
    },
    /// Mózg dobiera sytuację z „Co teraz robisz?” (puste `text` = skończył).
    SituationAsking {
        #[serde(default)]
        text: String,
    },
    /// Podgrzewanie w tle (bramka / sesja mózgu), żeby zimny start nie trafił w pytanie.
    Warm {
        what: String,
        #[serde(default)]
        ms: Option<f32>,
        #[serde(default)]
        why: Option<String>,
        #[serde(default)]
        error: Option<String>,
    },
    /// Serwery MCP i ich stan w bieżącej sesji mózgu.
    Mcp {
        servers: Vec<McpServer>,
        #[serde(default)]
        brain: Option<String>,
    },
    /// Lustro linii z konsoli asystenta.
    Log { icon: String, msg: String },
    Error { msg: String },
    /// Lista wejść audio + aktualnie używane (`None` = domyślne systemowe).
    Devices {
        devices: Vec<AudioDevice>,
        #[serde(default)]
        outputs: Vec<AudioDevice>,
        current_output: Option<i64>,
        #[serde(default)]
        processing: Option<MicProcessing>,
        current: Option<i64>,
        #[serde(default)]
        switchable: bool,
    },
    /// Imię asystenta (to, na które reaguje bramka i którym przedstawia się Claude).
    Name { name: String },
    /// Głos syntezatora (Supertonic) — wybór i ustawienia.
    VoiceConfig {
        #[serde(default)]
        engines: Vec<String>,
        #[serde(default)]
        loading: Option<String>,
        #[serde(default)]
        engine_error: Option<String>,
        #[serde(default)]
        engine: String,
        #[serde(default)]
        available: bool,
        #[serde(default)]
        voices: Vec<String>,
        #[serde(default)]
        voice: Option<String>,
        #[serde(default)]
        speed: f32,
        #[serde(default)]
        steps: u32,
        /// Głośność mowy w procentach; starszy asystent jej nie wysyła = 100.
        #[serde(default = "full_volume")]
        volume: u32,
    },
    /// Aktualny mózg + co można wybrać (modele Codexa pochodzą z konta użytkownika).
    BrainConfig {
        brain: String,
        model: String,
        #[serde(default)]
        effort: Option<String>,
        /// Myślenie modelu (wyłączone = szybciej i zwięźlej).
        #[serde(default)]
        thinking: bool,
        #[serde(default)]
        options: BTreeMap<String, Vec<String>>,
        #[serde(default)]
        efforts: BTreeMap<String, Vec<String>>,
    },
    #[serde(other)]
    Unknown,
}

impl EventKind {
    pub fn name(&self) -> &'static str {
        match self {
            EventKind::Hello { .. } => "hello",
            EventKind::Status { .. } => "status",
            EventKind::Ready => "ready",
            EventKind::BargeReview(_) => "barge_review",
            EventKind::Level { .. } => "level",
            EventKind::Vad { .. } => "vad",
            EventKind::Segment { .. } => "segment",
            EventKind::Asr { .. } => "asr",
            EventKind::SpeakerTurns { .. } => "speaker_turns",
            EventKind::Gate { .. } => "gate",
            EventKind::Voice { .. } => "voice",
            EventKind::BrainStart => "brain_start",
            EventKind::BrainEnd { .. } => "brain_end",
            EventKind::Burp { .. } => "burp",
            EventKind::SoundDetected { .. } => "sound_detected",
            EventKind::TtsStart { .. } => "tts_start",
            EventKind::TtsText { .. } => "tts_text",
            EventKind::TtsEnd => "tts_end",
            EventKind::Timer { .. } => "timer",
            EventKind::TimerRing { .. } => "timer_ring",
            EventKind::Watchers { .. } => "watchers",
            EventKind::Reminders { .. } => "reminders",
            EventKind::Mcp { .. } => "mcp",
            EventKind::HueState(_) => "hue_state",
            EventKind::AsrModels(_) => "asr_models",
            EventKind::AsrProgress(_) => "asr_progress",
            EventKind::Latency { .. } => "latency",
            EventKind::FastConfig { .. } => "fast_config",
            EventKind::InterjectionsConfig { .. } => "interjections_config",
            EventKind::OverlayConfig { .. } => "overlay_config",
            EventKind::ChatMic { .. } => "chat_mic",
            EventKind::ListeningConfig { .. } => "listening_config",
            EventKind::TranscriptPrivacy { .. } => "transcript_privacy",
            EventKind::PrivacyTest { .. } => "privacy_test",
            EventKind::PrivacyTestPreview { .. } => "privacy_test_preview",
            EventKind::ChatDictation { .. } => "chat_dictation",
            EventKind::VoiceRepliesConfig { .. } => "voice_replies_config",
            EventKind::RemoteConfig(_) => "remote_config",
            EventKind::AudioConfig(_) => "audio_config",
            EventKind::OperatorConfig { .. } => "operator_config",
            EventKind::BrainPerms { .. } => "brain_perms",
            EventKind::PermRequest { .. } => "perm_request",
            EventKind::PermDone { .. } => "perm_done",
            EventKind::Profile(_) => "profile",
            EventKind::OperatorStart { .. } => "operator_start",
            EventKind::OperatorEnd => "operator_end",
            EventKind::Fast { .. } => "fast",
            EventKind::Situation { .. } => "situation",
            EventKind::SituationAsking { .. } => "situation_asking",
            EventKind::Warm { .. } => "warm",
            EventKind::Log { .. } => "log",
            EventKind::Error { .. } => "error",
            EventKind::Devices { .. } => "devices",
            EventKind::Name { .. } => "name",
            EventKind::BrainConfig { .. } => "brain_config",
            EventKind::VoiceConfig { .. } => "voice_config",
            EventKind::ChatLine(_) => "chat_line",
            EventKind::ChatMark { .. } => "chat_mark",
            EventKind::TranscriptErased { .. } => "transcript_erased",
            EventKind::TranscriptEraseFailed => "transcript_erase_failed",
            EventKind::ChatHistory { .. } => "chat_history",
            EventKind::Unknown => "?",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    /// Unix timestamp po stronie asystenta [s].
    pub t: f64,
    /// Zdarzenie z powtórki po połączeniu (historia, nie „teraz”).
    pub replay: bool,
    pub kind: EventKind,
    /// Surowa linia — do podglądu w oknie debug.
    pub raw: String,
}

#[derive(Debug)]
pub enum ParseError {
    Json(serde_json::Error),
    NotObject,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Json(e) => write!(f, "{e}"),
            ParseError::NotObject => write!(f, "linia nie jest obiektem JSON"),
        }
    }
}

impl Event {
    pub fn parse(line: &str) -> Result<Event, ParseError> {
        let v: serde_json::Value = serde_json::from_str(line).map_err(ParseError::Json)?;
        let obj = v.as_object().ok_or(ParseError::NotObject)?;
        let t = obj.get("t").and_then(|x| x.as_f64()).unwrap_or_else(now_unix);
        let replay = obj.get("replay").and_then(|x| x.as_bool()).unwrap_or(false);
        let kind = serde_json::from_value::<EventKind>(v).map_err(ParseError::Json)?;
        Ok(Event { t, replay, kind, raw: line.to_owned() })
    }
}

pub fn now_unix() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn full_volume() -> u32 {
    100
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_options_round_trip_and_inherit() {
        let mut order: StandingOrder = serde_json::from_str(
            r#"{"id":"a","name":"notes","task":"notes","file":"a.md","every_min":10,"runs":5}"#
        ).unwrap();
        assert_eq!(order.options, OrderOptions::default());
        order.options = OrderOptions { thinking: Some(false), context_min: 3, previous_entry: true };
        let parsed: StandingOrder = serde_json::from_value(serde_json::to_value(&order).unwrap()).unwrap();
        assert_eq!(parsed, order);
        let cmd = Command::EditTask { kind: TaskKind::Order, id: order.id, name: order.name, rule: order.task,
            file: order.file, columns: None, every_min: Some(order.every_min),
            options: Some(OrderOptions { thinking: None, ..order.options }) };
        let json = serde_json::to_value(cmd).unwrap();
        assert_eq!(json.get("thinking"), Some(&serde_json::Value::Null));
        assert_eq!(json["context_min"], 3);
        assert_eq!(json["previous_entry"], true);
    }

    #[test]
    fn parses_known_and_unknown() {
        let e = Event::parse(r#"{"t":1.5,"type":"gate","text":"hej","p":0.8,"directed":true,"signals":{"phone":0.1},"ms":340}"#).unwrap();
        assert!(matches!(e.kind, EventKind::Gate { directed: true, .. }));
        assert_eq!(e.t, 1.5);
        let e = Event::parse(r#"{"t":2,"type":"brain_start","replay":true}"#).unwrap();
        assert_eq!(e.kind, EventKind::BrainStart);
        assert!(e.replay);
        let e = Event::parse(r#"{"t":2,"type":"cos_z_przyszlosci","x":1}"#).unwrap();
        assert_eq!(e.kind, EventKind::Unknown);
        assert!(Event::parse("[1,2]").is_err());
        let e = Event::parse(r#"{"t":3,"type":"devices","devices":[{"index":4,"name":"Mikrofon (NVIDIA Broadcast)","default":false}],"current":4,"switchable":true}"#).unwrap();
        assert!(matches!(e.kind, EventKind::Devices { current: Some(4), .. }));
        let e = Event::parse(r#"{"t":4,"type":"reminders","items":[{"id":"ab12","text":"leki","due":1800000000.0,"repeat":"daily","kind":"przypomnienie","created":1.0,"label":"09:00, codziennie: leki"}]}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::Reminders { items } if items.len() == 1 && items[0].repeat == "daily"));
        let e = Event::parse(r#"{"t":5,"type":"mcp","servers":[{"name":"pc","builtin":true,"enabled":true,"status":"connected","description":"x","tools":17}],"brain":"claude"}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::Mcp { servers, .. } if servers[0].tools == 17));
        let e = Event::parse(r#"{"t":7,"type":"hue_state","paired":true,"ip":"10.0.0.2","lights":7,"rooms":["Salon"],"state":"paired"}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::HueState(h) if h.lights == 7 && h.paired));
        let e = Event::parse(r#"{"t":7,"type":"asr_models","models":[{"id":"cohere-transcribe-2","name":"Cohere","size_gb":4.3,"vram_gb":4.5,"installed":true,"active":true,"vram_short":2.4}],"active":"cohere-transcribe-2","busy":{"id":"x","stage":"model","frac":0.5,"done_gb":1.0,"total_gb":2.0},"switching":null,"clean":true,"warming":[3,7]}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::AsrModels(a) if a.models[0].installed && a.models[0].vram_short == Some(2.4) && a.busy.as_ref().is_some_and(|b| b.frac == 0.5) && a.clean && a.warming == Some([3, 7])));
        assert_eq!(serde_json::to_string(&Command::AsrUse { id: "x".into() }).unwrap(), r#"{"cmd":"asr_use","id":"x"}"#);
        let e = Event::parse(r#"{"t":6,"type":"timer_ring","what":"makaron","id":"x1","kind":"minutnik","late_s":0}"#).unwrap();
        assert!(matches!(e.kind, EventKind::TimerRing { .. }));
        let e = Event::parse(r#"{"t":7,"type":"latency","text":"zgaś światło","total_s":14.6,"silent":false,"stages":[{"name":"bramka","s":4.17,"slow":true,"note":"zimna"},{"name":"whisper","s":0.57}]}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::Latency { stages, total_s, .. } if stages.len() == 2 && stages[0].slow && !stages[1].slow && (*total_s - 14.6).abs() < 1e-3));
        let e = Event::parse(r#"{"t":9,"type":"fast_config","enabled":true}"#).unwrap();
        assert!(matches!(e.kind, EventKind::FastConfig { enabled: true }));
        assert_eq!(serde_json::to_string(&Command::SetFast { enabled: false }).unwrap(), r#"{"cmd":"set_fast","enabled":false}"#);
        let e = Event::parse(r#"{"t":9,"type":"overlay_config","enabled":false}"#).unwrap();
        assert!(matches!(e.kind, EventKind::OverlayConfig { enabled: false }));
        let e = Event::parse(r#"{"t":9,"type":"perm_request","id":"ab12","tool":"Bash","title":"Uruchomić polecenie?","detail":"du -sh ~","note":"rozmiar","always":"polecenie „du …”","timeout_s":60}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::PermRequest { id, always: Some(_), .. } if id == "ab12"));
        let e = Event::parse(r#"{"t":9,"type":"perm_done","id":"ab12","decision":"allow","via":"głosem"}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::PermDone { decision, .. } if decision == "allow"));
        assert_eq!(serde_json::to_string(&Command::PermAnswer { id: "ab12".into(), decision: "deny".into() }).unwrap(), r#"{"cmd":"perm_answer","id":"ab12","decision":"deny"}"#);
        let e = Event::parse(r#"{"t":9,"type":"operator_config","separate":true,"brain":"claude","model":"opus"}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::OperatorConfig { separate: true, model, .. } if model == "opus"));
        assert_eq!(serde_json::to_string(&Command::SetOperator { separate: Some(false), model: None }).unwrap(), r#"{"cmd":"set_operator","separate":false,"model":null}"#);
        let e = Event::parse(r#"{"t":9,"type":"voice_replies_config","enabled":false}"#).unwrap();
        assert!(matches!(e.kind, EventKind::VoiceRepliesConfig { enabled: false }));
        assert_eq!(serde_json::to_string(&Command::SetVoiceReplies { enabled: true }).unwrap(), r#"{"cmd":"set_voice_replies","enabled":true}"#);
        let e = Event::parse(r#"{"t":9,"type":"operator_start","task":"bilet","brain":"claude","model":"opus"}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::OperatorStart { task } if task == "bilet"));
        let e = Event::parse(r#"{"t":9,"type":"operator_end","task":"bilet","secs":3.2,"interrupted":false}"#).unwrap();
        assert_eq!(e.kind, EventKind::OperatorEnd);
        let e = Event::parse(r#"{"t":9,"type":"profile","about":"Kraków","style":"na ty","tone":"warm"}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::Profile(p) if p.about == "Kraków" && p.tone == "warm" && p.length.is_empty()));
        let c = Command::SetProfile(Profile { tone: "blunt".into(), ..Default::default() });
        let j = serde_json::to_string(&c).unwrap();
        assert!(j.starts_with(r#"{"cmd":"set_profile","name":"","about":"","#) && j.contains(r#""tone":"blunt""#));
        let c = Command::SetSituation { text: "x".into(), minutes: 30.0, actions: vec![SituationAction { phrases: vec!["dalej".into()], keys: "right".into() }] };
        assert_eq!(serde_json::to_string(&c).unwrap(), r#"{"cmd":"set_situation","text":"x","minutes":30.0,"actions":[{"phrases":["dalej"],"keys":"right"}]}"#);
        assert_eq!(serde_json::to_string(&Command::SetOverlay { enabled: true }).unwrap(), r#"{"cmd":"set_overlay","enabled":true}"#);
        let e = Event::parse(r#"{"t":9,"type":"situation","text":"prezentacja","until":1800000000.0,"actions":[{"phrases":["dalej","następny slajd"],"keys":"right"}]}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::Situation { actions, .. } if actions[0].keys == "right" && actions[0].phrases.len() == 2));
        assert_eq!(serde_json::to_string(&Command::ClearSituation).unwrap(), r#"{"cmd":"clear_situation"}"#);
        let e = Event::parse(r#"{"t":8,"type":"warm","what":"bramka","ms":412}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::Warm { what, ms: Some(_), .. } if what == "bramka"));
    }

    #[test]
    fn phonon_token_is_sent_only_on_the_wire() {
        let token = "hf_testToken";
        let cmd = Command::SetTtsEngine { engine: "phonon".into(), token: Some(HuggingFaceToken(token.into())) };
        assert_eq!(serde_json::to_value(&cmd).unwrap()["token"], token);
        assert!(!format!("{cmd:?}").contains(token));
        let offline = Command::SetTtsEngine { engine: "phonon".into(), token: None };
        assert!(serde_json::to_value(offline).unwrap().get("token").is_none());
    }

    #[test]
    fn commands_serialize() {
        assert_eq!(serde_json::to_string(&Command::SetDevice { index: Some(4) }).unwrap(), r#"{"cmd":"set_device","index":4}"#);
        assert_eq!(serde_json::to_string(&Command::SetDevice { index: None }).unwrap(), r#"{"cmd":"set_device","index":null}"#);
        assert_eq!(serde_json::to_string(&Command::ListDevices).unwrap(), r#"{"cmd":"list_devices"}"#);
        assert_eq!(
            serde_json::to_string(&Command::AddReminder { text: "leki".into(), at: "09:00".into(), repeat: "daily".into() }).unwrap(),
            r#"{"cmd":"add_reminder","text":"leki","at":"09:00","repeat":"daily"}"#
        );
        assert_eq!(
            serde_json::to_string(&Command::SetMcp { name: "github".into(), enabled: false }).unwrap(),
            r#"{"cmd":"set_mcp","name":"github","enabled":false}"#
        );
    }
}
