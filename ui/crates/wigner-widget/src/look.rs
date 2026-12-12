//! Wygląd okna ustawień „2099”: paleta, czcionki i ręcznie rysowane kontrolki
//! (pigułki, kropki głosów, cienkie suwaki, kula chmury). Projekt: kanwa „Wigner · panel ustawień 2099”.

use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Rect, Response, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui,
};

pub const BG: Color32 = Color32::from_rgb(5, 6, 10);
pub const SURFACE: Color32 = Color32::from_rgb(12, 14, 22);
pub const FIELD: Color32 = Color32::from_rgb(9, 11, 18);
pub const LINE: Color32 = Color32::from_rgb(30, 35, 51);
pub const LINE_SOFT: Color32 = Color32::from_rgb(22, 26, 38);
pub const TEXT: Color32 = Color32::from_rgb(236, 239, 247);
pub const TEXT2: Color32 = Color32::from_rgb(195, 201, 216);
pub const DIM: Color32 = Color32::from_rgb(154, 162, 184);
pub const FAINT: Color32 = Color32::from_rgb(122, 130, 151);
pub const ACCENT: Color32 = Color32::from_rgb(111, 231, 255);
pub const VIOLET: Color32 = Color32::from_rgb(167, 139, 250);
pub const AMBER: Color32 = Color32::from_rgb(255, 184, 107);
pub const GREEN: Color32 = Color32::from_rgb(94, 240, 160);
pub const RED: Color32 = Color32::from_rgb(255, 107, 129);

fn a(c: Color32, k: f32) -> Color32 {
    c.gamma_multiply(k)
}

pub fn light(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("light".into()))
}

/// Segoe UI (+ Light) i Consolas z systemu, jeśli są; rodzina „light” istnieje zawsze.
pub fn install_fonts(ctx: &egui::Context) {
    fn load(fd: &mut egui::FontDefinitions, key: &str, file: &str) -> bool {
        match std::fs::read(std::path::Path::new(r"C:\Windows\Fonts").join(file)) {
            Ok(b) => {
                fd.font_data.insert(key.into(), Arc::new(egui::FontData::from_owned(b)));
                true
            }
            Err(_) => false,
        }
    }
    let mut fd = egui::FontDefinitions::default();
    if load(&mut fd, "segoe", "segoeui.ttf") {
        fd.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    if load(&mut fd, "consolas", "consola.ttf") {
        fd.families.entry(FontFamily::Monospace).or_default().insert(0, "consolas".into());
    }
    let mut lightf = fd.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if load(&mut fd, "segoe-light", "segoeuil.ttf") {
        lightf.insert(0, "segoe-light".into());
    }
    fd.families.insert(FontFamily::Name("light".into()), lightf);
    ctx.set_fonts(fd);
}

/// Ciemne tło, akcentowe zaznaczenie tekstu, cienkie paski przewijania.
pub fn install_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.extreme_bg_color = FIELD;
        v.selection.bg_fill = a(ACCENT, 0.35);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.text_cursor.stroke = Stroke::new(1.5, ACCENT);
        v.widgets.noninteractive.fg_stroke.color = TEXT2;
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(12);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.widgets.hovered.weak_bg_fill = a(ACCENT, 0.12);
        v.widgets.active.weak_bg_fill = a(ACCENT, 0.2);
        s.spacing.scroll = egui::style::ScrollStyle::thin();
    });
}

fn galley(ui: &Ui, text: &str, font: FontId, color: Color32) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text.to_owned(), font, color)
}

fn pointer(r: Response) -> Response {
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Mały napis grupy: „MÓZG”, „GŁOS”…
pub fn section(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).font(FontId::monospace(10.5)).color(FAINT).extra_letter_spacing(2.2));
}

