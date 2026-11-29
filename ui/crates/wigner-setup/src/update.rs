//! Aktualizacja: `wigner-setup --update`. Instalacja to klon repo z GitHuba, więc aktualizacja to
//! `git pull` + przebudowanie tylko tego, co się zmieniło (zależności Pythona, widget), a potem
//! restart stosu, jeśli chodził. Odpala ją widget (co 6 h sprawdza, czy na mainie jest coś nowego).
//!
//! Exe instalatora leży w ui/target/release, a `cargo build` musi go nadpisać — dlatego najpierw
//! kopiujemy się do %TEMP% i dalej działa kopia.
//!
//! Bezpieczniki: nic nie robimy, gdy w repo są lokalne zmiany albo HEAD nie jest przodkiem
//! origin/main (ktoś tu programuje). Log: data/update.log, wynik: data/update.json.

use std::io::Write as _;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::steps::{self, hidden};

const BUS: &str = "127.0.0.1:47800";
const TTS: &str = "127.0.0.1:47801";

pub fn run(root_arg: Option<PathBuf>, force: bool) -> Result<String, String> {
    let root = root_arg.or_else(steps::find_root).ok_or("nie znalazłem katalogu Wignera")?;
    if let Some(r) = relocate(&root) {
        return r;
    }
    let mut log = Log::open(&root);
    log.say(&format!("=== aktualizacja {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
    let r = update(&root, force, &mut log);
    match &r {
        Ok(s) => log.say(s),
        Err(e) => log.say(&format!("BŁĄD: {e}")),
    }
    let _ = std::fs::write(
        root.join("data/update.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "time": chrono::Local::now().to_rfc3339(),
            "ok": r.is_ok(),
            "message": match &r { Ok(s) | Err(s) => s },
            "head": git(&root, &["rev-parse", "--short", "HEAD"]).unwrap_or_default(),
        }))
        .unwrap_or_default(),
    );
    r
}

/// Kopia exe do %TEMP% i przekazanie jej pałeczki — inaczej cargo nie nadpisze wigner-setup.exe.
fn relocate(root: &Path) -> Option<Result<String, String>> {
    let exe = std::env::current_exe().ok()?;
    if !exe.starts_with(root.join("ui")) {
        return None;
    }
    let dir = std::env::temp_dir().join("wigner-update");
    let _ = std::fs::create_dir_all(&dir);
    let copy = dir.join("wigner-setup.exe");
    if let Err(e) = std::fs::copy(&exe, &copy) {
        return Some(Err(format!("nie skopiowałem instalatora do {}: {e}", dir.display())));
    }
    let mut args = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--root" {
            it.next();
        } else {
            args.push(a);
        }
    }
    args.extend(["--root".into(), root.display().to_string()]);
    Some(hidden(Command::new(&copy).args(&args)).current_dir(&dir).spawn().map(|_| "aktualizacja przekazana kopii w %TEMP%".into()).map_err(|e| e.to_string()))
}

fn update(root: &Path, force: bool, log: &mut Log) -> Result<String, String> {
    if !root.join(".git").exists() {
        return Err("to nie jest klon z gita — zaktualizuj instalatorem".into());
    }
    git(root, &["fetch", "--quiet", "origin", "main"])?;
    let dirty = git(root, &["status", "--porcelain", "--untracked-files=no"])?;
    if !dirty.is_empty() {
        return Err(format!("lokalne zmiany w repo, nie ruszam:\n{dirty}"));
    }
    let head = git(root, &["rev-parse", "HEAD"])?;
    let remote = git(root, &["rev-parse", "origin/main"])?;
    if head == remote {
        return Ok("już aktualna".into());
    }
    if git(root, &["merge-base", "--is-ancestor", "HEAD", "origin/main"]).is_err() {
        return Err("lokalna gałąź rozjechała się z origin/main — nie ruszam".into());
    }
    let changed = git(root, &["diff", "--name-only", "HEAD", "origin/main"])?;
    let changed: Vec<&str> = changed.lines().collect();
    let py_deps = changed.iter().any(|f| *f == "requirements.txt");
    let ui = changed.iter().any(|f| f.starts_with("ui/"));
    log.say(&format!("{} → {} ({} plików; python: {py_deps}, ui: {ui})", &head[..7], &remote[..7], changed.len()));

    // co chodziło — tylko to wstanie z powrotem
    let assistant = TcpStream::connect_timeout(&BUS.parse().unwrap(), Duration::from_millis(400)).is_ok();
    let tts = TcpStream::connect_timeout(&TTS.parse().unwrap(), Duration::from_millis(400)).is_ok();
    let widget = running("wigner-widget.exe");
    if (assistant || widget) && !force && busy(root) {
        return Err("asystent właśnie rozmawia — spróbuję później".into());
    }
    log.say(&format!("chodziło: asystent {assistant}, widget {widget}, głos {tts}"));
    stop(assistant, log);

    let r = (|| {
        git(root, &["merge", "--ff-only", "--quiet", "origin/main"])?;
        if py_deps || ui {
            steps::refresh(root, py_deps, ui)?;
        }
        Ok::<_, String>(())
    })();
    if assistant || widget {
        // wstajemy także po błędzie — stary widget i tak jest, lepiej działać niż milczeć
        if let Err(e) = steps::launch(root, tts, false) {
            log.say(&format!("nie wystartowałem z powrotem: {e}"));
        }
    }
    r.map(|_| format!("zaktualizowano {} → {}", &head[..7], &remote[..7]))
}

