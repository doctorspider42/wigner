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

/// Pole wieloliniowe w tym samym stylu co `field` (profil w oknie „Kontekst”).
pub fn area_field(ui: &mut Ui, label: &str, text: &mut String, rows: usize, hint: &str) -> Response {
    ui.label(RichText::new(label).size(12.0).color(DIM));
    egui::Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(text)
                    .frame(egui::Frame::new())
                    .font(FontId::proportional(14.0))
                    .text_color(TEXT)
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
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

/// Wiersz listy integracji.
pub fn list_row(ui: &mut Ui, glyph: &str, color: Color32, name: &str, sub: &str, dot: Color32, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
    let p = ui.painter();
    if selected || resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(16), if selected { SURFACE } else { a(SURFACE, 0.6) });
    }
    if selected {
        p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, LINE), StrokeKind::Inside);
    }
    tile(ui, Rect::from_min_size(pos2(rect.min.x + 10.0, rect.center().y - 18.0), vec2(36.0, 36.0)), glyph, color);
    let gn = galley(ui, name, FontId::proportional(14.0), TEXT);
    let max = rect.width() - 86.0;
    let gs = ui.painter().layout(sub.to_owned(), FontId::proportional(12.0), FAINT, max);
    let x = rect.min.x + 58.0;
    ui.painter().galley(pos2(x, rect.center().y - gn.size().y + 1.0), gn, TEXT);
    ui.painter().galley(pos2(x, rect.center().y + 2.0), gs, FAINT);
    let c = pos2(rect.max.x - 16.0, rect.center().y);
    ui.painter().circle_filled(c, 7.0, a(dot, 0.15));
    ui.painter().circle_filled(c, 3.5, dot);
    pointer(resp)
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

/// Przycisk "+ dodaj integrację".
pub fn add_pill(ui: &mut Ui, label: &str, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let hov = resp.hovered() || active;
    let p = ui.painter();
    if active {
        p.rect_filled(rect, CornerRadius::same(22), a(ACCENT, 0.07));
    }
    p.rect_stroke(rect, CornerRadius::same(22), Stroke::new(1.0, if hov { a(ACCENT, 0.5) } else { LINE }), StrokeKind::Inside);
    let col = if hov { TEXT } else { DIM };
    let g = galley(ui, &format!("+   {label}"), FontId::proportional(13.0), col);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, col);
    pointer(resp)
}

/// Duży tytuł (cienki).
pub fn title(ui: &mut Ui, text: &str, size: f32) {
    ui.label(RichText::new(text).font(light(size)).color(TEXT));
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

/// Pozycja paska nawigacji: ikona, nazwa, opcjonalna plakietka (np. „42 min”). `compact` = same ikony.
pub fn nav_item(ui: &mut Ui, icon: &str, label: &str, on: bool, badge: Option<(&str, Color32, bool)>, compact: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if compact { 46.0 } else { 40.0 }), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(12), Color32::from_rgb(15, 18, 32));
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, Color32::from_rgb(28, 34, 52)), StrokeKind::Inside);
    } else if hov {
        p.rect_filled(rect, CornerRadius::same(12), Color32::from_rgb(11, 13, 21));
    }
    let ic = if compact { rect.center() } else { pos2(rect.min.x + 22.0, rect.center().y) };
    let icol = if on { ACCENT } else if hov { DIM } else { Color32::from_rgb(94, 102, 128) };
    if on {
        p.circle_filled(ic, 13.0, a(ACCENT, 0.06));
    }
    draw_icon(p, ic, 20.0, icon, icol);
    if !compact {
        let col = if on { TEXT } else if hov { TEXT2 } else { Color32::from_rgb(138, 146, 168) };
        let g = galley(ui, label, FontId::proportional(13.5), col);
        ui.painter().galley(pos2(rect.min.x + 44.0, rect.center().y - g.size().y / 2.0), g, col);
    }
    if let Some((text, col, pill)) = badge {
        if compact {
            ui.painter().circle_filled(rect.center() + vec2(12.0, -10.0), 3.5, col);
        } else {
            let g = galley(ui, text, FontId::monospace(10.5), col);
            let extra = if pill { 16.0 } else { 0.0 };
            let r = Rect::from_min_size(pos2(rect.max.x - 12.0 - g.size().x - extra, rect.center().y - 10.0), vec2(g.size().x + extra, 20.0));
            if pill {
                ui.painter().rect_filled(r, CornerRadius::same(10), a(col, 0.14));
            }
            ui.painter().galley(r.center() - g.size() / 2.0, g, col);
        }
    }
    let resp = if compact { resp.on_hover_text(label) } else { resp };
    pointer(resp)
}

/// Karta z wierszami ustawień (tło, ramka, zaokrąglenie). Wiersze rysuje `setting_row`.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(9, 11, 18))
        .stroke(Stroke::new(1.0, Color32::from_rgb(20, 24, 38)))
        .corner_radius(CornerRadius::same(18))
}