/// Pigułka z segmentami (Claude | Codex). Zwraca kliknięty indeks.
pub fn segmented(ui: &mut Ui, labels: &[&str], selected: usize, enabled: &[bool]) -> Option<usize> {
    let font = FontId::proportional(13.5);
    let gs: Vec<_> = labels.iter().map(|l| galley(ui, l, font.clone(), TEXT)).collect();
    let ws: Vec<f32> = gs.iter().map(|g| g.size().x + 32.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(ws.iter().sum::<f32>() + 6.0, 40.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(20), SURFACE);
    let mut x = rect.min.x + 3.0;
    let mut out = None;
    for (i, w) in ws.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(*w, 34.0));
        x += w;
        let on = i == selected;
        let en = enabled.get(i).copied().unwrap_or(true);
        let resp = ui.interact(r, ui.scope_id().with(("seg", labels[i])), if en { Sense::click() } else { Sense::hover() });
        if on {
            ui.painter().rect_filled(r, CornerRadius::same(17), TEXT);
        }
        let col = if on { BG } else if !en { a(FAINT, 0.5) } else if resp.hovered() { TEXT } else { DIM };
        let g = galley(ui, labels[i], font.clone(), col);
        ui.painter().galley(r.center() - g.size() / 2.0, g, col);
        if en && !on && pointer(resp).clicked() {
            out = Some(i);
        }
    }
    out
}

/// Żeton: znak + słowo, podświetlony gdy włączony.
pub fn chip(ui: &mut Ui, glyph: &str, word: &str, on: bool, color: Color32) -> Response {
    let gg = galley(ui, glyph, FontId::monospace(12.5), TEXT);
    let gw = galley(ui, word, FontId::proportional(13.0), TEXT);
    let w = 12.0 + gg.size().x + if word.is_empty() { 0.0 } else { 7.0 + gw.size().x } + 14.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let p = ui.painter();
    let hov = resp.hovered();
    if on {
        p.rect_filled(rect, CornerRadius::same(18), a(color, 0.09));
    }
    p.rect_stroke(rect, CornerRadius::same(18), Stroke::new(1.0, if on { a(color, 0.45) } else if hov { LINE } else { LINE_SOFT }), StrokeKind::Inside);
    let col = if on { TEXT } else if hov { TEXT2 } else { FAINT };
    let gcol = if on { color } else { col };
    let gg = galley(ui, glyph, FontId::monospace(12.5), gcol);
    let y = rect.center().y;
    let x0 = rect.min.x + 12.0;
    if glyph == "✦" {
        // czterorożna gwiazdka — tego znaku nie ma w czcionkach systemu
        let c = pos2(x0 + gg.size().x / 2.0, y);
        let (r, q) = (6.0, 1.6);
        let pts: Vec<_> = (0..8)
            .map(|i| {
                let t = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
                let rr = if i % 2 == 0 { r } else { q };
                c + vec2(t.cos() * rr, t.sin() * rr)
            })
            .collect();
        ui.painter().add(Shape::convex_polygon(vec![pts[0], pts[1], pts[2], pts[3], pts[4], pts[5], pts[6], pts[7]], gcol, Stroke::NONE));
    } else {
        ui.painter().galley(pos2(x0, y - gg.size().y / 2.0), gg.clone(), gcol);
    }
    if !word.is_empty() {
        let gw = galley(ui, word, FontId::proportional(13.0), col);
        ui.painter().galley(pos2(x0 + gg.size().x + 7.0, y - gw.size().y / 2.0), gw, col);
    }
    pointer(resp)
}

pub fn lin(v: f32, lo: f32, hi: f32) -> f32 {
    ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
}
pub fn unlin(t: f32, lo: f32, hi: f32) -> f32 {
    lo + t * (hi - lo)
}
pub fn logn(v: f32, lo: f32, hi: f32) -> f32 {
    ((v.max(lo).ln() - lo.ln()) / (hi.ln() - lo.ln())).clamp(0.0, 1.0)
}
pub fn unlog(t: f32, lo: f32, hi: f32) -> f32 {
    (lo.ln() + t * (hi.ln() - lo.ln())).exp()
}

