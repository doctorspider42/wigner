//! Automatyczne aktualizacje: co 6 h (pierwszy raz 90 s po starcie) `git fetch` i sprawdzenie,
//! czy na origin/main jest coś nowego. Jeśli tak, a asystent od 2 min nic nie robi, odpala
//! `wigner-setup --update`, który robi pull, przebudowuje to, co trzeba, i stawia stos od nowa
//! (razem z tym widgetem). Wszystko w wątku w tle — UI tylko czyta status.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(6 * 3600);
const FIRST: Duration = Duration::from_secs(90);
/// Po nieudanej próbie nie męczymy co klatkę.
const RETRY: Duration = Duration::from_secs(3600);

#[derive(Clone, Default)]
pub struct Status {
    /// Bieżąca wersja: krótki hash + data commita.
    pub version: String,
    /// Ile commitów jesteśmy za origin/main (0 = aktualna).
    pub behind: u32,
    pub checking: bool,
    /// Ostatnie sprawdzenie (unix s).
    pub checked: Option<f64>,
    pub error: Option<String>,
    /// Wynik ostatniej aktualizacji z data/update.json.
    pub last: Option<String>,
    pub updating: bool,
}

pub struct Updater {
    root: Option<PathBuf>,
    pub status: Arc<Mutex<Status>>,
    next_check: Instant,
    last_spawn: Option<Instant>,
}

impl Updater {
    pub fn new() -> Self {
        let root = find_root();
        let mut st = Status::default();
        match &root {
            Some(r) if r.join(".git").exists() => {
                st.version = git(r, &["log", "-1", "--format=%h · %cd", "--date=format:%d.%m.%Y"]).unwrap_or_default();
                st.last = std::fs::read_to_string(r.join("data/update.json"))
                    .ok()
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                    .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_owned));
            }
            _ => st.error = Some("to nie jest klon z gita — aktualizacje wyłączone".into()),
        }
        Self { root, status: Arc::new(Mutex::new(st)), next_check: Instant::now() + FIRST, last_spawn: None }
    }

    fn enabled(&self) -> Option<&Path> {
        self.root.as_deref().filter(|r| r.join(".git").exists())
    }

    /// Co klatkę (tanie): czas na sprawdzenie? jest nowa wersja i spokój? → aktualizuj.
    pub fn poll(&mut self, auto: bool, idle: bool) {
        let Some(root) = self.enabled().map(Path::to_path_buf) else { return };
        if Instant::now() >= self.next_check {
            self.next_check = Instant::now() + EVERY;
            self.check(root.clone());
        }
        let behind = self.status.lock().map(|s| s.behind).unwrap_or(0);
        if auto && idle && behind > 0 && self.last_spawn.is_none_or(|t| t.elapsed() > RETRY) {
            self.spawn_update(false);
        }
    }

    pub fn check_now(&mut self) {
        self.next_check = Instant::now();
    }

    fn check(&self, root: PathBuf) {
        let st = self.status.clone();
        if let Ok(mut s) = st.lock() {
            if s.checking {
                return;
            }
            s.checking = true;
        }
        std::thread::spawn(move || {
            let r = (|| {
                git(&root, &["fetch", "--quiet", "origin", "main"])?;
                // za origin/main tylko wtedy, gdy HEAD jest jego przodkiem (inaczej ktoś tu programuje)
                if git(&root, &["merge-base", "--is-ancestor", "HEAD", "origin/main"]).is_err() {
                    return Ok(0);
                }
                git(&root, &["rev-list", "--count", "HEAD..origin/main"]).map(|n| n.parse().unwrap_or(0))
            })();
            if let Ok(mut s) = st.lock() {
                s.checking = false;
                s.checked = Some(wigner_proto::now_unix());
                match r {
                    Ok(n) => {
                        s.behind = n;
                        s.error = None;
                    }
                    Err(e) => s.error = Some(e),
                }
            }
        });
    }

    /// Odpala instalator w trybie aktualizacji (sam się skopiuje do %TEMP%, zamknie nas i postawi od nowa).
    pub fn spawn_update(&mut self, force: bool) {
        let Some(root) = self.enabled().map(Path::to_path_buf) else { return };
        self.last_spawn = Some(Instant::now());
        let exe = root.join("ui/target/release/wigner-setup.exe");
        let mut c = Command::new(&exe);
        c.arg("--update").arg("--root").arg(&root);
        if force {
            c.arg("--force");
        }
        let r = hidden(&mut c).spawn();
        if let Ok(mut s) = self.status.lock() {
            match r {
                Ok(_) => s.updating = true,
                Err(e) => s.error = Some(format!("nie odpaliłem {}: {e}", exe.display())),
            }
        }
    }
}

/// Repo Wignera: widget leży w ui/target/release.
pub(crate) fn find_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).find(|d| d.join("assistant.py").is_file()).map(Path::to_path_buf)
}

pub(crate) fn hidden(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let o = hidden(Command::new("git").arg("-C").arg(root).args(args)).output().map_err(|e| format!("git: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("git: błąd").to_owned())
    }
}
