//! Drobne widżety rysowane ręcznie painterem: diody, mierniki, wykresiki, oś czasu.

use std::collections::VecDeque;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use wigner_proto::model::{AssistantModel, SpanKind};

pub const GREEN: Color32 = Color32::from_rgb(80, 220, 120);
pub const RED: Color32 = Color32::from_rgb(240, 80, 70);
pub const AMBER: Color32 = Color32::from_rgb(250, 190, 60);
pub const DIM: Color32 = Color32::from_rgb(90, 95, 110);
pub const CYAN: Color32 = Color32::from_rgb(60, 210, 230);
pub const VIOLET: Color32 = Color32::from_rgb(170, 100, 255);
pub const ORANGE: Color32 = Color32::from_rgb(255, 150, 50);
pub const BLUE: Color32 = Color32::from_rgb(90, 150, 255);

pub fn span_color(k: SpanKind) -> Color32 {
    match k {
        SpanKind::Speech => CYAN,
        SpanKind::Asr => BLUE,
        SpanKind::Gate => AMBER,
        SpanKind::Brain => VIOLET,
        SpanKind::Tts => ORANGE,
    }
}

pub fn rgb(c: [f32; 3]) -> Color32 {
    let f = |x: f32| (x.clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgb(f(c[0]), f(c[1]), f(c[2]))
}

/// Dioda + podpis.
pub fn led(ui: &mut egui::Ui, on: bool, color: Color32, label: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
        let c = if on { color } else { DIM.gamma_multiply(0.5) };
        if on {
            ui.painter().circle_filled(r.center(), 6.0, c.gamma_multiply(0.3));
        }
        ui.painter().circle_filled(r.center(), 4.0, c);
        ui.label(egui::RichText::new(label).color(if on { ui.visuals().strong_text_color() } else { DIM }));
    });
}

/// Poziomy pasek 0..1 z opcjonalnym znacznikiem (np. próg bramki).
pub fn bar(ui: &mut egui::Ui, value: f32, color: Color32, marker: Option<f32>, text: &str) {
    let w = ui.available_width().max(60.0);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 16.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 3.0, Color32::from_gray(28));
    let mut fill = r;
    fill.set_width(r.width() * value.clamp(0.0, 1.0));
    p.rect_filled(fill, 3.0, color.gamma_multiply(0.85));
    if let Some(m) = marker {
        let x = r.left() + r.width() * m.clamp(0.0, 1.0);
        p.line_segment([Pos2::new(x, r.top() - 2.0), Pos2::new(x, r.bottom() + 2.0)], Stroke::new(2.0, Color32::WHITE));
    }
    p.text(r.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, text, FontId::monospace(11.0), Color32::WHITE);
    resp.on_hover_text(format!("{value:.3}"));
}

/// Wykresik z serii wartości.
pub fn sparkline(ui: &mut egui::Ui, height: f32, values: &[f32], lo: f32, hi: f32, color: Color32) {
    let w = ui.available_width().max(60.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 2.0, Color32::from_gray(22));
    if values.len() < 2 {
        return;
    }
    let n = values.len() as f32 - 1.0;
    let pts: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = r.left() + r.width() * i as f32 / n;
            let y = r.bottom() - r.height() * ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
            Pos2::new(x, y)
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
}

pub struct Summary {
    pub last: f32,
    pub avg: f32,
    pub p95: f32,
    pub n: usize,
}

pub fn summarize(v: &VecDeque<f32>) -> Option<Summary> {
    let last = *v.back()?;
    let mut s: Vec<f32> = v.iter().copied().collect();
    s.sort_by(|a, b| a.total_cmp(b));
    let p95 = s[((s.len() as f32 * 0.95) as usize).min(s.len() - 1)];
    Some(Summary { last, avg: s.iter().sum::<f32>() / s.len() as f32, p95, n: s.len() })
}

pub fn fmt_clock(t: f64) -> String {
    let secs = t.floor() as i64;
    let nanos = ((t - t.floor()) * 1e9) as u32;
    chrono::DateTime::from_timestamp(secs, nanos)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| format!("{t:.3}"))
}