/// Oddychająca kula chmury z pyłem dookoła (malowana, bez GPU-symulacji).
pub fn orb(ui: &mut Ui, size: f32, time: f32, alive: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let breathe = if alive { 1.0 + 0.05 * (time * 1.8).sin() } else { 0.96 };
    let core = size * 0.29 * breathe;
    // pierścień z kropek
    let ring = size * 0.49;
    for i in 0..90 {
        let t = i as f32 / 90.0 * std::f32::consts::TAU + time * 0.05;
        if i % 3 != 0 {
            p.circle_filled(c + vec2(t.cos(), t.sin()) * ring, 0.8, Color32::from_rgb(38, 46, 70));
        }
    }
    // poświata
    for i in 0..14 {
        let k = i as f32 / 14.0;
        p.circle_filled(c, core * (2.1 - k * 1.0), a(if i < 7 { VIOLET } else { ACCENT }, 0.012 + k * 0.02));
    }
    // miękka krawędź
    for (k, al) in [(1.14, 0.12), (1.08, 0.22), (1.03, 0.4)] {
        p.circle_filled(c, core * k, a(Color32::from_rgb(74, 43, 184), al));
    }
    // rdzeń: od fioletu przez cyjan do bieli, przesunięty w lewo-górę
    let deep = Color32::from_rgb(74, 43, 184);
    let mid = Color32::from_rgb(111, 124, 255);
    let hi = Color32::from_rgb(141, 235, 255);
    let n = 26;
    for i in 0..n {
        let k = i as f32 / (n - 1) as f32; // 0 = brzeg, 1 = środek
        let col = if k < 0.45 {
            lerp(deep, mid, k / 0.45)
        } else if k < 0.8 {
            lerp(mid, hi, (k - 0.45) / 0.35)
        } else {
            lerp(hi, Color32::from_rgb(242, 253, 255), (k - 0.8) / 0.2)
        };
        let off = vec2(-0.08, -0.12) * core * k;
        p.circle_filled(c + off, core * (1.0 - k * 0.92), col);
    }
    // pył
    let mut seed: u32 = 11;
    let mut rnd = || {
        seed = (seed.wrapping_mul(9301).wrapping_add(49297)) % 233_280;
        seed as f32 / 233_280.0
    };
    for _ in 0..56 {
        let ang = rnd() * std::f32::consts::TAU + time * (0.06 + rnd() * 0.05);
        let r = size * (0.31 + rnd() * 0.17);
        let sz = 0.7 + rnd() * 1.4;
        let col = if rnd() > 0.35 { ACCENT } else { VIOLET };
        let al = 0.3 + rnd() * 0.6;
        let pos = c + vec2(ang.cos() * r, ang.sin() * r * 0.9);
        p.circle_filled(pos, sz * 2.2, a(col, al * 0.12));
        p.circle_filled(pos, sz, a(col, al));
    }
}

fn lerp(x: Color32, y: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    Color32::from_rgb(m(x.r(), y.r()), m(x.g(), y.g()), m(x.b(), y.b()))
}

/// Pigułka mikrofonu: kropka stanu, ikonka, nazwa.
pub fn mic_pill(ui: &mut Ui, text: &str, ok: bool) -> Response {
    let gw = galley(ui, text, FontId::proportional(13.0), DIM);
    let (rect, resp) = ui.allocate_exact_size(vec2(gw.size().x + 52.0, 34.0), Sense::click());
    let p = ui.painter();
    let hov = resp.hovered();
    p.rect_stroke(rect, CornerRadius::same(17), Stroke::new(1.0, if hov { LINE } else { Color32::from_rgb(26, 31, 46) }), StrokeKind::Inside);
    let dot = if ok { GREEN } else { RED };
    let dc = pos2(rect.min.x + 14.0, rect.center().y);
    p.circle_filled(dc, 6.0, a(dot, 0.18));
    p.circle_filled(dc, 3.0, dot);
    // mikrofon
    let m = pos2(rect.min.x + 30.0, rect.center().y);
    let col = if hov { TEXT } else { DIM };
    p.rect_stroke(Rect::from_center_size(m - vec2(0.0, 2.0), vec2(5.5, 9.0)), CornerRadius::same(3), Stroke::new(1.4, col), StrokeKind::Middle);
    p.line_segment([m + vec2(0.0, 4.0), m + vec2(0.0, 6.5)], Stroke::new(1.4, col));
    let gw = galley(ui, text, FontId::proportional(13.0), col);
    ui.painter().galley(pos2(rect.min.x + 40.0, rect.center().y - gw.size().y / 2.0), gw, col);
    pointer(resp)
}

