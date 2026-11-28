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
const MALE: Color32 = Color32::from_rgb(127, 168, 255);
const FEMALE: Color32 = Color32::from_rgb(229, 139, 255);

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

/// Tekst do wyboru (model): wybrany świeci akcentem.
pub fn text_choice(ui: &mut Ui, label: &str, on: bool) -> Response {
    let font = FontId::proportional(13.5);
    let g = galley(ui, label, font, TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 40.0), Sense::click());
    let col = if on { ACCENT } else if resp.hovered() { TEXT } else { FAINT };
    if on {
        ui.painter().circle_filled(pos2(rect.center().x, rect.max.y - 5.0), 2.0, ACCENT);
    }
    let g = galley(ui, label, FontId::proportional(13.5), col);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, col);
    pointer(resp)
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

/// Żeton serwera MCP: kropka stanu + nazwa.
pub fn dot_chip(ui: &mut Ui, name: &str, on: bool, dot: Color32, clickable: bool) -> Response {
    let gw = galley(ui, name, FontId::proportional(13.0), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(12.0 + 7.0 + 8.0 + gw.size().x + 14.0, 36.0), if clickable { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(18), a(GREEN, 0.07));
    }
    let hov = clickable && resp.hovered();
    p.rect_stroke(rect, CornerRadius::same(18), Stroke::new(1.0, if on { a(GREEN, 0.38) } else if hov { LINE } else { LINE_SOFT }), StrokeKind::Inside);
    let c = pos2(rect.min.x + 15.5, rect.center().y);
    if on {
        p.circle_filled(c, 6.0, a(dot, 0.18));
    }
    p.circle_filled(c, 3.2, dot);
    let col = if on { TEXT } else { FAINT };
    let gw = galley(ui, name, FontId::proportional(13.0), col);
    ui.painter().galley(pos2(rect.min.x + 27.0, rect.center().y - gw.size().y / 2.0), gw, col);
    if clickable { pointer(resp) } else { resp }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Plus,
    Refresh,
    Corner,
    Reset,
}

/// Okrągły przycisk z ikoną. `solid` = biały (główna akcja).
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, solid: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let p = ui.painter();
    let c = rect.center();
    let hov = resp.hovered();
    let fg = if solid {
        for (r, k) in [(size * 0.75, 0.06), (size * 0.62, 0.1)] {
            p.circle_filled(c, r, a(ACCENT, k));
        }
        p.circle_filled(c, size / 2.0, if hov { Color32::WHITE } else { TEXT });
        BG
    } else {
        if hov {
            p.circle_filled(c, size / 2.0, SURFACE);
        }
        if hov { TEXT } else { FAINT }
    };
    let s = size * 0.2;
    let st = Stroke::new(if solid { 2.2 } else { 1.6 }, fg);
    match icon {
        Icon::Play => {
            let pts = vec![c + vec2(-s * 0.7, -s), c + vec2(s * 1.05, 0.0), c + vec2(-s * 0.7, s)];
            p.add(Shape::convex_polygon(pts, fg, Stroke::NONE));
        }
        Icon::Plus => {
            p.line_segment([c - vec2(s, 0.0), c + vec2(s, 0.0)], st);
            p.line_segment([c - vec2(0.0, s), c + vec2(0.0, s)], st);
        }
        Icon::Refresh | Icon::Reset => {
            let r = s * 1.05;
            let n = 18;
            let (from, to) = if matches!(icon, Icon::Refresh) { (0.5f32, 5.6f32) } else { (-0.8f32, 4.3f32) };
            let pts: Vec<_> = (0..=n).map(|i| {
                let t = from + (to - from) * i as f32 / n as f32;
                c + vec2(t.cos() * r, t.sin() * r)
            }).collect();
            let end = *pts.last().unwrap();
            p.add(Shape::line(pts, st));
            let tang = vec2(-(to).sin(), (to).cos());
            p.line_segment([end, end - tang * 4.0 + vec2(tang.y, -tang.x) * 3.0], st);
        }
        Icon::Corner => {
            let d = s * 0.85;
            p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], st);
            p.line_segment([c + vec2(d, d), c + vec2(d, -d * 0.1)], st);
            p.line_segment([c + vec2(d, d), c + vec2(-d * 0.1, d)], st);
        }
    }
    pointer(resp)
}

/// Rząd kropek-głosów (M = niebieskie, F = różowe). Zwraca kliknięty głos.
pub fn voice_dots(ui: &mut Ui, voices: &[String], current: &str) -> Option<String> {
    let mut out = None;
    for v in voices {
        let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 40.0), Sense::click());
        let on = v == current;
        let c = rect.center();
        let col = if v.starts_with('M') { MALE } else { FEMALE };
        let p = ui.painter();
        if on {
            for (r, k) in [(20.0, 0.05), (16.0, 0.1)] {
                p.circle_filled(c, r, a(ACCENT, k));
            }
            p.circle_stroke(c, 13.5, Stroke::new(1.2, ACCENT));
            p.circle_filled(c, 10.0, ACCENT);
        } else {
            p.circle_filled(c, if resp.hovered() { 8.0 } else { 7.0 }, a(col, if resp.hovered() { 0.8 } else { 0.42 }));
        }
        let label = format!("{v} · {}", if v.starts_with('M') { "męski" } else { "żeński" });
        if pointer(resp).on_hover_text(label).clicked() && !on {
            out = Some(v.clone());
        }
    }
    out
}

/// Cienki suwak: słowo z lewej, wartość z prawej. `norm`/`denorm` mapują wartość ↔ 0..1.
pub fn slider(ui: &mut Ui, id: &str, label: &str, t: &mut f32, value_text: &str) -> Response {
    let w = ui.available_width().max(160.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click_and_drag());
    let resp = pointer(resp);
    let x0 = rect.min.x + 72.0;
    let x1 = rect.max.x - 56.0;
    if (resp.dragged() || resp.clicked()) && let Some(p) = resp.interact_pointer_pos() {
        *t = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
    }
    let _ = id;
    let p = ui.painter();
    let y = rect.center().y;
    let gl = galley(ui, label, FontId::proportional(13.0), DIM);
    p.galley(pos2(rect.min.x, y - gl.size().y / 2.0), gl, DIM);
    let gv = galley(ui, value_text, FontId::monospace(12.0), FAINT);
    p.galley(pos2(rect.max.x - gv.size().x, y - gv.size().y / 2.0), gv, FAINT);
    p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(2.0, Color32::from_rgb(35, 40, 56)));
    let tx = x0 + *t * (x1 - x0);
    p.line_segment([pos2(x0, y), pos2(tx, y)], Stroke::new(2.0, a(ACCENT, 0.55)));
    let hot = resp.hovered() || resp.dragged();
    for (r, k) in [(13.0, 0.06), (10.0, 0.14)] {
        p.circle_filled(pos2(tx, y), r, a(ACCENT, if hot { k * 1.8 } else { k }));
    }
    p.circle_filled(pos2(tx, y), 7.0, TEXT);
    resp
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

/// Ramka pola w kształcie pigułki (wiersz dodawania przypomnienia).
pub fn pill_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(23))
        .inner_margin(egui::Margin { left: 16, right: 5, top: 5, bottom: 5 })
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
