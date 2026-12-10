//! Lista modeli mowy (asr_models.json) — ta sama w instalatorze (krok „Słuch”) i w ustawieniach
//! widgetu (strona „Słuch”). Projekt: kanwa „Wigner – wybór modelu mowy”. Mało tekstu, dużo ikonek:
//! gwiazdka = polecany, fala = aktywny, ✓ użyj, ↓ pobierz, ✕ anuluj, kosz = usuń.
//!
//! Moduł zna tylko `crate::look` i egui, więc instalator dołącza go przez `#[path]` (jak look.rs).

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::look::{ACCENT, AMBER, BG, FAINT, GREEN, RED, TEXT, TEXT2};

/// Jeden model w liście (instalator czyta manifest sam, widget dostaje go z szyny).
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub size_gb: f32,
    pub vram_gb: f32,
    pub note: String,
    pub engine: String,
    /// GB silnika do dociągnięcia (Cohere: osobny venv z PyTorchem), 0 gdy już jest
    pub engine_gb: f32,
    pub recommended: bool,
    pub installed: bool,
    pub active: bool,
    /// (ułamek, pobrane GB, razem GB), gdy właśnie się pobiera
    pub progress: Option<(f32, f32, f32)>,
    /// Brakujące GB wolnego VRAM — wtedy zamiast „Użyj” jest ostrzeżenie (bez cichego wylewania do RAM-u)
    pub vram_short: Option<f32>,
}

/// Jak lista się zachowuje.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Instalator: kółko = którego używać, kwadracik = pobierz.
    Install,
    /// Ustawienia: ikonki akcji przy każdym modelu.
    Manage,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Pick(String),
    Toggle(String),
    Use(String),
    Get(String),
    Cancel(String),
    Remove(String),
}

fn a(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (k * 255.0) as u8)
}

pub fn gb(x: f32) -> String {
    format!("{x:.1}").replace('.', ",")
}

/// Ikonki listy (kreska jak w look::draw_icon).
pub fn icon(p: &egui::Painter, c: Pos2, size: f32, kind: &str, color: Color32) {
    let st = Stroke::new((size * 0.09).clamp(1.3, 2.4), color);
    let pt = |x: f32, y: f32| c + vec2(x, y) * size;
    match kind {
        "star" => {
            let pts: Vec<_> = (0..10)
                .map(|i| {
                    let t = i as f32 * std::f32::consts::PI / 5.0 - std::f32::consts::FRAC_PI_2;
                    let r = if i % 2 == 0 { 0.48 } else { 0.2 };
                    pt(r * t.cos(), r * t.sin())
                })
                .collect();
            p.add(Shape::closed_line(pts, st));
        }
        "wave" => {
            for (x, h) in [(-0.36, 0.12), (-0.18, 0.26), (0.0, 0.42), (0.18, 0.26), (0.36, 0.12)] {
                p.line_segment([pt(x, -h), pt(x, h)], st);
            }
        }
        "check" => {
            p.add(Shape::line(vec![pt(-0.32, 0.02), pt(-0.1, 0.24), pt(0.34, -0.22)], st));
        }
        "down" => {
            p.line_segment([pt(0.0, -0.36), pt(0.0, 0.14)], st);
            p.add(Shape::line(vec![pt(-0.2, -0.06), pt(0.0, 0.14), pt(0.2, -0.06)], st));
            p.line_segment([pt(-0.3, 0.34), pt(0.3, 0.34)], st);
        }
        "x" => {
            p.line_segment([pt(-0.24, -0.24), pt(0.24, 0.24)], st);
            p.line_segment([pt(0.24, -0.24), pt(-0.24, 0.24)], st);
        }
        "trash" => {
            p.line_segment([pt(-0.34, -0.22), pt(0.34, -0.22)], st);
            p.add(Shape::line(vec![pt(-0.1, -0.22), pt(-0.1, -0.36), pt(0.1, -0.36), pt(0.1, -0.22)], st));
            p.add(Shape::line(vec![pt(-0.24, -0.22), pt(-0.18, 0.38), pt(0.18, 0.38), pt(0.24, -0.22)], st));
            p.line_segment([pt(-0.05, -0.06), pt(-0.05, 0.24)], st);
            p.line_segment([pt(0.07, -0.06), pt(0.07, 0.24)], st);
        }
        "warn" => {
            p.add(Shape::closed_line(vec![pt(0.0, -0.38), pt(0.4, 0.34), pt(-0.4, 0.34)], st));
            p.line_segment([pt(0.0, -0.1), pt(0.0, 0.1)], st);
            p.circle_filled(pt(0.0, 0.22), size * 0.05, color);
        }
        "disk" => {
            p.rect_stroke(Rect::from_min_max(pt(-0.4, 0.04), pt(0.4, 0.36)), CornerRadius::same(2), st, StrokeKind::Middle);
            p.add(Shape::line(vec![pt(-0.4, 0.04), pt(-0.28, -0.32), pt(0.28, -0.32), pt(0.4, 0.04)], st));
            p.circle_filled(pt(0.26, 0.2), size * 0.05, color);
        }
        "chip" => {
            p.rect_stroke(Rect::from_center_size(c, vec2(0.5, 0.5) * size), CornerRadius::same(2), st, StrokeKind::Middle);
            for k in [-0.12, 0.12] {
                p.line_segment([pt(k, -0.25), pt(k, -0.42)], st);
                p.line_segment([pt(k, 0.25), pt(k, 0.42)], st);
                p.line_segment([pt(-0.25, k), pt(-0.42, k)], st);
                p.line_segment([pt(0.25, k), pt(0.42, k)], st);
            }
        }
        "clean" => {
            crate::look::spark(p, c, size * 0.36, color);
            crate::look::spark(p, pt(0.32, 0.3), size * 0.14, color);
        }
        _ => {}
    }
}