/// Rząd przypomnienia: kolorowa godzina, treść, × po najechaniu.
pub fn reminder_row(ui: &mut Ui, when: &str, text: &str, color: Color32) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    let gt = galley(ui, when, FontId::monospace(13.0), color);
    p.galley(pos2(rect.min.x, y - gt.size().y / 2.0), gt, color);
    let max_text = (w - 86.0 - 40.0).max(40.0);
    let gx = ui.painter().layout(text.to_owned(), FontId::proportional(13.5), TEXT2, max_text);
    ui.painter().galley(pos2(rect.min.x + 86.0, y - gx.size().y / 2.0), gx, TEXT2);
    let br = Rect::from_center_size(pos2(rect.max.x - 14.0, y), vec2(28.0, 28.0));
    let bresp = ui.interact(br, ui.scope_id().with(("rm", when, text)), Sense::click());
    let show = resp.hovered() || bresp.hovered();
    let col = if bresp.hovered() { RED } else if show { DIM } else { a(FAINT, 0.45) };
    let d = 4.0;
    let c = br.center();
    ui.painter().line_segment([c + vec2(-d, -d), c + vec2(d, d)], Stroke::new(1.6, col));
    ui.painter().line_segment([c + vec2(d, -d), c + vec2(-d, d)], Stroke::new(1.6, col));
    pointer(bresp).on_hover_text("usuń").clicked()
}

/// Pole tekstowe bez ramki.
pub fn bare_edit<'t>(text: &'t mut String, font: FontId, width: f32, hint: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .frame(egui::Frame::new())
        .font(font)
        .text_color(TEXT)
        .desired_width(width)
        .hint_text(RichText::new(hint).color(FAINT))
        .margin(egui::Margin::ZERO)
}

/// Tekst centrowany w poziomie (np. status pod pigułką).
pub fn centered_small(ui: &mut Ui, text: &str, color: Color32) {
    let g = galley(ui, text, FontId::proportional(12.0), color);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 2.0), Sense::hover());
    ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.min.y), g, color);
    let _ = Align2::CENTER_CENTER;
}

// ---------------------------------------------------------------- integracje

/// Pole formularza: mały podpis nad zaokrąglonym polem.
pub fn field(ui: &mut Ui, label: &str, text: &mut String, mono: bool, password: bool, hint: &str) -> Response {
    ui.label(RichText::new(label).size(12.0).color(DIM));
    let font = if mono { FontId::monospace(13.0) } else { FontId::proportional(14.0) };
    egui::Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .frame(egui::Frame::new())
                    .font(font)
                    .text_color(TEXT)
                    .desired_width(f32::INFINITY)
                    .password(password)
                    .hint_text(RichText::new(hint).color(FAINT))
                    .margin(egui::Margin::ZERO),
            )
        })
        .inner
}

