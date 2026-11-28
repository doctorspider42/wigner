//! Elementy instalatora rysowane „na sztywno” w oknie 960×640 — 1:1 z makietą.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::look::{self, ACCENT, BG, DIM, FAINT, GREEN, LINE, TEXT, TEXT2};

pub const W: f32 = 960.0;
pub const H: f32 = 640.0;
pub const FIELD2: Color32 = Color32::from_rgb(12, 14, 22);
pub const LINE2: Color32 = Color32::from_rgb(42, 48, 70);

pub fn a(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (k * 255.0) as u8)
}

pub fn sans(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn text(ui: &Ui, pos: Pos2, align: Align2, s: &str, font: FontId, color: Color32) -> Rect {
    ui.painter().text(pos, align, s, font, color)
}

fn hand(r: Response) -> Response {
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pasek tytułu: kulka + „Wigner”, kropki kroków, minimalizuj/zamknij; przeciąganie okna za pasek.
pub fn title_bar(ui: &mut Ui, step: usize, steps: usize, done: bool) {
    let bar = Rect::from_min_size(Pos2::ZERO, vec2(W, 52.0));
    let drag = ui.interact(Rect::from_min_max(bar.min, pos2(W - 100.0, 52.0)), ui.scope_id().with("drag"), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    let p = ui.painter();
    let c = pos2(29.0, 26.0);
    p.circle_filled(c, 11.0, a(ACCENT, 0.12));
    p.circle_filled(c, 7.0, look::VIOLET);
    p.circle_filled(c - vec2(1.5, 1.5), 4.5, ACCENT);
    text(ui, pos2(46.0, 26.0), Align2::LEFT_CENTER, "Wigner", sans(13.0), DIM);
    // kropki kroków
    let total_w: f32 = (0..steps).map(|i| if i == step { 22.0 } else { 6.0 }).sum::<f32>() + 8.0 * (steps as f32 - 1.0);
    let mut x = W / 2.0 - total_w / 2.0;
    for i in 0..steps {
        let w = if i == step { 22.0 } else { 6.0 };
        let r = Rect::from_min_size(pos2(x, 23.0), vec2(w, 6.0));
        let col = if i == step {
            if done { GREEN } else { ACCENT }
        } else if i < step {
            a(ACCENT, 0.55)
        } else {
            LINE2
        };
        if i == step {
            p.rect_filled(r.expand(3.0), CornerRadius::same(6), a(col, 0.18));
        }
        p.rect_filled(r, CornerRadius::same(3), col);
        x += w + 8.0;
    }
    // minimalizuj / zamknij
    for (i, close) in [(0, false), (1, true)] {
        let r = Rect::from_min_size(pos2(W - 100.0 + i as f32 * 46.0, 8.0), vec2(44.0, 36.0));
        let resp = hand(ui.interact(r, ui.scope_id().with(("win", i)), Sense::click()));
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(8), Color32::from_rgb(22, 26, 38));
        }
        let st = Stroke::new(1.4, if resp.hovered() { TEXT } else { DIM });
        let m = r.center();
        if close {
            p.line_segment([m + vec2(-5.0, -5.0), m + vec2(5.0, 5.0)], st);
            p.line_segment([m + vec2(5.0, -5.0), m + vec2(-5.0, 5.0)], st);
        } else {
            p.line_segment([m + vec2(-5.0, 0.0), m + vec2(5.0, 0.0)], st);
        }
        if resp.clicked() {
            ui.ctx().send_viewport_cmd(if close { egui::ViewportCommand::Close } else { egui::ViewportCommand::Minimized(true) });
        }
    }
}

/// Biała pigułka z poświatą (główna akcja) albo obrysowana (drugorzędna).
pub fn pill(ui: &mut Ui, rect: Rect, label: &str, primary: bool, enabled: bool) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("pill", label)), if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled { hand(resp) } else { resp };
    let p = ui.painter();
    let r = CornerRadius::same((rect.height() / 2.0) as u8);
    let hot = enabled && resp.hovered();
    if primary {
        let glow = if hot { 0.22 } else { 0.12 };
        for (e, k) in [(14.0, glow * 0.4), (7.0, glow * 0.8)] {
            p.rect_filled(rect.expand(e), CornerRadius::same((rect.height() / 2.0 + e) as u8), a(ACCENT, k));
        }
        p.rect_filled(rect, r, if enabled { TEXT } else { a(TEXT, 0.35) });
        text(ui, rect.center(), Align2::CENTER_CENTER, label, sans(16.5), BG);
    } else {
        if hot {
            p.rect_filled(rect, r, Color32::from_rgb(18, 21, 34));
        }
        p.rect_stroke(rect, r, Stroke::new(1.0, LINE2), StrokeKind::Inside);
        text(ui, rect.center(), Align2::CENTER_CENTER, label, sans(15.0), if enabled { TEXT2 } else { FAINT });
    }
    resp
}

