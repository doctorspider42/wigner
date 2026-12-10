//! Prawdziwa robota instalatora: wykrywanie, co już jest, i kroki instalacji w wątku w tle.
//!
//! Każdy moduł najpierw sprawdza, czy już stoi — wtedy od razu 100% (instalator jest
//! idempotentny, można go puścić drugi raz „na naprawę”). Postęp pobierania liczymy
//! z przyrostu rozmiaru katalogu docelowego, więc działa z każdym narzędziem (uv, hf, ollama).

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const REPO_URL: &str = "https://github.com/doctorspider42/wigner";
const BASAL_REPO: &str = "Remek/basal-2.0-4.5B-GGUF";
const BASAL_DIR: &str = "models/basal-2.0-4.5B-GGUF";
const BASAL_GGUF: &str = "basal-2.0-4.5B-Q5_K_M.gguf";
const BASAL_OLLAMA: &str = "basal-2.0-4.5b:q5_k_m";
const BASAL_FILES: &[&str] = &[
    "basal-2.0-4.5B-Q5_K_M.gguf", "Modelfile.Q5_K_M", "CALIBRATION.json", "CALIBRATION.ollama.json", "basal.json",
    "chat_template.jinja", "generation_config.json", "tokenizer.json", "tokenizer_config.json",
];

#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    Core,
    Ear,
    Gate,
    Voice,
    Cloud,
}

impl Module {
    pub const ALL: [Module; 5] = [Module::Core, Module::Ear, Module::Gate, Module::Voice, Module::Cloud];

    pub fn name(self) -> &'static str {
        match self {
            Module::Core => "Rdzeń",
            Module::Ear => "Słuch",
            Module::Gate => "Bramka",
            Module::Voice => "Głos",
            Module::Cloud => "Chmura",
        }
    }

    /// Co mówi Wigner, gdy ten moduł się instaluje.
    pub fn line(self) -> &'static str {
        match self {
            Module::Core => "Zbieram się w sobie",
            Module::Ear => "Uczę się słuchać",
            Module::Gate => "Uczę się, kiedy mówisz do mnie",
            Module::Voice => "Szukam swojego głosu",
            Module::Cloud => "Wybieram miejsce na pulpicie",
        }
    }

    /// Ile mniej więcej waży (GB) — z pomiarów działającej instalacji.
    pub fn gb(self) -> f32 {
        match self {
            Module::Core => 2.8,
            Module::Ear => 1.6,
            Module::Gate => 3.2,
            Module::Voice => 5.7,
            Module::Cloud => 0.05,
        }
    }
}

/// Co wykryliśmy na komputerze.
#[derive(Clone, Debug, Default)]
pub struct Detected {
    pub gpu: Option<String>,
    pub present: Vec<Module>,
    pub claude: bool,
    pub codex: bool,
    pub name: Option<String>,
    pub brain: Option<String>,
}

impl Detected {
    pub fn has(&self, m: Module) -> bool {
        self.present.contains(&m)
    }
}