fn pill_button(ui: &mut Ui, label: &str, fill: Option<Color32>, stroke: Color32, color: Color32) -> Response {
    let g = galley(ui, label, FontId::proportional(14.0), color);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 52.0, 44.0), Sense::click());
    let hov = resp.hovered();
    if let Some(f) = fill {
        for (e, k) in [(10.0, 0.05), (5.0, 0.1)] {
            ui.painter().rect_filled(rect.expand(e), CornerRadius::same(30), a(ACCENT, k));
        }
        ui.painter().rect_filled(rect, CornerRadius::same(22), if hov { Color32::WHITE } else { f });
    } else {
        ui.painter().rect_stroke(rect, CornerRadius::same(22), Stroke::new(1.0, if hov { a(stroke, 0.9) } else { a(stroke, 0.35) }), StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    pointer(resp)
}

pub fn primary(ui: &mut Ui, label: &str) -> Response {
    pill_button(ui, label, Some(TEXT), TEXT, BG)
}

pub fn danger(ui: &mut Ui, label: &str) -> Response {
    pill_button(ui, label, None, RED, Color32::from_rgb(255, 138, 156))
}

/// Przełącznik z opisem obok.
pub fn switch(ui: &mut Ui, on: bool, label: &str) -> Response {
    let g = galley(ui, label, FontId::proportional(13.0), TEXT2);
    let (rect, resp) = ui.allocate_exact_size(vec2(42.0 + 12.0 + g.size().x, 30.0), Sense::click());
    let t = Rect::from_min_size(pos2(rect.min.x, rect.center().y - 12.0), vec2(42.0, 24.0));
    let p = ui.painter();
    p.rect_filled(t, CornerRadius::same(12), if on { a(ACCENT, 0.17) } else { Color32::from_rgb(15, 19, 32) });
    p.rect_stroke(t, CornerRadius::same(12), Stroke::new(1.0, if on { a(ACCENT, 0.55) } else { Color32::from_rgb(42, 48, 69) }), StrokeKind::Inside);
    let kx = if on { t.max.x - 11.0 } else { t.min.x + 11.0 };
    p.circle_filled(pos2(kx, t.center().y), 8.0, if on { ACCENT } else { Color32::from_rgb(90, 98, 120) });
    ui.painter().galley(pos2(t.max.x + 12.0, rect.center().y - g.size().y / 2.0), g, TEXT2);
    pointer(resp)
}

/// Cienka ikona wektorowa: hue (żarówka), ha (dom), pc (monitor), mem (iskra), files (folder), reszta = wtyczka.
pub fn draw_icon(p: &egui::Painter, c: egui::Pos2, size: f32, kind: &str, color: Color32) {
    let st = Stroke::new((size * 0.075).clamp(1.2, 3.0), color);
    let pt = |x: f32, y: f32| c + vec2(x, y) * size;
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| -> Vec<egui::Pos2> {
        (0..=16).map(|i| {
            let t = a0 + (a1 - a0) * i as f32 / 16.0;
            pt(cx + r * t.cos(), cy + r * t.sin())
        }).collect()
    };
    match kind {
        "wave" => {
            // fala dźwięku: pięć pionowych kresek
            for (x, h) in [(-0.36, 0.1), (-0.18, 0.24), (0.0, 0.38), (0.18, 0.24), (0.36, 0.1)] {
                p.line_segment([pt(x, -h), pt(x, h)], st);
            }
        }
        "ear" => {
            // ucho: łuk z „ogonkiem” i mały zawijas w środku
            let mut v = arc(0.0, -0.08, 0.26, std::f32::consts::PI * 1.05, std::f32::consts::PI * 2.15);
            v.extend([pt(0.12, 0.2), pt(0.02, 0.34), pt(-0.12, 0.36)]);
            p.add(Shape::line(v, st));
            p.add(Shape::line(arc(0.0, -0.08, 0.1, std::f32::consts::PI, std::f32::consts::PI * 2.0), st));
        }
        "gate" => {
            p.add(Shape::closed_line(vec![pt(-0.36, -0.3), pt(0.36, -0.3), pt(0.08, 0.04), pt(0.08, 0.34), pt(-0.08, 0.26), pt(-0.08, 0.04)], st));
        }
        "voice" => {
            for (x, h) in [(-0.36, 0.06), (-0.18, 0.22), (0.0, 0.36), (0.18, 0.2), (0.36, 0.08)] {
                p.line_segment([pt(x, -h), pt(x, h)], st);
            }
        }
        "cloud" => {
            p.circle_stroke(c, size * 0.16, st);
            for i in 0..12 {
                let t0 = i as f32 / 12.0 * std::f32::consts::TAU;
                p.add(Shape::line(arc(0.0, 0.0, 0.34, t0, t0 + 0.3), st));
            }
        }
        "hue" => {
            p.circle_stroke(pt(0.0, -0.12), size * 0.28, st);
            p.line_segment([pt(-0.13, 0.27), pt(0.13, 0.27)], st);
            p.line_segment([pt(-0.09, 0.39), pt(0.09, 0.39)], st);
            p.line_segment([pt(-0.08, 0.13), pt(-0.08, 0.2)], st);
            p.line_segment([pt(0.08, 0.13), pt(0.08, 0.2)], st);
        }
        "zitter" => {
            p.rect_stroke(Rect::from_min_max(pt(-0.43, -0.34), pt(0.43, 0.34)), CornerRadius::same((size * 0.08) as u8), st, StrokeKind::Middle);
            p.line_segment([pt(-0.43, -0.14), pt(0.43, -0.14)], st);
            p.circle_filled(pt(-0.29, -0.24), size * 0.04, color);
        }
        "ha" => {
            p.add(Shape::line(vec![pt(-0.42, 0.02), pt(0.0, -0.36), pt(0.42, 0.02)], st));
            p.add(Shape::line(vec![pt(-0.3, -0.08), pt(-0.3, 0.38), pt(0.3, 0.38), pt(0.3, -0.08)], st));
            p.add(Shape::line(vec![pt(-0.09, 0.38), pt(-0.09, 0.14), pt(0.09, 0.14), pt(0.09, 0.38)], st));
        }
        "pc" => {
            p.rect_stroke(Rect::from_min_max(pt(-0.42, -0.32), pt(0.42, 0.2)), CornerRadius::same((size * 0.06) as u8), st, StrokeKind::Middle);
            p.line_segment([pt(0.0, 0.2), pt(0.0, 0.36)], st);
            p.line_segment([pt(-0.2, 0.38), pt(0.2, 0.38)], st);
        }
        "mem" => {
            p.circle_stroke(c, size * 0.13, st);
            for i in 0..8 {
                let t = i as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(t.cos(), t.sin());
                p.line_segment([c + d * size * 0.25, c + d * size * if i % 2 == 0 { 0.42 } else { 0.34 }], st);
            }
        }
        "files" => {
            p.add(Shape::closed_line(vec![pt(-0.42, -0.28), pt(-0.12, -0.28), pt(-0.03, -0.17), pt(0.42, -0.17), pt(0.42, 0.32), pt(-0.42, 0.32)], st));
        }
        "person" => {
            p.circle_stroke(pt(0.0, -0.17), size * 0.17, st);
            p.add(Shape::line(arc(0.0, 0.42, 0.34, std::f32::consts::PI * 1.08, std::f32::consts::PI * 1.92), st));
        }
        "clock" => {
            p.circle_stroke(c, size * 0.38, st);
            p.add(Shape::line(vec![pt(0.0, -0.2), pt(0.0, 0.0), pt(0.13, 0.09)], st));
        }
        "bell" => {
            let mut v = vec![pt(-0.3, 0.18)];
            v.extend(arc(0.0, -0.06, 0.24, std::f32::consts::PI, std::f32::consts::TAU));
            v.extend([pt(0.3, 0.18), pt(0.38, 0.26), pt(-0.38, 0.26), pt(-0.3, 0.18)]);
            v[1] = pt(-0.24, -0.06);
            p.add(Shape::line(v, st));
            p.add(Shape::line(arc(0.0, 0.3, 0.08, 0.0, std::f32::consts::PI), st));
        }
        "spark" => {
            let pts: Vec<_> = (0..8)
                .map(|i| {
                    let t = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
                    let r = if i % 2 == 0 { 0.4 } else { 0.12 };
                    pt(t.cos() * r, t.sin() * r)
                })
                .collect();
            p.add(Shape::closed_line(pts, st));
        }
        "sliders" => {
            for (y, k) in [(-0.2, 0.18), (0.2, -0.14)] {
                p.line_segment([pt(-0.38, y), pt(0.38, y)], st);
                p.circle_filled(pt(k, y), size * 0.075, color);
            }
        }
        _ => {
            p.line_segment([pt(-0.13, -0.42), pt(-0.13, -0.22)], st);
            p.line_segment([pt(0.13, -0.42), pt(0.13, -0.22)], st);
            p.add(Shape::line(vec![pt(-0.28, -0.22), pt(0.28, -0.22), pt(0.28, 0.0), pt(0.0, 0.22), pt(-0.28, 0.0), pt(-0.28, -0.22)], st));
            p.line_segment([pt(0.0, 0.22), pt(0.0, 0.42)], st);
        }
    }
}

/// Kolorowy kafelek z ikoną.
pub fn tile(ui: &Ui, rect: Rect, kind: &str, color: Color32) {
    let r = (rect.width() / 3.2) as u8;
    ui.painter().rect_filled(rect, CornerRadius::same(r), a(color, 0.09));
    ui.painter().rect_stroke(rect, CornerRadius::same(r), Stroke::new(1.0, a(color, 0.25)), StrokeKind::Inside);
    draw_icon(ui.painter(), rect.center(), rect.width() * 0.52, kind, color);
}

/// Kafel w galerii gotowców.
pub fn gallery_tile(ui: &mut Ui, glyph: &str, color: Color32, name: &str, sub: &str, w: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 128.0), Sense::click());
    let p = ui.painter();
    let hov = resp.hovered();
    p.rect_filled(rect, CornerRadius::same(20), if hov { SURFACE } else { Color32::from_rgb(10, 12, 20) });
    p.rect_stroke(rect, CornerRadius::same(20), Stroke::new(1.0, if hov { a(color, 0.45) } else { Color32::from_rgb(26, 31, 46) }), StrokeKind::Inside);
    tile(ui, Rect::from_min_size(rect.min + vec2(20.0, 20.0), vec2(40.0, 40.0)), glyph, color);
    let gn = galley(ui, name, FontId::proportional(15.0), TEXT);
    let gs = galley(ui, sub, FontId::proportional(12.0), FAINT);
    ui.painter().galley(pos2(rect.min.x + 20.0, rect.max.y - 20.0 - gs.size().y - 3.0 - gn.size().y), gn, TEXT);
    ui.painter().galley(pos2(rect.min.x + 20.0, rect.max.y - 20.0 - gs.size().y), gs, FAINT);
    pointer(resp)
}