/// Okrągła ikonka-akcja (36 px): `solid` = białe kółko z ciemną ikoną (główna akcja).
fn round_action(ui: &mut Ui, kind: &str, tip: &str, color: Color32, solid: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    let c = rect.center();
    if solid {
        p.circle_filled(c, 18.0, if hov { Color32::WHITE } else { TEXT });
        icon(p, c, 18.0, kind, BG);
    } else {
        if hov {
            p.circle_filled(c, 18.0, a(color, 0.08));
        }
        p.circle_stroke(c, 17.5, Stroke::new(1.0, if hov { a(color, 0.7) } else { a(color, 0.35) }));
        icon(p, c, 18.0, kind, color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}

/// Lista modeli. `checked` — w instalatorze: które pobrać. Zwraca kliknięcie, jeśli było.
pub fn list(ui: &mut Ui, rows: &[Row], mode: Mode, checked: &[String]) -> Option<Action> {
    let mut out = None;
    let w = ui.available_width();
    for (i, r) in rows.iter().enumerate() {
        let h = if r.progress.is_some() { 66.0 } else { 58.0 };
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), if mode == Mode::Install { Sense::click() } else { Sense::hover() });
        let p = ui.painter().clone();
        let on = r.active;
        let hov = resp.hovered();
        let fill = if on { a(ACCENT, 0.06) } else if hov { Color32::from_rgb(12, 14, 23) } else { Color32::from_rgb(9, 11, 18) };
        p.rect_filled(rect, CornerRadius::same(16), fill);
        p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, if on { a(ACCENT, 0.55) } else { Color32::from_rgb(24, 28, 43) }), StrokeKind::Inside);
        let mut x = rect.min.x + 18.0;
        let cy = rect.min.y + 29.0;
        if mode == Mode::Install {
            p.circle_stroke(pos2(x + 9.0, cy), 9.0, Stroke::new(1.5, if on { ACCENT } else { Color32::from_rgb(42, 48, 70) }));
            if on {
                p.circle_filled(pos2(x + 9.0, cy), 4.0, ACCENT);
            }
            x += 32.0;
        }
        // nazwa + gwiazdka / fala
        let g = p.layout_no_wrap(r.name.clone(), FontId::proportional(15.0), TEXT);
        let gw = g.size().x;
        p.galley(pos2(x, cy - g.size().y / 2.0), g, TEXT);
        let mut ix = x + gw + 14.0;
        if mode == Mode::Manage && on {
            icon(&p, pos2(ix, cy), 16.0, "wave", ACCENT);
            ui.interact(Rect::from_center_size(pos2(ix, cy), vec2(18.0, 18.0)), ui.scope_id().with(("act", i)), Sense::hover()).on_hover_text("słucha teraz");
            ix += 22.0;
        }
        if r.recommended {
            icon(&p, pos2(ix, cy), 15.0, "star", GREEN);
            ui.interact(Rect::from_center_size(pos2(ix, cy), vec2(18.0, 18.0)), ui.scope_id().with(("rec", i)), Sense::hover()).on_hover_text("polecany po polsku");
            ix += 22.0;
        }
        if let (Some(short), false) = (r.vram_short, on) {
            icon(&p, pos2(ix, cy), 15.0, "warn", AMBER);
            ui.interact(Rect::from_center_size(pos2(ix, cy), vec2(18.0, 18.0)), ui.scope_id().with(("vram", i)), Sense::hover())
                .on_hover_text(format!("Za mało wolnej pamięci karty: brakuje ~{} GB.\nZwolnij GPU albo wybierz mniejszy model.", gb(short)));
        }
        if !r.note.is_empty() {
            ui.interact(Rect::from_min_size(pos2(x, cy - 10.0), vec2(gw, 20.0)), ui.scope_id().with(("note", i)), Sense::hover())
                .on_hover_text(format!("{}\nVRAM ~{} GB", r.note, gb(r.vram_gb)));
        }
        // prawa strona: akcje + rozmiar
        let right = rect.max.x - 14.0;
        let mut ax = right;
        let mut action = |ui: &mut Ui, kind: &str, tip: &str, color: Color32, solid: bool, act: Action| {
            ax -= 36.0;
            let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(ax, cy - 18.0), vec2(36.0, 36.0))), |ui| {
                round_action(ui, kind, tip, color, solid)
            });
            ax -= 8.0;
            if resp.inner.clicked() {
                out = Some(act);
            }
        };
        let mut size_text = if r.engine_gb > 0.0 && !r.installed { gb(r.size_gb + r.engine_gb) } else { gb(r.size_gb) } + " GB";
        match mode {
            Mode::Manage => {
                if let Some((frac, done, total)) = r.progress {
                    action(ui, "x", "Anuluj", TEXT2, false, Action::Cancel(r.id.clone()));
                    size_text = format!("{} / {} GB", gb(done), gb(total));
                    let bar = Rect::from_min_size(pos2(x, rect.max.y - 16.0), vec2((rect.width() * 0.45).min(360.0), 4.0));
                    p.rect_filled(bar, CornerRadius::same(2), Color32::from_rgb(30, 35, 51));
                    p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * frac.clamp(0.0, 1.0), 4.0)), CornerRadius::same(2), ACCENT);
                } else if r.installed {
                    if !on {
                        action(ui, "trash", "Usuń", RED, false, Action::Remove(r.id.clone()));
                        if r.vram_short.is_none() {
                            action(ui, "check", "Użyj", TEXT, true, Action::Use(r.id.clone()));
                        } else {
                            ax -= 44.0;   // puste miejsce po „Użyj” — ostrzeżenie jest przy nazwie
                        }
                    }
                } else {
                    action(ui, "down", "Pobierz", ACCENT, false, Action::Get(r.id.clone()));
                }
            }
            Mode::Install => {
                let got = checked.contains(&r.id) || r.installed;
                ax -= 22.0;
                let br = Rect::from_min_size(pos2(ax, cy - 11.0), vec2(22.0, 22.0));
                p.rect_filled(br, CornerRadius::same(7), if got { ACCENT } else { Color32::TRANSPARENT });
                p.rect_stroke(br, CornerRadius::same(7), Stroke::new(1.5, if got { ACCENT } else { Color32::from_rgb(42, 48, 70) }), StrokeKind::Inside);
                if got {
                    icon(&p, br.center(), 16.0, "check", BG);
                }
                let cr = ui.interact(br.expand(6.0), ui.scope_id().with(("get", i)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if r.installed { "już jest" } else { "pobierz" });
                if cr.clicked() && !r.installed {
                    out = Some(Action::Toggle(r.id.clone()));
                } else if resp.clicked() {
                    out = Some(Action::Pick(r.id.clone()));
                }
                if r.installed {
                    size_text = "jest".into();
                }
                ax -= 12.0;
            }
        }
        let g = p.layout_no_wrap(size_text, FontId::proportional(12.5), FAINT);
        p.galley(pos2(ax - 6.0 - g.size().x, cy - g.size().y / 2.0), g, FAINT);
        ui.add_space(8.0);
    }
    out
}

/// Mały chip z ikonką (GPU, VRAM na styk) — używa go instalator.
#[allow(dead_code)]
pub fn icon_chip(ui: &mut Ui, kind: &str, text: &str, color: Color32, tip: &str) {
    let g = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(13.0), if color == AMBER { AMBER } else { TEXT2 });
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 46.0, 32.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(16), a(color, 0.08));
    p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, a(color, 0.28)), StrokeKind::Inside);
    icon(p, pos2(rect.min.x + 18.0, rect.center().y), 16.0, kind, color);
    let tc = if color == AMBER { AMBER } else { TEXT2 };
    p.galley(pos2(rect.min.x + 34.0, rect.center().y - g.size().y / 2.0), g, tc);
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
}