/// Przełącznik 40×24 (pole klikalne 44×44 wokół).
pub fn toggle(ui: &mut Ui, center: Pos2, on: bool, id: &str) -> Response {
    let hit = Rect::from_center_size(center, vec2(44.0, 44.0));
    let resp = hand(ui.interact(hit, ui.scope_id().with(("tg", id)), Sense::click()));
    let t = ui.ctx().animate_bool(ui.scope_id().with(("tga", id)), on);
    let track = Rect::from_center_size(center, vec2(40.0, 24.0));
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(12), lerp(LINE, ACCENT, t));
    let kx = track.left() + 12.0 + t * 16.0;
    p.circle_filled(pos2(kx, center.y), 9.0, lerp(DIM, BG, t));
    resp
}

pub fn lerp(x: Color32, y: Color32, t: f32) -> Color32 {
    let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    Color32::from_rgb(l(x.r(), y.r()), l(x.g(), y.g()), l(x.b(), y.b()))
}

/// Karta modułu: kafelek z ikoną, nazwa, podpis; obrys świeci, gdy włączony.
pub fn card(ui: &Ui, rect: Rect, icon: &str, color: Color32, name: &str, sub: &str, on: bool) {
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(16), FIELD2);
    p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, if on { a(color, 0.5) } else { LINE }), StrokeKind::Inside);
    let tile = Rect::from_min_size(pos2(rect.left() + 14.0, rect.top() + 12.0), vec2(36.0, 36.0));
    p.rect_filled(tile, CornerRadius::same(11), a(color, 0.11));
    look::draw_icon(p, tile.center(), 20.0, icon, color);
    let tx = tile.right() + 12.0;
    if sub.is_empty() {
        text(ui, pos2(tx, tile.center().y), Align2::LEFT_CENTER, name, sans(15.0), TEXT);
    } else {
        text(ui, pos2(tx, tile.center().y - 9.0), Align2::LEFT_CENTER, name, sans(15.0), TEXT);
        text(ui, pos2(tx, tile.center().y + 10.0), Align2::LEFT_CENTER, sub, sans(12.0), DIM);
    }
}

/// Kłódka (moduł wymagany).
pub fn lock(p: &egui::Painter, c: Pos2) {
    let st = Stroke::new(1.3, FAINT);
    p.rect_stroke(Rect::from_center_size(c + vec2(0.0, 2.5), vec2(9.0, 6.5)), CornerRadius::same(1), st, StrokeKind::Middle);
    p.add(egui::Shape::line(
        (0..=8).map(|i| {
            let t = std::f32::consts::PI * i as f32 / 8.0;
            c + vec2(-2.6 * t.cos(), -0.8 - 2.6 * t.sin())
        }).collect(),
        st,
    ));
}

/// Ptaszek w zielonym kółku.
pub fn check(p: &egui::Painter, c: Pos2, r: f32) {
    p.circle_filled(c, r, a(GREEN, 0.14));
    let s = r / 11.0;
    p.add(egui::Shape::line(vec![c + vec2(-4.5, 0.4) * s, c + vec2(-1.2, 3.6) * s, c + vec2(4.6, -3.4) * s], Stroke::new(1.8, GREEN)));
}