/// Kula parowania Hue: pulsuje, gdy szuka / czeka na przycisk; świeci, gdy sparowane.
pub fn hue_orb(ui: &mut Ui, size: f32, state: &str, time: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let p = ui.painter();
    let c = rect.center();
    let core = size * 0.32;
    if matches!(state, "searching" | "waiting") {
        for k in 0..2 {
            let ph = ((time * 0.62) + k as f32 * 0.5).fract();
            p.circle_stroke(c, core * (0.85 + ph * 0.75), Stroke::new(2.0, a(AMBER, 0.9 * (1.0 - ph))));
        }
    }
    if state == "paired" {
        let br = 1.0 + 0.05 * (time * 2.0).sin();
        for i in 0..12 {
            let k = i as f32 / 12.0;
            p.circle_filled(c, core * br * (1.9 - k * 0.9), a(AMBER, 0.015 + k * 0.03));
        }
        for i in 0..18 {
            let k = i as f32 / 17.0;
            p.circle_filled(c - vec2(0.1, 0.12) * core * k, core * br * (1.0 - k * 0.85), lerp(AMBER, Color32::from_rgb(255, 238, 214), k));
        }
    } else {
        p.circle_filled(c, core, a(AMBER, if resp.hovered() { 0.16 } else { 0.08 }));
        p.circle_stroke(c, core, Stroke::new(1.0, a(AMBER, 0.45)));
    }
    let col = if state == "paired" { Color32::from_rgb(58, 34, 0) } else { AMBER };
    draw_icon(ui.painter(), c, core * 0.95, "hue", col);
    pointer(resp)
}