/// Wybory z ekranów instalatora.
#[derive(Clone, Debug)]
pub struct Choices {
    pub root: PathBuf,
    pub name: String,
    pub voice: bool,
    pub brain: String,
    pub mic: Option<String>,
    /// Modele mowy do pobrania (id z asr_models.json) i ten, którego używać.
    pub asr: Vec<String>,
    pub asr_active: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowState {
    Waiting,
    Active,
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub module: Module,
    pub frac: f32,
    pub state: RowState,
    pub weight: f32,
}

#[derive(Default)]
pub struct Progress {
    pub rows: Vec<Row>,
    pub finished: bool,
    pub error: Option<String>,
    pub log: Option<PathBuf>,
}

impl Progress {
    /// 0..1 ważone rozmiarem modułów.
    pub fn overall(&self) -> f32 {
        let total: f32 = self.rows.iter().map(|r| r.weight).sum();
        if total <= 0.0 {
            return if self.finished { 1.0 } else { 0.0 };
        }
        self.rows.iter().map(|r| r.weight * if r.state == RowState::Done { 1.0 } else { r.frac }).sum::<f32>() / total
    }
}

pub struct Job {
    pub progress: Arc<Mutex<Progress>>,
    pub cancel: Arc<AtomicBool>,
    child: Arc<AtomicU32>,
}

impl Job {
    /// Na zrzuty ekranu (`--screen 3 --progress 0.6`): udawany postęp, bez żadnej roboty.
    pub fn demo(p: f32) -> Job {
        let total: f32 = Module::ALL.iter().map(|m| m.gb()).sum();
        let mut left = p.clamp(0.0, 1.0) * total;
        let rows = Module::ALL
            .iter()
            .map(|&m| {
                let f = (left / m.gb()).clamp(0.0, 1.0);
                left -= m.gb() * f;
                let state = if f >= 1.0 { RowState::Done } else if f > 0.0 || left <= 0.0 && p > 0.0 { RowState::Active } else { RowState::Waiting };
                Row { module: m, frac: f, state, weight: m.gb() }
            })
            .collect::<Vec<_>>();
        // tylko pierwszy niedokończony jest aktywny
        let mut rows = rows;
        let mut seen = false;
        for r in &mut rows {
            if r.state == RowState::Active {
                if seen {
                    r.state = RowState::Waiting;
                }
                seen = true;
            }
        }
        let progress = Progress { rows, finished: p >= 1.0, ..Default::default() };
        Job { progress: Arc::new(Mutex::new(progress)), cancel: Arc::new(AtomicBool::new(false)), child: Arc::new(AtomicU32::new(0)) }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let pid = self.child.load(Ordering::SeqCst);
        if pid != 0 {
            // całe drzewo (uv/pip/hf odpalają swoje podprocesy)
            let _ = hidden(Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"])).status();
        }
    }
}

// ------------------------------------------------------------------------------------ wykrywanie

/// Repo Wignera: idziemy w górę od exe (ui/target/release → repo), aż znajdziemy assistant.py.
pub fn find_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).find(|d| d.join("assistant.py").is_file() && d.join("start.ps1").is_file()).map(Path::to_path_buf)
}

pub fn default_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\")).join("Wigner")
}

pub fn detect(root: &Path) -> Detected {
    let mut d = Detected::default();
    d.gpu = gpu_name();
    d.claude = which("claude").is_some();
    d.codex = which("codex").is_some();
    if let Ok(s) = std::fs::read_to_string(root.join("data/settings.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
            d.name = v.get("name").and_then(|x| x.as_str()).map(str::to_owned);
            d.brain = v.get("brain").and_then(|x| x.as_str()).map(str::to_owned);
        }
    }
    // równolegle — importy torcha/whispera w Pythonie trwają po kilka sekund
    let checks: Vec<_> = Module::ALL
        .into_iter()
        .map(|m| {
            let root = root.to_path_buf();
            std::thread::spawn(move || (m, is_present(&root, m)))
        })
        .collect();
    for h in checks {
        if let Ok((m, true)) = h.join() {
            d.present.push(m);
        }
    }
    d
}

fn py(root: &Path) -> PathBuf {
    root.join(".venv/Scripts/python.exe")
}

fn py_tts(root: &Path) -> PathBuf {
    root.join(".venv-tts/Scripts/python.exe")
}

fn py_ok(python: &Path, code: &str) -> bool {
    python.is_file() && hidden(Command::new(python).args(["-c", code])).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

pub fn is_present(root: &Path, m: Module) -> bool {
    match m {
        Module::Core => root.join(".venv/Scripts/basal-serve.exe").is_file() && py_ok(&py(root), "import faster_whisper, silero_vad, sounddevice, httpx"),
        Module::Ear => asr_rows(root).iter().any(|r| r.installed),
        // wagi siedzą w Ollamie; w katalogu wystarczą tokenizer, szablon i kalibracja (GGUF idzie do kosza po `ollama create`)
        Module::Gate => basal_meta_ok(&root.join(BASAL_DIR)) && ollama_has(BASAL_OLLAMA),
        Module::Voice => {
            dir_size(&root.join("models/supertonic3")) > 100_000_000 && py_ok(&py_tts(root), "import supertonic, torch")
        }
        Module::Cloud => root.join("ui/target/release/wigner-widget.exe").is_file(),
    }
}

/// Pliki basala potrzebne w trybie Ollamy (bez wag — te są w Ollamie).
fn basal_meta_ok(dir: &Path) -> bool {
    BASAL_FILES.iter().filter(|f| **f != BASAL_GGUF).all(|f| dir.join(f).is_file())
}

fn ollama_exe() -> Option<PathBuf> {
    which("ollama").or_else(|| {
        let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs/Ollama/ollama.exe");
        p.is_file().then_some(p)
    })
}

fn ollama_has(model: &str) -> bool {
    let Some(o) = ollama_exe() else { return false };
    hidden(Command::new(o).arg("list"))
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).lines().any(|l| l.split_whitespace().next() == Some(model)))
}

