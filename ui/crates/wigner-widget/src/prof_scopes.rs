//! (tylko z `--features prof`) Scope'y egui/eframe/egui-wgpu (crate `profiling` → `tracing`)
//! zbierane w tabelkę: łączny czas i liczba wejść. `prof::frame` wypisuje top co 2 s.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::Subscriber;
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::prelude::*;
use tracing_subscriber::registry::LookupSpan;

static STATS: Mutex<Option<HashMap<String, (Duration, u32)>>> = Mutex::new(None);

struct Name(String);
struct Started(Instant);

struct MsgVisitor(Option<String>);
impl Visit for MsgVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = Some(format!("{value:?}"));
        }
    }
}

struct Collect;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Collect {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut v = MsgVisitor(None);
        attrs.record(&mut v);
        let base = attrs.metadata().name();
        let name = match v.0 {
            Some(m) => m.trim_matches('"').to_owned(),
            None => base.to_owned(),
        };
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(Name(name));
        }
    }
    fn on_enter(&self, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().replace(Started(Instant::now()));
        }
    }
    fn on_exit(&self, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let ext = span.extensions();
        let (Some(n), Some(s)) = (ext.get::<Name>(), ext.get::<Started>()) else { return };
        let d = s.0.elapsed();
        let mut g = STATS.lock().unwrap();
        let e = g.get_or_insert_with(HashMap::new).entry(n.0.clone()).or_default();
        e.0 += d;
        e.1 += 1;
    }
}

pub fn install() {
    let _ = tracing_subscriber::registry().with(Collect).try_init();
}

/// Top `n` scope'ów jako linie „ms/klatkę  ×wejść/klatkę  nazwa”; czyści liczniki.
pub fn report(frames: f32, n: usize) -> String {
    let mut g = STATS.lock().unwrap();
    let Some(map) = g.take() else { return String::new() };
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    let mut out = String::new();
    for (name, (d, c)) in v.into_iter().take(n) {
        out += &format!("    {:7.3} ms  {:6.1}×  {}\n", d.as_secs_f32() * 1000.0 / frames, c as f32 / frames, name);
    }
    out
}