/// Strzałka "wstecz".
pub fn back_button(ui: &mut Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let hov = resp.hovered();
    ui.painter().circle_stroke(rect.center(), 17.5, Stroke::new(1.0, if hov { LINE } else { LINE_SOFT }));
    let c = rect.center();
    let col = if hov { TEXT } else { DIM };
    ui.painter().line_segment([c + vec2(3.0, -6.0), c + vec2(-3.0, 0.0)], Stroke::new(1.8, col));
    ui.painter().line_segment([c + vec2(-3.0, 0.0), c + vec2(3.0, 6.0)], Stroke::new(1.8, col));
    pointer(resp)
}

// ---------------------------------------------------------------- nawigacja i strony (redesign)

/// Klawisz narysowany jak klawisz (grubsza dolna krawędź). `on` = wybrany w edycji.
pub fn keycap(ui: &mut Ui, label: &str, on: bool, clickable: bool) -> Response {
    // strzałek i „−” nie ma w Consolas — wtedy Segoe, większe
    let font = if label.is_ascii() { FontId::monospace(12.0) } else { FontId::proportional(14.0) };
    let g = galley(ui, label, font.clone(), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2((g.size().x + 18.0).max(34.0), 30.0), if clickable { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let hov = clickable && resp.hovered();
    let edge = if on { a(ACCENT, 0.6) } else if hov { Color32::from_rgb(58, 66, 92) } else { Color32::from_rgb(42, 49, 70) };
    p.rect_filled(rect, CornerRadius::same(7), edge);
    let top = Rect::from_min_max(rect.min + vec2(1.0, 1.0), rect.max - vec2(1.0, 3.0));
    p.rect_filled(top, CornerRadius::same(6), if on { Color32::from_rgb(16, 34, 44) } else { Color32::from_rgb(14, 17, 27) });
    let col = if on { TEXT } else { Color32::from_rgb(207, 247, 255) };
    let g = galley(ui, label, font, col);
    ui.painter().galley(top.center() - g.size() / 2.0, g, col);
    if clickable { pointer(resp) } else { resp }
}

/// Fraza szybkiej akcji: fioletowa pigułka z cudzysłowem.
pub fn phrase(ui: &mut Ui, text: &str) {
    let s = format!("„{text}”");
    let col = Color32::from_rgb(220, 208, 255);
    let g = galley(ui, &s, FontId::proportional(12.5), col);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(14), a(VIOLET, 0.09));
    ui.painter().rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, a(VIOLET, 0.3)), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, col);
}