fn gpu_name() -> Option<String> {
    let out = hidden(Command::new("nvidia-smi").args(["--query-gpu=name", "--format=csv,noheader"])).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_owned();
    // „NVIDIA GeForce RTX 2070” → „RTX 2070”
    let short = s.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ").to_owned();
    (!short.is_empty()).then_some(short)
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for ext in ["exe", "cmd", "bat", ""] {
            let p = if ext.is_empty() { dir.join(name) } else { dir.join(format!("{name}.{ext}")) };
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

// ------------------------------------------------------------------------------------ modele mowy

/// Modele z asr_models.json i co z nich już jest na dysku (wagi w cache HF, silnik w swoim venvie).
pub fn asr_rows(root: &Path) -> Vec<crate::asr_picker::Row> {
    let man: serde_json::Value = std::fs::read_to_string(root.join("asr_models.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({"models": [{"id": "whisper-large-v3-turbo", "name": "Whisper large-v3-turbo", "engine": "faster-whisper",
            "repo": "mobiuslabsgmbh/faster-whisper-large-v3-turbo", "weights": "model.bin", "size_gb": 1.6, "vram_gb": 1.0}]}));
    let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
    let f = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let engines = man.get("engines").cloned().unwrap_or_default();
    man.get("models").and_then(|m| m.as_array()).cloned().unwrap_or_default().iter().map(|m| {
        let engine = s(m, "engine");
        let eng = engines.get(&engine).cloned().unwrap_or_default();
        let venv = s(&eng, "venv");
        let engine_ok = engine == "faster-whisper" || venv.is_empty() || root.join(&venv).join("wigner-engine.json").is_file();
        let snaps = hf_hub().join(format!("models--{}", s(m, "repo").replace('/', "--"))).join("snapshots");
        let weights = s(m, "weights");
        let have = std::fs::read_dir(&snaps).map(|rd| rd.flatten().any(|e| e.path().join(&weights).is_file())).unwrap_or(false);
        crate::asr_picker::Row {
            id: s(m, "id"),
            name: s(m, "name"),
            size_gb: f(m, "size_gb"),
            vram_gb: f(m, "vram_gb"),
            note: s(m, "note"),
            engine,
            engine_gb: if engine_ok { 0.0 } else { f(&eng, "size_gb") },
            recommended: m.get("recommended").and_then(|x| x.as_bool()).unwrap_or(false),
            installed: have && engine_ok,
            active: false,
            progress: None,
            vram_short: None,   // instalator ostrzega o VRAM osobnym chipem (Wigner jeszcze nie zajmuje karty)
        }
    }).collect()
}

/// Domyślny model mowy: z settings.json, a na świeżo — polecany, jeśli jest GPU (inaczej domyślny z manifestu).
pub fn asr_default(root: &Path, gpu: bool) -> String {
    let st: Option<serde_json::Value> = std::fs::read_to_string(root.join("data/settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok());
    if let Some(id) = st.as_ref().and_then(|v| v.get("asr_model")).and_then(|x| x.as_str()) {
        return id.to_owned();
    }
    let man: Option<serde_json::Value> = std::fs::read_to_string(root.join("asr_models.json")).ok().and_then(|s| serde_json::from_str(&s).ok());
    let rec = man.as_ref().and_then(|m| m.get("models")?.as_array()?.iter().find(|x| x.get("recommended").and_then(|r| r.as_bool()) == Some(true))?.get("id")?.as_str().map(str::to_owned));
    let def = man.as_ref().and_then(|m| m.get("default")?.as_str().map(str::to_owned)).unwrap_or_else(|| "whisper-large-v3-turbo".into());
    // istniejąca instalacja bez wyboru = słuchała domyślnym (Whisperem) — nie podmieniamy jej po cichu
    if gpu && st.is_none() { rec.unwrap_or(def) } else { def }
}

/// Ile GB pobiorą zaznaczone modele (silnik liczony raz).
pub fn asr_gb(rows: &[crate::asr_picker::Row], get: &[String]) -> f32 {
    let mut engines: Vec<&str> = Vec::new();
    rows.iter().filter(|r| get.contains(&r.id) && !r.installed).map(|r| {
        let e = if r.engine_gb > 0.0 && !engines.contains(&r.engine.as_str()) {
            engines.push(&r.engine);
            r.engine_gb
        } else {
            0.0
        };
        r.size_gb + e
    }).sum()
}

fn hf_hub() -> PathBuf {
    match std::env::var_os("HF_HOME") {
        Some(h) => PathBuf::from(h).join("hub"),
        None => PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".cache/huggingface/hub"),
    }
}

pub fn hidden(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(NO_WINDOW);
    }
    c
}