pub fn fmt_dur(s: f64) -> String {
    if s < 60.0 {
        format!("{s:.0} s")
    } else if s < 3600.0 {
        format!("{}:{:02}", (s / 60.0) as u64, (s % 60.0) as u64)
    } else {
        format!("{}h{:02}m", (s / 3600.0) as u64, ((s % 3600.0) / 60.0) as u64)
    }
}

/// Oś czasu pipeline'u: tor na każdy etap + poziom mikrofonu na górze.
pub fn timeline(ui: &mut egui::Ui, m: &AssistantModel, window_s: f64, now: f64) {
    let lanes = SpanKind::ALL.len() as f32 + 1.0;
    let lane_h = 18.0;
    let label_w = 86.0;
    let w = ui.available_width().max(200.0);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, lanes * lane_h + 16.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 4.0, Color32::from_gray(16));
    let plot = Rect::from_min_max(Pos2::new(r.left() + label_w, r.top()), Pos2::new(r.right() - 6.0, r.bottom() - 16.0));
    let x_of = |t: f64| plot.left() + plot.width() * (1.0 - ((now - t) / window_s) as f32);

    // siatka co 5/10 s
    let step = if window_s <= 40.0 { 5.0 } else if window_s <= 120.0 { 10.0 } else { 30.0 };
    let mut k = 0.0;
    while k <= window_s {
        let x = x_of(now - k);
        p.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.0, Color32::from_gray(35)));
        p.text(Pos2::new(x, r.bottom() - 2.0), Align2::CENTER_BOTTOM, format!("-{k:.0}s"), FontId::monospace(9.0), DIM);
        k += step;
    }

    // tor 0: poziom mikrofonu
    let lane_rect = |i: usize| {
        Rect::from_min_size(Pos2::new(plot.left(), plot.top() + i as f32 * lane_h), Vec2::new(plot.width(), lane_h))
    };
    p.text(Pos2::new(r.left() + 6.0, lane_rect(0).center().y), Align2::LEFT_CENTER, "mikrofon", FontId::proportional(11.0), DIM);
    let l0 = lane_rect(0);
    let pts: Vec<Pos2> = m
        .levels
        .iter()
        .filter(|(t, _, _)| now - t <= window_s)
        .map(|(t, rms, _)| Pos2::new(x_of(*t), l0.bottom() - 1.0 - (l0.height() - 2.0) * wigner_proto::model::rms_to_norm(*rms)))
        .collect();
    if pts.len() > 1 {
        p.add(egui::Shape::line(pts, Stroke::new(1.2, CYAN.gamma_multiply(0.8))));
    }

    let mut hovered: Option<String> = None;
    let hover_pos = resp.hover_pos();
    for (i, kind) in SpanKind::ALL.iter().enumerate() {
        let lr = lane_rect(i + 1);
        p.text(Pos2::new(r.left() + 6.0, lr.center().y), Align2::LEFT_CENTER, kind.label(), FontId::proportional(11.0), span_color(*kind));
        for s in m.spans.iter().filter(|s| s.kind == *kind) {
            let end = s.end.unwrap_or(now);
            if now - end > window_s {
                continue;
            }
            let x0 = x_of(s.start).max(plot.left());
            let x1 = x_of(end).max(x0 + 2.0);
            let sr = Rect::from_min_max(Pos2::new(x0, lr.top() + 3.0), Pos2::new(x1, lr.bottom() - 3.0));
            let mut c = span_color(*kind);
            if s.good == Some(false) {
                c = DIM;
            }
            p.rect_filled(sr, 3.0, c.gamma_multiply(if s.end.is_none() { 1.0 } else { 0.75 }));
            if s.end.is_none() {
                p.rect_stroke(sr, 3.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
            }
            if hover_pos.is_some_and(|hp| sr.expand(2.0).contains(hp)) {
                hovered = Some(format!(
                    "{} · {:.2} s{}\n{}",
                    kind.label(),
                    end - s.start,
                    if s.end.is_none() { " (trwa)" } else { "" },
                    s.label
                ));
            }
        }
    }
    p.line_segment([Pos2::new(plot.right(), plot.top()), Pos2::new(plot.right(), plot.bottom())], Stroke::new(1.0, Color32::from_gray(120)));
    if let Some(h) = hovered {
        resp.on_hover_text(h);
    }
}