/// Mała okrągła ikonka-akcja w wierszu: ołówek („edit”) albo ✕ („remove”).
pub fn row_icon(ui: &mut Ui, kind: &str, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let hov = resp.hovered();
    let c = rect.center();
    if hov {
        ui.painter().circle_filled(c, 16.0, Color32::from_rgb(18, 22, 34));
    }
    let col = if hov {
        if kind == "remove" { RED } else { TEXT }
    } else {
        FAINT
    };
    let st = Stroke::new(1.6, col);
    let p = ui.painter();
    if kind == "remove" {
        let d = 4.5;
        p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], st);
        p.line_segment([c + vec2(d, -d), c + vec2(-d, d)], st);
    } else {
        let a0 = c + vec2(-6.0, 6.0);
        let b0 = c + vec2(5.0, -5.0);
        let n = vec2(2.2, 2.2);
        p.line_segment([a0 + vec2(n.x, 0.0), b0 + vec2(n.x, 0.0)], st);
        p.line_segment([a0 + vec2(0.0, -n.y), b0 + vec2(0.0, -n.y)], st);
        p.line_segment([a0, a0 + vec2(n.x, 0.0)], st);
        p.line_segment([a0, a0 + vec2(0.0, -n.y)], st);
    }
    pointer(resp).on_hover_text(tip)
}

/// Czterorożna gwiazdka (iskra) — znaku ✦ nie ma w czcionkach systemu.
pub fn spark(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32) {
    let pts: Vec<_> = (0..8)
        .map(|i| {
            let t = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
            let rr = if i % 2 == 0 { r } else { r * 0.27 };
            c + vec2(t.cos() * rr, t.sin() * rr)
        })
        .collect();
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}