// ------------------------------------------------------------------------------------ instalacja

pub fn start(c: Choices, det: &Detected) -> Job {
    let mut rows = Vec::new();
    for m in Module::ALL {
        // widget (tray, ustawienia) instalujemy zawsze; „chmura” wyłączona = tylko niewidoczna na pulpicie
        if m == Module::Voice && !c.voice {
            continue;
        }
        // słuch: gotowe dopiero, gdy są wszystkie zaznaczone modele
        let ear_gb = if m == Module::Ear { asr_gb(&asr_rows(&c.root), &c.asr) } else { 0.0 };
        let done = if m == Module::Ear { ear_gb <= 0.0 } else { det.has(m) };
        let weight = if m == Module::Ear { ear_gb } else { m.gb() };
        rows.push(Row { module: m, frac: if done { 1.0 } else { 0.0 }, state: if done { RowState::Done } else { RowState::Waiting }, weight: if done { 0.0 } else { weight } });
    }
    let progress = Arc::new(Mutex::new(Progress { rows, ..Default::default() }));
    let job = Job { progress: progress.clone(), cancel: Arc::new(AtomicBool::new(false)), child: Arc::new(AtomicU32::new(0)) };
    let (cancel, child) = (job.cancel.clone(), job.child.clone());
    std::thread::spawn(move || {
        let mut w = Worker { c, progress, cancel, child, log: None };
        let r = w.run();
        let mut p = w.progress.lock().unwrap();
        match r {
            Ok(()) => p.finished = true,
            Err(e) => {
                if let Some(row) = p.rows.iter_mut().find(|r| r.state == RowState::Active) {
                    row.state = RowState::Failed(e.clone());
                }
                p.error = Some(e);
            }
        }
    });
    job
}

struct Worker {
    c: Choices,
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    child: Arc<AtomicU32>,
    log: Option<std::fs::File>,
}

type R = Result<(), String>;

impl Worker {
    fn run(&mut self) -> R {
        let root = self.c.root.clone();
        if !root.join("assistant.py").is_file() {
            self.clone_repo(&root)?;
        }
        let _ = std::fs::create_dir_all(root.join("data"));
        let log = root.join("data/setup.log");
        self.log = std::fs::OpenOptions::new().create(true).append(true).open(&log).ok();
        self.progress.lock().unwrap().log = Some(log);
        self.say(&format!("=== instalacja {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
        let todo: Vec<Module> = self.progress.lock().unwrap().rows.iter().filter(|r| r.state != RowState::Done).map(|r| r.module).collect();
        for m in todo {
            if self.cancel.load(Ordering::SeqCst) {
                return Err("przerwane".into());
            }
            self.set(m, RowState::Active, 0.0);
            match m {
                Module::Core => self.core(&root)?,
                Module::Ear => self.ear(&root)?,
                Module::Gate => self.gate(&root)?,
                Module::Voice => self.voice(&root)?,
                Module::Cloud => self.cloud(&root)?,
            }
            self.set(m, RowState::Done, 1.0);
        }
        self.configure(&root)
    }

    fn set(&self, m: Module, s: RowState, frac: f32) {
        let mut p = self.progress.lock().unwrap();
        if let Some(r) = p.rows.iter_mut().find(|r| r.module == m) {
            r.state = s;
            r.frac = frac;
        }
    }

    fn frac(&self, m: Module, f: f32) {
        let mut p = self.progress.lock().unwrap();
        if let Some(r) = p.rows.iter_mut().find(|r| r.module == m) {
            r.frac = r.frac.max(f.clamp(0.0, 0.99));
        }
    }

    fn say(&mut self, s: &str) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{s}");
        }
    }

