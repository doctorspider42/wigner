//! Tani profiler sekcji UI: `WIGNER_PROF=1` → co 2 s na stderr średnie czasy [ms/klatkę] i FPS.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WIGNER_PROF").is_some())
}

struct Acc {
    since: Instant,
    frames: u32,
    spans: Vec<(&'static str, Duration)>,
}

thread_local! {
    static ACC: RefCell<Acc> = RefCell::new(Acc { since: Instant::now(), frames: 0, spans: Vec::new() });
}

pub struct Span(&'static str, Instant);

impl Drop for Span {
    fn drop(&mut self) {
        let d = self.1.elapsed();
        ACC.with(|a| {
            let mut a = a.borrow_mut();
            match a.spans.iter_mut().find(|s| s.0 == self.0) {
                Some(s) => s.1 += d,
                None => a.spans.push((self.0, d)),
            }
        });
    }
}

pub fn span(name: &'static str) -> Option<Span> {
    on().then(|| Span(name, Instant::now()))
}

/// Raz na klatkę (koniec `ui`). `cpu` = czas poprzedniej klatki wg eframe (UI + tesselacja + render).
pub fn frame(cpu: Option<f32>) {
    if !on() {
        return;
    }
    ACC.with(|a| {
        let mut a = a.borrow_mut();
        a.frames += 1;
        if let Some(c) = cpu {
            let d = Duration::from_secs_f32(c);
            match a.spans.iter_mut().find(|s| s.0 == "eframe_cpu") {
                Some(s) => s.1 += d,
                None => a.spans.push(("eframe_cpu", d)),
            }
        }
        let el = a.since.elapsed().as_secs_f32();
        if el >= 2.0 {
            let n = a.frames.max(1) as f32;
            let mut line = format!("[prof] {:.1} FPS", a.frames as f32 / el);
            for (k, v) in &a.spans {
                line += &format!("  {k} {:.2}ms", v.as_secs_f32() * 1000.0 / n);
            }
            eprintln!("{line}");
            #[cfg(feature = "prof")]
            eprint!("{}", crate::prof_scopes::report(n, 25));
            a.frames = 0;
            a.spans.clear();
            a.since = Instant::now();
        }
    });
}