/// „Zakończ” jak z traya: asystent zamyka swoje procesy i serwery, widget zamykamy sami.
/// Świeżo odpalony asystent przez kilkanaście sekund ładuje modele i jeszcze nie przyjmuje
/// komend — dlatego ponawiamy, a jak po 45 s dalej żyje, ubijamy go po PID-zie z powitania.
fn stop(assistant: bool, log: &mut Log) {
    for exe in ["wigner-widget.exe", "wigner-debug.exe"] {
        let _ = hidden(Command::new("taskkill").args(["/IM", exe, "/F"])).output();
    }
    if !assistant {
        return;
    }
    let t = Instant::now();
    let mut pid = None;
    while t.elapsed() < Duration::from_secs(45) {
        match ask_shutdown() {
            Shutdown::Gone => break,
            Shutdown::Alive(p) => pid = p.or(pid),
        }
    }
    if bus_up() {
        match pid {
            Some(p) => {
                log.say(&format!("asystent nie zamknął się sam — ubijam PID {p}"));
                let _ = hidden(Command::new("taskkill").args(["/PID", &p.to_string(), "/T", "/F"])).output();
            }
            None => log.say("asystent nie zamknął się sam, a nie znam jego PID-u"),
        }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) && bus_up() {
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    std::thread::sleep(Duration::from_secs(1));
}

enum Shutdown {
    Gone,
    /// Dalej żyje (może jeszcze się ładuje); PID z powitania, jeśli doszło.
    Alive(Option<u32>),
}

/// Jedna próba: odbierz powitanie (dopiero po nim asystent czyta komendy od klienta —
/// rozłączenie wcześniej = komenda przepada), wyślij shutdown, poczekaj do 5 s, aż zamknie połączenie.
fn ask_shutdown() -> Shutdown {
    use std::io::Read as _;
    let Ok(mut s) = TcpStream::connect_timeout(&BUS.parse().unwrap(), Duration::from_secs(1)) else { return Shutdown::Gone };
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let mut buf = [0u8; 8192];
    let mut got = Vec::new();
    while !got.contains(&b'\n') {
        match s.read(&mut buf) {
            Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
            _ => break,
        }
    }
    let hello = got.split(|&b| b == b'\n').next().unwrap_or_default();
    let pid = serde_json::from_slice::<serde_json::Value>(hello).ok().and_then(|v| v.get("pid")?.as_u64()).map(|p| p as u32);
    let _ = s.write_all(b"{\"cmd\":\"shutdown\"}\n");
    let t = Instant::now();
    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
    while t.elapsed() < Duration::from_secs(5) {
        match s.read(&mut buf) {
            Ok(0) => return Shutdown::Gone,
            Err(e) if !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Shutdown::Gone,
            _ => {}
        }
    }
    Shutdown::Alive(pid)
}

fn bus_up() -> bool {
    TcpStream::connect_timeout(&BUS.parse().unwrap(), Duration::from_millis(300)).is_ok()
}

/// Ktoś przed chwilą mówił (bramka/transkrypcja zapisane w ostatnich 2 min).
fn busy(root: &Path) -> bool {
    ["data/gate_log.jsonl", "data/transcript_full.txt"].iter().any(|f| {
        std::fs::metadata(root.join(f))
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(120))
    })
}

fn running(image: &str) -> bool {
    hidden(Command::new("tasklist").args(["/FI", &format!("IMAGENAME eq {image}"), "/NH"]))
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&image.to_lowercase()))
        .unwrap_or(false)
}

pub fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let git = steps::which("git").ok_or("brak gita")?;
    let o = hidden(Command::new(git).arg("-C").arg(root).args(args)).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_owned())
    } else {
        Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim()))
    }
}

struct Log(Option<std::fs::File>);

impl Log {
    fn open(root: &Path) -> Self {
        let _ = std::fs::create_dir_all(root.join("data"));
        Self(std::fs::OpenOptions::new().create(true).append(true).open(root.join("data/update.log")).ok())
    }

    fn say(&mut self, s: &str) {
        println!("{s}");
        if let Some(f) = &mut self.0 {
            let _ = writeln!(f, "{s}");
        }
    }
}