    /// Odpala polecenie bez okna, log do data/setup.log; w trakcie co 0,5 s `tick` (np. pomiar katalogu).
    fn run_cmd(&mut self, what: &str, cmd: &mut Command, mut tick: impl FnMut(&Self)) -> R {
        self.say(&format!("> {what}: {cmd:?}"));
        let mut ch = hidden(cmd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{what}: {e}"))?;
        self.child.store(ch.id(), Ordering::SeqCst);
        let tail = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut readers = Vec::new();
        for s in [ch.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), ch.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
            let tail = tail.clone();
            readers.push(std::thread::spawn(move || {
                for line in BufReader::new(s).split(b'\n').flatten() {
                    let l = String::from_utf8_lossy(&line).trim_end().to_owned();
                    if !l.is_empty() {
                        let mut t = tail.lock().unwrap();
                        t.push(l);
                        let n = t.len();
                        if n > 400 {
                            t.drain(..n - 200);
                        }
                    }
                }
            }));
        }
        let status = loop {
            if self.cancel.load(Ordering::SeqCst) {
                let _ = ch.kill();
            }
            match ch.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {
                    tick(self);
                    std::thread::sleep(Duration::from_millis(500));
                }
                Err(e) => return Err(format!("{what}: {e}")),
            }
        };
        self.child.store(0, Ordering::SeqCst);
        for r in readers {
            let _ = r.join();
        }
        let lines = std::mem::take(&mut *tail.lock().unwrap());
        for l in &lines {
            self.say(l);
        }
        if self.cancel.load(Ordering::SeqCst) {
            return Err("przerwane".into());
        }
        if status.success() {
            Ok(())
        } else {
            let last = lines.iter().rev().find(|l| !l.trim().is_empty()).cloned().unwrap_or_default();
            Err(format!("{what} — {}", last.chars().take(160).collect::<String>()))
        }
    }

    /// Postęp pobierania: przyrost katalogu względem oczekiwanego rozmiaru.
    fn watch(m: Module, dir: PathBuf, expect_gb: f32, lo: f32, hi: f32) -> impl FnMut(&Self) {
        let base = dir_size(&dir);
        let mut last = Instant::now() - Duration::from_secs(5);
        move |w: &Self| {
            if last.elapsed() < Duration::from_millis(900) {
                return;
            }
            last = Instant::now();
            let grown = dir_size(&dir).saturating_sub(base) as f32 / (expect_gb * 1e9);
            w.frac(m, lo + (hi - lo) * grown.min(1.0));
        }
    }

    fn clone_repo(&mut self, root: &Path) -> R {
        let git = which("git").ok_or("brak gita — zainstaluj Git for Windows")?;
        if let Some(parent) = root.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.run_cmd("git clone", Command::new(git).args(["clone", "--depth", "1", REPO_URL]).arg(root), |_| {})
    }

    /// Python 3.12 + uv: `py -3.12`, a uv z PATH albo jako moduł (doinstalowany pipem).
    fn uv(&mut self) -> Result<(PathBuf, Vec<String>), String> {
        if let Some(uv) = which("uv") {
            return Ok((uv, vec![]));
        }
        let out = hidden(Command::new("py").args(["-3.12", "-c", "import sys; print(sys.executable)"])).output().map_err(|_| "brak Pythona 3.12 (py -3.12)".to_string())?;
        if !out.status.success() {
            return Err("brak Pythona 3.12 — zainstaluj go (np. winget install Python.Python.3.12)".into());
        }
        let python = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if !py_ok(&python, "import uv") {
            self.run_cmd("pip install uv", Command::new(&python).args(["-m", "pip", "install", "--user", "uv"]), |_| {})?;
        }
        Ok((python, vec!["-m".into(), "uv".into()]))
    }

    fn core(&mut self, root: &Path) -> R {
        let (uv, pre) = self.uv()?;
        if !py(root).is_file() {
            self.run_cmd("uv venv", Command::new(&uv).args(&pre).args(["venv", ".venv", "--python", "3.12"]).current_dir(root), |_| {})?;
        }
        let tick = Self::watch(Module::Core, root.join(".venv"), Module::Core.gb(), 0.03, 0.99);
        self.run_cmd(
            "pip install -r requirements.txt",
            Command::new(&uv).args(&pre).args(["pip", "install", "--python"]).arg(py(root)).args(["-r", "requirements.txt"]).current_dir(root),
            tick,
        )
    }

    /// Zaznaczone modele mowy przez `asr.py install` — ten sam kod co „Pobierz” w ustawieniach.
    fn ear(&mut self, root: &Path) -> R {
        let rows = asr_rows(root);
        let todo: Vec<_> = rows.iter().filter(|r| self.c.asr.contains(&r.id) && !r.installed).cloned().collect();
        let total = asr_gb(&rows, &self.c.asr).max(0.1);
        let mut done = 0.0;
        for r in todo {
            let left = asr_gb(&asr_rows(root), std::slice::from_ref(&r.id));
            let (lo, hi) = (done / total, (done + left) / total);
            // postęp: przyrost cache HF i venvu silnika
            let dirs = [hf_hub(), root.join(".venv-asr")];
            let base: u64 = dirs.iter().map(|d| dir_size(d)).sum();
            let mut last = Instant::now() - Duration::from_secs(5);
            let tick = move |w: &Self| {
                if last.elapsed() < Duration::from_millis(1500) {
                    return;
                }
                last = Instant::now();
                let grown = dirs.iter().map(|d| dir_size(d)).sum::<u64>().saturating_sub(base) as f32 / (left.max(0.1) * 1e9);
                w.frac(Module::Ear, lo + (hi - lo) * grown.min(1.0));
            };
            self.run_cmd(&r.name, Command::new(py(root)).arg(root.join("asr.py")).args(["install", &r.id]).current_dir(root), tick)?;
            done += left;
        }
        Ok(())
    }

    fn gate(&mut self, root: &Path) -> R {
        let dir = root.join(BASAL_DIR);
        let hf = root.join(".venv/Scripts/hf.exe");
        // Ollama już ma model (np. druga instalacja na tym komputerze) → wystarczą małe pliki, bez 3,4 GB wag
        let have_model = ollama_exe().is_some() && ollama_has(BASAL_OLLAMA);
        let gguf_ok = dir.join(BASAL_GGUF).metadata().is_ok_and(|m| m.len() > 1_000_000_000);
        if !basal_meta_ok(&dir) || (!have_model && !gguf_ok) {
            let files: Vec<&str> = BASAL_FILES.iter().copied().filter(|f| !have_model || *f != BASAL_GGUF).collect();
            let tick = Self::watch(Module::Gate, dir.clone(), if have_model { 0.01 } else { Module::Gate.gb() }, 0.0, 0.9);
            self.run_cmd(
                "basal",
                Command::new(&hf).args(["download", BASAL_REPO]).args(&files).arg("--local-dir").arg(&dir).current_dir(root),
                tick,
            )?;
        }
        self.frac(Module::Gate, 0.9);
        let ollama = match ollama_exe() {
            Some(o) => o,
            None => {
                self.run_cmd(
                    "winget Ollama",
                    Command::new("winget").args(["install", "-e", "--id", "Ollama.Ollama", "--silent", "--accept-package-agreements", "--accept-source-agreements"]),
                    |_| {},
                )?;
                ollama_exe().ok_or("Ollama zainstalowana, ale nie widzę ollama.exe")?
            }
        };
        if hidden(Command::new(&ollama).arg("list")).output().map(|o| !o.status.success()).unwrap_or(true) {
            let _ = hidden(Command::new(&ollama).arg("serve")).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            std::thread::sleep(Duration::from_secs(3));
        }
        if !ollama_has(BASAL_OLLAMA) {
            self.run_cmd("ollama create", Command::new(&ollama).args(["create", BASAL_OLLAMA, "-f", "Modelfile.Q5_K_M"]).current_dir(&dir), |w| w.frac(Module::Gate, 0.95))?;
        }
        // Ollama ma własną kopię wag, basal w trybie Ollamy czyta stąd tylko tokenizer i kalibrację:
        // GGUF to 3,4 GB podwójnie na dysku — do kosza
        if ollama_has(BASAL_OLLAMA) && dir.join(BASAL_GGUF).is_file() {
            match std::fs::remove_file(dir.join(BASAL_GGUF)) {
                Ok(()) => self.say("GGUF usunięty — wagi są w Ollamie"),
                Err(e) => self.say(&format!("nie usunąłem GGUF: {e}")),
            }
        }
        Ok(())
    }

    fn voice(&mut self, root: &Path) -> R {
        let (uv, pre) = self.uv()?;
        if !py_ok(&py_tts(root), "import supertonic, torch") {
            if !py_tts(root).is_file() {
                self.run_cmd("uv venv .venv-tts", Command::new(&uv).args(&pre).args(["venv", ".venv-tts", "--python", "3.12"]).current_dir(root), |_| {})?;
            }
            let pyt = py_tts(root);
            let tick = Self::watch(Module::Voice, root.join(".venv-tts"), 5.3, 0.0, 0.6);
            self.run_cmd(
                "torch cu124",
                Command::new(&uv).args(&pre).args(["pip", "install", "--python"]).arg(&pyt)
                    .args(["torch==2.6.0", "torchaudio==2.6.0", "--index-url", "https://download.pytorch.org/whl/cu124"]).current_dir(root),
                tick,
            )?;
            let tick = Self::watch(Module::Voice, root.join(".venv-tts"), 1.5, 0.6, 0.85);
            self.run_cmd(
                "chatterbox + onnxruntime-gpu",
                Command::new(&uv).args(&pre).args(["pip", "install", "--python"]).arg(&pyt)
                    .args(["chatterbox-tts", "onnxruntime-gpu==1.22.0", "onnx", "onnx-ir"]).current_dir(root),
                tick,
            )?;
            self.run_cmd(
                "supertonic",
                Command::new(&uv).args(&pre).args(["pip", "install", "--python"]).arg(&pyt).args(["--no-deps", "supertonic==1.3.1"]).current_dir(root),
                |_| {},
            )?;
        }
        let models = root.join("models/supertonic3");
        let tick = Self::watch(Module::Voice, models.clone(), 0.38, 0.85, 0.99);
        self.run_cmd(
            "Supertonic 3",
            Command::new(py_tts(root)).args(["-c", "from supertonic import TTS; TTS(model='supertonic-3', auto_download=True)"])
                .env("SUPERTONIC_CACHE_DIR", &models).current_dir(root),
            tick,
        )
    }

    fn cloud(&mut self, root: &Path) -> R {
        self.build(root, &["wigner-widget", "wigner-debug"])
    }

    fn build(&mut self, root: &Path, crates: &[&str]) -> R {
        let cargo = which("cargo").ok_or("brak widgetu i brak Rusta (cargo) do zbudowania go")?;
        let tick = Self::watch(Module::Cloud, root.join("ui/target"), 1.0, 0.0, 0.99);
        let mut c = Command::new(cargo);
        c.args(["build", "--release"]).current_dir(root.join("ui"));
        for k in crates {
            c.args(["-p", k]);
        }
        self.run_cmd("cargo build", &mut c, tick)
    }

    /// Ustawienia asystenta i widgetu + skróty (menu Start, autostart osobno w `finish`).
    fn configure(&mut self, root: &Path) -> R {
        let path = root.join("data/settings.json");
        let mut v: serde_json::Value = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| serde_json::json!({}));
        let o = v.as_object_mut().ok_or("settings.json to nie obiekt")?;
        o.insert("name".into(), self.c.name.trim().into());
        if o.get("brain").and_then(|b| b.as_str()) != Some(self.c.brain.as_str()) {
            o.remove("model"); // model był dla innego mózgu
            o.remove("effort");
        }
        o.insert("brain".into(), self.c.brain.clone().into());
        if !self.c.asr_active.is_empty() {
            o.insert("asr_model".into(), self.c.asr_active.clone().into());
        }
        if let Some(mic) = &self.c.mic {
            o.insert("device_name".into(), mic.clone().into());
            o.remove("device");
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        shortcut(&start_menu().join("Wigner.lnk"), root, self.c.voice).map_err(|e| format!("skrót: {e}"))?;
        self.say("konfiguracja zapisana");
        Ok(())
    }
}