fn switch_shape(ui: &Ui, t: Rect, on: bool) {
    let p = ui.painter();
    p.rect_filled(t, CornerRadius::same(13), if on { a(ACCENT, 0.17) } else { Color32::from_rgb(15, 19, 32) });
    p.rect_stroke(t, CornerRadius::same(13), Stroke::new(1.0, if on { a(ACCENT, 0.55) } else { Color32::from_rgb(42, 48, 69) }), StrokeKind::Inside);
    let kx = if on { t.max.x - 13.0 } else { t.min.x + 13.0 };
    if on {
        p.circle_filled(pos2(kx, t.center().y), 12.0, a(ACCENT, 0.15));
    }
    p.circle_filled(pos2(kx, t.center().y), 8.5, if on { ACCENT } else { Color32::from_rgb(90, 98, 120) });
}

/// Wiersz karty: tytuł + opis po lewej, przełącznik po prawej; klik w cały wiersz przełącza.
pub fn setting_row(ui: &mut Ui, title: &str, desc: &str, on: bool, first: bool) -> Response {
    let w = ui.available_width();
    let text_w = (w - 36.0 - 64.0).max(80.0);
    let gt = ui.painter().layout(title.to_owned(), FontId::proportional(14.0), TEXT, text_w);
    let gd = ui.painter().layout(desc.to_owned(), FontId::proportional(12.5), FAINT, text_w);
    let h = 16.0 + gt.size().y + if desc.is_empty() { 0.0 } else { 3.0 + gd.size().y } + 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if !first {
        ui.painter().line_segment([pos2(rect.min.x, rect.min.y), pos2(rect.max.x, rect.min.y)], Stroke::new(1.0, Color32::from_rgb(17, 20, 31)));
    }
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(16), Color32::from_rgb(11, 13, 22));
    }
    let x = rect.min.x + 18.0;
    let y0 = rect.min.y + 16.0;
    let th = gt.size().y;
    ui.painter().galley(pos2(x, y0), gt, TEXT);
    if !desc.is_empty() {
        ui.painter().galley(pos2(x, y0 + th + 3.0), gd, FAINT);
    }
    switch_shape(ui, Rect::from_min_size(pos2(rect.max.x - 18.0 - 46.0, y0 - 2.0), vec2(46.0, 26.0)), on);
    pointer(resp)
}

/// Mniejsza pigułka z segmentami (szybkie wybory w Personalizacji). Zwraca kliknięty indeks.
pub fn segmented_sm(ui: &mut Ui, id: &str, labels: &[&str], selected: usize) -> Option<usize> {
    let font = FontId::proportional(12.5);
    let ws: Vec<f32> = labels.iter().map(|l| galley(ui, l, font.clone(), TEXT).size().x + 24.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(ws.iter().sum::<f32>() + 6.0, 38.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(19), Color32::from_rgb(12, 14, 22));
    let mut x = rect.min.x + 3.0;
    let mut out = None;
    for (i, w) in ws.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(*w, 32.0));
        x += w;
        let on = i == selected;
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        if on {
            ui.painter().rect_filled(r, CornerRadius::same(16), TEXT);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(16), Color32::from_rgb(20, 24, 36));
        }
        let col = if on { BG } else if resp.hovered() { TEXT } else { Color32::from_rgb(138, 146, 168) };
        let g = galley(ui, labels[i], font.clone(), col);
        ui.painter().galley(r.center() - g.size() / 2.0, g, col);
        if !on && pointer(resp).clicked() {
            out = Some(i);
        }
    }
    out
}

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

/// Mały przycisk obrysowany (np. „+15 min”). `color` = kolor tekstu i ramki.
pub fn ghost(ui: &mut Ui, label: &str, color: Color32) -> Response {
    let g = galley(ui, label, FontId::proportional(12.5), color);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 30.0, 34.0), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.painter().rect_filled(rect, CornerRadius::same(17), a(color, 0.06));
    }
    ui.painter().rect_stroke(rect, CornerRadius::same(17), Stroke::new(1.0, if hov { a(color, 0.7) } else { a(color, 0.28) }), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    pointer(resp)
}

/// Mały biały przycisk (główna akcja w wierszu): „Ustaw”, „Zapisz akcję”.
pub fn primary_sm(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let col = if enabled { BG } else { Color32::from_rgb(94, 102, 128) };
    let g = galley(ui, label, FontId::proportional(13.0), col);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 40.0, 38.0), if enabled { Sense::click() } else { Sense::hover() });
    let hov = enabled && resp.hovered();
    let fill = if !enabled { Color32::from_rgb(26, 31, 46) } else if hov { Color32::WHITE } else { TEXT };
    ui.painter().rect_filled(rect, CornerRadius::same(19), fill);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, col);
    if enabled { pointer(resp) } else { resp }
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

/// Nagłówek strony: duży cienki tytuł + jedna linijka opisu.
pub fn page_header(ui: &mut Ui, title_text: &str, subtitle: &str) {
    ui.label(RichText::new(title_text).font(light(32.0)).color(TEXT));
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(subtitle).size(13.5).color(FAINT)).wrap());
}