/// Po `git pull`: doinstaluj zależności Pythona i/lub przebuduj UI (razem z instalatorem —
/// aktualizacja działa z kopii w %TEMP%, więc exe nie jest zablokowany). Log do data/update.log.
pub fn refresh(root: &Path, python: bool, ui: bool) -> R {
    let progress = Arc::new(Mutex::new(Progress::default()));
    let log = std::fs::OpenOptions::new().create(true).append(true).open(root.join("data/update.log")).ok();
    let c = Choices { root: root.to_path_buf(), name: String::new(), voice: false, brain: String::new(), mic: None, asr: Vec::new(), asr_active: String::new() };
    let mut w = Worker { c, progress, cancel: Arc::new(AtomicBool::new(false)), child: Arc::new(AtomicU32::new(0)), log };
    if python {
        w.core(root)?;
    }
    if ui {
        w.build(root, &["wigner-widget", "wigner-debug", "wigner-setup"])?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------------ po instalacji

fn start_menu() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft/Windows/Start Menu/Programs")
}

fn startup_dir() -> PathBuf {
    start_menu().join("Startup")
}

fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

/// Skrót .lnk odpalający cały stos ukrytym PowerShellem (`start.ps1 -Widget [-Tts]`).
fn shortcut(lnk: &Path, root: &Path, tts: bool) -> Result<(), String> {
    let args = format!("-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File \"{}\" -Widget{}", root.join("start.ps1").display(), if tts { " -Tts" } else { "" });
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut({}); $s.TargetPath='powershell.exe'; $s.Arguments={}; $s.WorkingDirectory={}; $s.IconLocation={}; $s.Save()",
        ps_quote(lnk),
        format!("'{}'", args.replace('\'', "''")),
        ps_quote(root),
        ps_quote(&root.join("ui/target/release/wigner-widget.exe")),
    );
    let st = hidden(Command::new("powershell").args(["-NoProfile", "-Command", &ps])).status().map_err(|e| e.to_string())?;
    if st.success() { Ok(()) } else { Err("PowerShell nie zapisał skrótu".into()) }
}

/// Sam skrót „Wigner” w menu Start dla tego repo — bez instalowania (np. dev: Alt+Space w PowerToys Run).
/// Głos (`-Tts`), jeśli jest `.venv-tts`. Gdy Wigner już chodzi, ten sam skrót otwiera ustawienia (start.ps1).
pub fn start_menu_shortcut(root: &Path) -> Result<PathBuf, String> {
    let lnk = start_menu().join("Wigner.lnk");
    shortcut(&lnk, root, py_tts(root).is_file())?;
    Ok(lnk)
}

/// Opcje z ostatniego ekranu: autostart, chmura widoczna, na wierzchu gdy mówi.
pub fn finish(root: &Path, autostart: bool, desktop: bool, on_top: bool, tts: bool) -> Result<(), String> {
    let lnk = startup_dir().join("Wigner.lnk");
    if autostart {
        shortcut(&lnk, root, tts)?;
    } else if lnk.exists() {
        let _ = std::fs::remove_file(&lnk);
    }
    let wpath = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Wigner/widget.json");
    let mut v: serde_json::Value = std::fs::read_to_string(&wpath).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| serde_json::json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("visible".into(), desktop.into());
        o.insert("layer".into(), (if on_top { "active" } else { "desktop" }).into());
    }
    let _ = std::fs::create_dir_all(wpath.parent().unwrap_or(Path::new(".")));
    std::fs::write(&wpath, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| e.to_string())
}

/// Odpala Wignera (cały stos) w tle; `prefs` — od razu z otwartymi preferencjami widgetu.
pub fn launch(root: &Path, tts: bool, prefs: bool) -> Result<(), String> {
    if prefs {
        let _ = Command::new(root.join("ui/target/release/wigner-widget.exe")).arg("--prefs").current_dir(root).spawn();
    }
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-File"]).arg(root.join("start.ps1"));
    if !prefs {
        c.arg("-Widget");
    }
    if tts {
        c.arg("-Tts");
    }
    // bez dziedziczenia konsoli/strumieni: aktualizator mógł się podpiąć pod konsolę, która zaraz zniknie
    hidden(&mut c).current_dir(root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Ile GB do pobrania przy tych wyborach.
pub fn download_gb(det: &Detected, voice: bool, asr_gb: f32) -> f32 {
    Module::ALL.iter().filter(|m| **m != Module::Ear && !det.has(**m) && (**m != Module::Voice || voice)).map(|m| m.gb()).sum::<f32>().max(0.0) + asr_gb
}
