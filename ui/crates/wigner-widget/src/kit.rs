//! Klocki okna ustawień (projekt: kanwa „Wigner — redesign preferencji”): mało tekstu, dużo ikon.
//! Ikony w siatce 24×24 jak w projekcie, kafelki z przełącznikiem, segmenty na całą szerokość,
//! pokrętła, suwaki z ikoną, pasek sekcji. Kolory z `look`.

use eframe::egui::{self, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::look::{ACCENT, BG, FAINT, TEXT, TEXT2, VIOLET};

pub const CARD: Color32 = Color32::from_rgb(11, 13, 21);
pub const CARD_LINE: Color32 = Color32::from_rgb(23, 27, 40);
pub const WELL: Color32 = Color32::from_rgb(14, 17, 27);
pub const DEEP: Color32 = Color32::from_rgb(7, 8, 13);
pub const ICON_BG: Color32 = Color32::from_rgb(20, 24, 38);
pub const SOFT: Color32 = Color32::from_rgb(140, 148, 170);
pub const LABEL: Color32 = Color32::from_rgb(154, 162, 184);
pub const MUTED: Color32 = Color32::from_rgb(122, 130, 151);
pub const TRACK: Color32 = Color32::from_rgb(35, 40, 56);

pub fn a(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (k.clamp(0.0, 1.0) * 255.0) as u8)
}

fn hand(r: Response) -> Response {
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn text(ui: &Ui, s: &str, size: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(s.to_owned(), FontId::proportional(size), color)
}

// ---------------------------------------------------------------- ikony

enum P {
    /// łamana
    L(&'static [(f32, f32)]),
    /// zamknięta łamana
    Z(&'static [(f32, f32)]),
    /// okrąg (cx, cy, r)
    C(f32, f32, f32),
    /// zaokrąglony prostokąt (x, y, w, h, r)
    R(f32, f32, f32, f32, f32),
    /// łuk (cx, cy, r, od°, do°) — 0° = w prawo, rośnie zgodnie z zegarem
    A(f32, f32, f32, f32, f32),
    /// wypełniony wielokąt
    F(&'static [(f32, f32)]),
    /// kropka (cx, cy, r)
    D(f32, f32, f32),
}

fn shapes(kind: &str) -> &'static [P] {
    use P::*;
    match kind {
        "spark" => &[Z(&[(12.0, 3.0), (13.8, 8.2), (19.0, 10.0), (13.8, 11.8), (12.0, 17.0), (10.2, 11.8), (5.0, 10.0), (10.2, 8.2)]),
                     Z(&[(19.0, 17.0), (19.7, 19.0), (21.7, 19.7), (19.7, 20.4), (19.0, 22.4), (18.3, 20.4), (16.3, 19.7), (18.3, 19.0)])],
        "mic" => &[R(9.0, 3.0, 6.0, 11.0, 3.0), A(12.0, 11.0, 7.0, 0.0, 180.0), L(&[(12.0, 18.0), (12.0, 21.0)])],
        "person" => &[C(12.0, 8.0, 4.0), A(12.0, 21.0, 8.0, 180.0, 360.0)],
        "clock" => &[C(12.0, 12.0, 9.0), L(&[(12.0, 7.0), (12.0, 12.0), (15.0, 14.0)])],
        "bell" => &[L(&[(6.0, 16.0), (6.0, 11.0)]), A(12.0, 11.0, 6.0, 180.0, 360.0), L(&[(18.0, 11.0), (18.0, 16.0), (20.0, 18.0), (4.0, 18.0), (6.0, 16.0)]), L(&[(10.0, 21.0), (14.0, 21.0)])],
        "tasks" => &[L(&[(10.0, 6.0), (20.0, 6.0)]), L(&[(10.0, 12.0), (20.0, 12.0)]), L(&[(10.0, 18.0), (20.0, 18.0)]),
                     L(&[(4.0, 6.0), (5.5, 7.5), (8.0, 5.0)]), L(&[(4.0, 12.0), (5.5, 13.5), (8.0, 11.0)]), L(&[(4.0, 18.0), (5.5, 19.5), (8.0, 17.0)])],
        "plug" => &[L(&[(9.0, 2.0), (9.0, 8.0)]), L(&[(15.0, 2.0), (15.0, 8.0)]), L(&[(6.0, 8.0), (18.0, 8.0), (18.0, 12.0)]), A(12.0, 12.0, 6.0, 0.0, 180.0), L(&[(6.0, 12.0), (6.0, 8.0)]), L(&[(12.0, 18.0), (12.0, 22.0)])],
        "look" => &[C(12.0, 12.0, 9.0), C(12.0, 12.0, 3.5), L(&[(12.0, 3.0), (12.0, 5.0)]), L(&[(12.0, 19.0), (12.0, 21.0)]), L(&[(3.0, 12.0), (5.0, 12.0)]), L(&[(19.0, 12.0), (21.0, 12.0)])],
        "sliders" => &[L(&[(4.0, 6.0), (13.0, 6.0)]), L(&[(17.0, 6.0), (20.0, 6.0)]), L(&[(4.0, 12.0), (7.0, 12.0)]), L(&[(11.0, 12.0), (20.0, 12.0)]),
                       L(&[(4.0, 18.0), (15.0, 18.0)]), L(&[(19.0, 18.0), (20.0, 18.0)]), C(15.0, 6.0, 2.0), C(9.0, 12.0, 2.0), C(17.0, 18.0, 2.0)],
        "wave" => &[L(&[(3.0, 12.0), (5.0, 12.0)]), L(&[(7.0, 8.0), (7.0, 16.0)]), L(&[(11.0, 5.0), (11.0, 19.0)]), L(&[(15.0, 8.0), (15.0, 16.0)]), L(&[(19.0, 11.0), (19.0, 13.0)])],
        "chat" => &[Z(&[(4.0, 5.0), (20.0, 5.0), (20.0, 16.0), (9.0, 16.0), (4.0, 20.0)])],
        "zap" => &[Z(&[(13.0, 2.0), (4.0, 14.0), (11.0, 14.0), (10.0, 22.0), (19.0, 10.0), (12.0, 10.0)])],
        "frame" => &[L(&[(4.0, 8.0), (4.0, 4.0), (8.0, 4.0)]), L(&[(16.0, 4.0), (20.0, 4.0), (20.0, 8.0)]), L(&[(20.0, 16.0), (20.0, 20.0), (16.0, 20.0)]), L(&[(8.0, 20.0), (4.0, 20.0), (4.0, 16.0)])],
        "cursor" => &[Z(&[(5.0, 3.0), (19.0, 10.0), (13.0, 12.0), (11.0, 18.0)])],
        "globe" => &[C(12.0, 12.0, 9.0), L(&[(3.0, 12.0), (21.0, 12.0)]), A(4.0, 12.0, 12.7, -45.0, 45.0), A(20.0, 12.0, 12.7, 135.0, 225.0)],
        "terminal" => &[R(3.0, 4.0, 18.0, 16.0, 2.0), L(&[(7.0, 9.0), (10.0, 12.0), (7.0, 15.0)]), L(&[(13.0, 15.0), (17.0, 15.0)])],
        "speaker" => &[Z(&[(4.0, 9.0), (8.0, 9.0), (13.0, 5.0), (13.0, 19.0), (8.0, 15.0), (4.0, 15.0)]), A(14.0, 12.0, 4.0, -50.0, 50.0), A(13.0, 12.0, 8.0, -50.0, 50.0)],
        "mute" => &[Z(&[(4.0, 9.0), (8.0, 9.0), (13.0, 5.0), (13.0, 19.0), (8.0, 15.0), (4.0, 15.0)]), L(&[(16.0, 9.0), (22.0, 15.0)]), L(&[(22.0, 9.0), (16.0, 15.0)])],
        "headphones" => &[L(&[(4.0, 15.0), (4.0, 12.0)]), A(12.0, 12.0, 8.0, 180.0, 360.0), L(&[(20.0, 12.0), (20.0, 15.0)]), R(3.0, 14.0, 4.0, 6.0, 1.5), R(17.0, 14.0, 4.0, 6.0, 1.5)],
        "monitor" => &[R(3.0, 4.0, 18.0, 12.0, 2.0), L(&[(8.0, 20.0), (16.0, 20.0)]), L(&[(12.0, 16.0), (12.0, 20.0)])],
        "tv" => &[R(2.0, 5.0, 20.0, 13.0, 2.0), L(&[(8.0, 21.0), (16.0, 21.0)]), L(&[(5.0, 2.0), (8.0, 5.0)]), L(&[(19.0, 2.0), (16.0, 5.0)])],
        "gauge" => &[A(12.0, 18.0, 9.0, 180.0, 360.0), L(&[(12.0, 14.0), (16.0, 9.0)])],
        "star" => &[Z(&[(12.0, 3.0), (14.6, 8.6), (20.6, 9.3), (16.1, 13.4), (17.3, 19.4), (12.0, 16.5), (6.7, 19.4), (7.9, 13.4), (3.4, 9.3), (9.4, 8.6)])],
        "bulb" => &[L(&[(9.0, 18.0), (15.0, 18.0)]), L(&[(10.0, 21.0), (14.0, 21.0)]), L(&[(8.5, 16.0), (15.5, 16.0)]), L(&[(8.5, 16.0), (8.5, 13.9)]), L(&[(15.5, 16.0), (15.5, 13.9)]), A(12.0, 9.0, 6.0, 135.0, 405.0)],
        "eye" => &[A(12.0, 19.0, 11.4, 218.0, 322.0), A(12.0, 5.0, 11.4, 38.0, 142.0), C(12.0, 12.0, 3.0)],
        "eye_off" => &[A(12.0, 19.0, 11.4, 218.0, 322.0), A(12.0, 5.0, 11.4, 38.0, 142.0), L(&[(4.0, 4.0), (20.0, 20.0)])],
        "pin" => &[L(&[(12.0, 17.0), (12.0, 22.0)]), Z(&[(8.0, 3.0), (16.0, 3.0), (15.0, 9.0), (18.0, 13.0), (6.0, 13.0), (9.0, 9.0)])],
        "lock" => &[R(5.0, 11.0, 14.0, 10.0, 2.0), L(&[(8.0, 11.0), (8.0, 8.0)]), A(12.0, 8.0, 4.0, 180.0, 360.0), L(&[(16.0, 8.0), (16.0, 11.0)])],
        "captions" => &[R(3.0, 5.0, 18.0, 14.0, 2.0), L(&[(7.0, 13.0), (11.0, 13.0)]), L(&[(13.0, 13.0), (17.0, 13.0)]), L(&[(7.0, 16.0), (17.0, 16.0)])],
        "layers" => &[Z(&[(12.0, 3.0), (21.0, 8.0), (12.0, 13.0), (3.0, 8.0)]), L(&[(3.0, 13.0), (12.0, 18.0), (21.0, 13.0)])],
        "check" => &[L(&[(5.0, 12.0), (10.0, 17.0), (19.0, 7.0)])],
        "plus" => &[L(&[(12.0, 5.0), (12.0, 19.0)]), L(&[(5.0, 12.0), (19.0, 12.0)])],
        "x" => &[L(&[(6.0, 6.0), (18.0, 18.0)]), L(&[(18.0, 6.0), (6.0, 18.0)])],
        "edit" => &[Z(&[(4.0, 20.0), (8.0, 20.0), (19.0, 9.0), (15.0, 5.0), (4.0, 16.0)])],
        "trash" => &[L(&[(4.0, 7.0), (20.0, 7.0)]), L(&[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)]), Z(&[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)])],
        "search" => &[C(11.0, 11.0, 7.0), L(&[(20.0, 20.0), (16.0, 16.0)])],
        "repeat" => &[L(&[(17.0, 2.0), (21.0, 6.0), (17.0, 10.0)]), L(&[(3.0, 11.0), (3.0, 9.0), (6.0, 6.0), (21.0, 6.0)]), L(&[(7.0, 22.0), (3.0, 18.0), (7.0, 14.0)]), L(&[(21.0, 13.0), (21.0, 15.0), (18.0, 18.0), (3.0, 18.0)])],
        "refresh" => &[A(12.0, 12.0, 8.0, -40.0, 270.0), L(&[(20.0, 3.5), (20.0, 8.6), (15.4, 8.6)])],
        "reset" => &[A(12.0, 12.0, 8.0, -90.0, 220.0), L(&[(4.0, 3.5), (4.0, 8.6), (8.6, 8.6)])],
        "corner" => &[L(&[(14.0, 20.0), (20.0, 20.0), (20.0, 14.0)]), L(&[(20.0, 20.0), (13.0, 13.0)]), L(&[(4.0, 10.0), (4.0, 4.0), (10.0, 4.0)])],
        "timer" => &[C(12.0, 13.0, 8.0), L(&[(12.0, 9.0), (12.0, 13.0), (14.0, 15.0)]), L(&[(9.0, 2.0), (15.0, 2.0)])],
        "shield" => &[Z(&[(12.0, 3.0), (20.0, 6.0), (20.0, 12.0), (16.0, 19.0), (12.0, 21.0), (8.0, 19.0), (4.0, 12.0), (4.0, 6.0)]), L(&[(9.0, 12.0), (11.0, 14.0), (15.0, 10.0)])],
        "disk" => &[A(12.0, 6.0, 8.0, 0.0, 360.0), L(&[(4.0, 6.0), (4.0, 18.0)]), L(&[(20.0, 6.0), (20.0, 18.0)]), A(12.0, 18.0, 8.0, 0.0, 180.0)],
        "download" => &[L(&[(12.0, 4.0), (12.0, 15.0)]), L(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]), L(&[(5.0, 20.0), (19.0, 20.0)])],
        "maximize" => &[L(&[(15.0, 3.0), (21.0, 3.0), (21.0, 9.0)]), L(&[(9.0, 21.0), (3.0, 21.0), (3.0, 15.0)]), L(&[(21.0, 3.0), (14.0, 10.0)]), L(&[(3.0, 21.0), (10.0, 14.0)])],
        "dots" => &[D(6.0, 6.0, 1.6), D(18.0, 7.0, 1.6), D(12.0, 12.0, 1.6), D(7.0, 18.0, 1.6), D(17.0, 17.0, 1.6)],
        "sun" => &[C(12.0, 12.0, 4.0), L(&[(12.0, 2.0), (12.0, 4.0)]), L(&[(12.0, 20.0), (12.0, 22.0)]), L(&[(2.0, 12.0), (4.0, 12.0)]), L(&[(20.0, 12.0), (22.0, 12.0)]),
                   L(&[(5.0, 5.0), (6.4, 6.4)]), L(&[(17.6, 17.6), (19.0, 19.0)]), L(&[(5.0, 19.0), (6.4, 17.6)]), L(&[(17.6, 6.4), (19.0, 5.0)])],
        "trail" => &[L(&[(3.0, 8.0), (12.0, 8.0)]), L(&[(3.0, 12.0), (16.0, 12.0)]), L(&[(3.0, 16.0), (10.0, 16.0)]), C(19.0, 12.0, 2.0)],
        "rotate" => &[A(12.0, 12.0, 8.0, -90.0, 225.0), L(&[(20.0, 3.5), (20.0, 8.6), (15.4, 8.6)])],
        "home" => &[L(&[(3.0, 11.0), (12.0, 4.0), (21.0, 11.0)]), L(&[(5.0, 10.0), (5.0, 20.0), (19.0, 20.0), (19.0, 10.0)]), L(&[(10.0, 20.0), (10.0, 15.0), (14.0, 15.0), (14.0, 20.0)])],
        "folder" => &[Z(&[(3.0, 6.0), (9.0, 6.0), (11.0, 8.0), (21.0, 8.0), (21.0, 19.0), (3.0, 19.0)])],
        "code" => &[L(&[(8.0, 8.0), (4.0, 12.0), (8.0, 16.0)]), L(&[(16.0, 8.0), (20.0, 12.0), (16.0, 16.0)]), L(&[(14.0, 5.0), (10.0, 19.0)])],
        "chart" => &[L(&[(3.0, 3.0), (3.0, 21.0), (21.0, 21.0)]), L(&[(7.0, 15.0), (11.0, 11.0), (14.0, 14.0), (19.0, 8.0)])],
        "play" => &[F(&[(8.0, 5.0), (19.0, 12.0), (8.0, 19.0)])],
        "stop" => &[R(6.0, 6.0, 12.0, 12.0, 2.0)],
        "arrow" => &[L(&[(5.0, 12.0), (19.0, 12.0)]), L(&[(13.0, 6.0), (19.0, 12.0), (13.0, 18.0)])],
        "file" => &[Z(&[(6.0, 3.0), (14.0, 3.0), (18.0, 7.0), (18.0, 21.0), (6.0, 21.0)]), L(&[(14.0, 3.0), (14.0, 7.0), (18.0, 7.0)])],
        "columns" => &[R(3.0, 4.0, 18.0, 16.0, 2.0), L(&[(9.0, 4.0), (9.0, 20.0)]), L(&[(15.0, 4.0), (15.0, 20.0)])],
        "gpu" => &[R(4.0, 6.0, 16.0, 12.0, 2.0), R(8.0, 10.0, 3.0, 4.0, 0.0), L(&[(14.0, 10.0), (16.0, 10.0)]), L(&[(14.0, 14.0), (16.0, 14.0)])],
        "film" => &[R(3.0, 5.0, 18.0, 14.0, 2.0), F(&[(10.0, 9.0), (15.0, 12.0), (10.0, 15.0)])],
        "cook" => &[R(6.0, 13.0, 12.0, 8.0, 2.0), L(&[(4.0, 13.0), (20.0, 13.0)]), L(&[(9.0, 10.0), (10.0, 5.0)]), L(&[(13.0, 10.0), (14.0, 5.0)])],
        "flask" => &[L(&[(9.0, 3.0), (15.0, 3.0)]), Z(&[(10.0, 3.0), (10.0, 9.0), (5.0, 19.0), (6.0, 20.5), (18.0, 20.5), (19.0, 19.0), (14.0, 9.0), (14.0, 3.0)])],
        "chevron" => &[L(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)])],
        "brain_claude" => &[L(&[(12.0, 4.0), (12.0, 20.0)]), L(&[(4.0, 12.0), (20.0, 12.0)]), L(&[(6.3, 6.3), (17.7, 17.7)]), L(&[(17.7, 6.3), (6.3, 17.7)])],
        _ => &[C(12.0, 12.0, 8.0)],
    }
}

/// Ikona w siatce 24×24 (kreska ~1,7 przy 24 px), wyśrodkowana w `c`, bok `size`.
pub fn icon(p: &egui::Painter, c: Pos2, size: f32, kind: &str, color: Color32) {
    let k = size / 24.0;
    let pt = |x: f32, y: f32| c + vec2((x - 12.0) * k, (y - 12.0) * k);
    let st = Stroke::new((1.7 * k).clamp(1.15, 2.6), color);
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| -> Vec<Pos2> {
        let n = ((a1 - a0).abs() / 12.0).ceil().max(4.0) as usize;
        (0..=n).map(|i| {
            let t = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            pt(cx + r * t.cos(), cy + r * t.sin())
        }).collect()
    };
    for s in shapes(kind) {
        match s {
            P::L(v) => { p.add(Shape::line(v.iter().map(|&(x, y)| pt(x, y)).collect(), st)); }
            P::Z(v) => { p.add(Shape::closed_line(v.iter().map(|&(x, y)| pt(x, y)).collect(), st)); }
            P::C(x, y, r) => { p.circle_stroke(pt(*x, *y), r * k, st); }
            P::D(x, y, r) => { p.circle_filled(pt(*x, *y), r * k, color); }
            P::R(x, y, w, h, r) => {
                p.rect_stroke(Rect::from_min_size(pt(*x, *y), vec2(w * k, h * k)), CornerRadius::same((r * k) as u8), st, StrokeKind::Middle);
            }
            P::A(x, y, r, a0, a1) => { p.add(Shape::line(arc(*x, *y, *r, *a0, *a1), st)); }
            P::F(v) => { p.add(Shape::convex_polygon(v.iter().map(|&(x, y)| pt(x, y)).collect(), color, Stroke::NONE)); }
        }
    }
}

// ---------------------------------------------------------------- układ

/// Karta: ciemne tło, cienka ramka, zaokrąglenie 18.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, CARD_LINE)).corner_radius(18).inner_margin(20)
}

/// Karta z nagłówkiem (ikona + słowo, opcjonalnie coś z prawej).
pub fn card<R>(ui: &mut Ui, ic: &str, title: &str, right: Option<&str>, body: impl FnOnce(&mut Ui) -> R) -> R {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
        head(ui, ic, title, right);
        body(ui)
    }).inner
}

/// Nagłówek grupy: ikona + słowo (+ szary dopisek z prawej).
pub fn head(ui: &mut Ui, ic: &str, title: &str, right: Option<&str>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let p = ui.painter();
    let mut x = rect.min.x;
    if !ic.is_empty() {
        icon(p, pos2(x + 9.0, rect.center().y), 18.0, ic, LABEL);
        x += 26.0;
    }
    let g = ui.painter().layout_no_wrap(title.to_owned(), FontId::proportional(13.0), LABEL);
    ui.painter().galley(pos2(x, rect.center().y - g.size().y / 2.0), g, LABEL);
    if let Some(r) = right {
        let g = text(ui, r, 12.5, TEXT2);
        ui.painter().galley(pos2(rect.max.x - g.size().x, rect.center().y - g.size().y / 2.0), g, TEXT2);
    }
    resp
}

/// `n` równych kolumn z odstępem `gap` — każda dostaje własne `Ui`.
pub fn cols<R>(ui: &mut Ui, n: usize, gap: f32, mut each: impl FnMut(&mut Ui, usize) -> R) -> Vec<R> {
    let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        (0..n).map(|i| {
            ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(w);
                each(ui, i)
            }).inner
        }).collect()
    }).inner
}

/// Ile kolumn kafelków zmieści szerokość (kafelek ≥ `min_w`).
pub fn fit(ui: &Ui, min_w: f32, max: usize, gap: f32) -> usize {
    (((ui.available_width() + gap) / (min_w + gap)).floor() as usize).clamp(1, max)
}

// ---------------------------------------------------------------- przyciski i przełączniki

/// Mały przełącznik 32×18 (bez interakcji — rysuje go rodzic).
pub fn switch_paint(p: &egui::Painter, r: Rect, on: bool) {
    p.rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), if on { ACCENT } else { TRACK });
    let d = r.height() - 6.0;
    let x = if on { r.max.x - 3.0 - d / 2.0 } else { r.min.x + 3.0 + d / 2.0 };
    p.circle_filled(pos2(x, r.center().y), d / 2.0, if on { BG } else { MUTED });
}

/// Przełącznik do kliknięcia.
pub fn switch(ui: &mut Ui, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    switch_paint(ui.painter(), rect, on);
    hand(resp)
}

/// Kafelek z przełącznikiem: ikona w kwadraciku, 1–2 słowa, przełącznik w rogu. Szczegóły w podpowiedzi.
/// `sub` = mały kolorowy dopisek (np. model operatora), gdy włączony.
pub fn toggle_tile(ui: &mut Ui, w: f32, ic: &str, title: &str, sub: Option<&str>, on: bool, tip: &str) -> Response {
    let tw = w - 28.0;
    let gt = ui.painter().layout(title.to_owned(), FontId::proportional(13.0), TEXT, tw);
    let h = (14.0 + 36.0 + 12.0 + gt.size().y + sub.map_or(0.0, |_| 18.0) + 14.0).max(112.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, 14, if hov { Color32::from_rgb(14, 16, 26) } else { CARD });
    p.rect_stroke(rect, 14, Stroke::new(1.0, if on { a(ACCENT, 0.32) } else if hov { Color32::from_rgb(38, 44, 62) } else { CARD_LINE }), StrokeKind::Inside);
    let ib = Rect::from_min_size(rect.min + vec2(14.0, 14.0), vec2(36.0, 36.0));
    p.rect_filled(ib, 10, if on { a(ACCENT, 0.12) } else { ICON_BG });
    icon(p, ib.center(), 18.0, ic, if on { ACCENT } else { LABEL });
    switch_paint(p, Rect::from_min_size(pos2(rect.max.x - 14.0 - 32.0, rect.min.y + 16.0), vec2(32.0, 18.0)), on);
    let col = if on { TEXT } else { LABEL };
    let gt = ui.painter().layout(title.to_owned(), FontId::proportional(13.0), col, tw);
    let ty = ib.max.y + 12.0;
    let th = gt.size().y;
    ui.painter().galley(pos2(rect.min.x + 14.0, ty), gt, col);
    if let Some(s) = sub {
        let g = ui.painter().layout(s.to_owned(), FontId::proportional(11.0), ACCENT, tw);
        ui.painter().galley(pos2(rect.min.x + 14.0, ty + th + 3.0), g, ACCENT);
    }
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    hand(resp)
}

/// Rząd kafelków z przełącznikami, zawijany do szerokości. Zwraca indeks klikniętego.
pub fn toggle_grid(ui: &mut Ui, items: &[(&str, &str, Option<&str>, bool, &str)], min_w: f32) -> Option<usize> {
    let gap = 10.0;
    let max = fit(ui, min_w, items.len().max(1), gap);
    // równe rzędy: 6 kafelków → 6, 3 albo 2 w rzędzie, nie 5 + 1
    let n = (1..=max).rev().find(|k| items.len() % k == 0 && items.len() / k <= 3).unwrap_or(max);
    let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor();
    let mut out = None;
    for row in items.chunks(n).enumerate() {
        let (ri, chunk) = row;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (ci, (ic, title, sub, on, tip)) in chunk.iter().enumerate() {
                if toggle_tile(ui, w, ic, title, *sub, *on, tip).clicked() {
                    out = Some(ri * n + ci);
                }
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
    out
}

/// Duża karta wyboru (Claude / Codex, urządzenie wyjścia): ikona w kolorowym kwadracie, nazwa, podpis.
pub fn pick_card(ui: &mut Ui, w: f32, ic: &str, ic_bg: Color32, ic_fg: Color32, title: &str, sub: &str, on: bool, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 60.0), if enabled { Sense::click() } else { Sense::hover() });
    let hov = enabled && resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, 14, if on { a(ACCENT, 0.08) } else { WELL });
    p.rect_stroke(rect, 14, Stroke::new(1.0, if on { a(ACCENT, 0.45) } else if hov { Color32::from_rgb(42, 48, 67) } else { CARD_LINE }), StrokeKind::Inside);
    let fade = if on || hov { 1.0 } else if enabled { 0.75 } else { 0.35 };
    let ib = Rect::from_min_size(pos2(rect.min.x + 12.0, rect.center().y - 17.0), vec2(34.0, 34.0));
    p.rect_filled(ib, 10, ic_bg.gamma_multiply(fade));
    icon(p, ib.center(), 18.0, ic, ic_fg);
    let gt = ui.painter().layout_no_wrap(title.to_owned(), FontId::proportional(14.0), TEXT.gamma_multiply(fade));
    let gs = ui.painter().layout_no_wrap(sub.to_owned(), FontId::proportional(11.5), MUTED);
    let x = ib.max.x + 12.0;
    ui.painter().galley(pos2(x, rect.center().y - gt.size().y + 1.0), gt, TEXT);
    ui.painter().galley(pos2(x, rect.center().y + 3.0), gs, MUTED);
    if enabled { hand(resp) } else { resp }
}

/// Kafelek ikona-nad-słowem (wyjście głosowe, styl chmury). Zwraca odpowiedź.
pub fn icon_choice(ui: &mut Ui, w: f32, h: f32, ic: &str, label: &str, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, 12, if on { a(ACCENT, 0.08) } else { WELL });
    p.rect_stroke(rect, 12, Stroke::new(1.0, if on { a(ACCENT, 0.45) } else if hov { Color32::from_rgb(42, 48, 67) } else { CARD_LINE }), StrokeKind::Inside);
    let col = if on { TEXT } else if hov { TEXT2 } else { LABEL };
    if label.is_empty() {
        icon(p, rect.center(), 18.0, ic, col);
    } else {
        icon(p, pos2(rect.center().x, rect.min.y + h * 0.36), 18.0, ic, col);
        let max = w - 10.0;
        let mut s = label.to_owned();
        while s.chars().count() > 3 && text(ui, &s, 11.5, col).size().x > max {
            s = format!("{}…", s.chars().take(s.chars().count().saturating_sub(2)).collect::<String>());
        }
        let g = text(ui, &s, 11.5, col);
        ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.min.y + h * 0.62), g, col);
    }
    hand(resp)
}

/// Żeton wyboru (model): wybrany = biały.
pub fn chip(ui: &mut Ui, label: &str, on: bool) -> Response {
    let g = text(ui, label, 12.5, TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 30.0), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 15, TEXT);
    } else {
        p.rect_stroke(rect, 15, Stroke::new(1.0, if hov { Color32::from_rgb(52, 58, 80) } else { TRACK }), StrokeKind::Inside);
    }
    let col = if on { BG } else if hov { TEXT } else { LABEL };
    let g = text(ui, label, 12.5, col);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, col);
    hand(resp)
}

/// Pigułka z ikoną (Myślenie, Bez wtrąceń): włączona = kolorowa.
pub fn pill_toggle(ui: &mut Ui, ic: &str, label: &str, on: bool, color: Color32) -> Response {
    let g = text(ui, label, 13.0, TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0 + 18.0 + 8.0 + 16.0, 34.0), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 17, a(color, 0.14));
    }
    p.rect_stroke(rect, 17, Stroke::new(1.0, if on { a(color, 0.45) } else if hov { Color32::from_rgb(52, 58, 80) } else { TRACK }), StrokeKind::Inside);
    let col = if on { lighten(color) } else if hov { TEXT } else { LABEL };
    icon(p, pos2(rect.min.x + 14.0 + 8.0, rect.center().y), 16.0, ic, col);
    let g = text(ui, label, 13.0, col);
    ui.painter().galley(pos2(rect.min.x + 14.0 + 18.0 + 6.0, rect.center().y - g.size().y / 2.0), g, col);
    hand(resp)
}

fn lighten(c: Color32) -> Color32 {
    let m = |x: u8| (x as f32 + (255.0 - x as f32) * 0.45) as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

/// Status w pigułce (● słucha).
pub fn status_pill(ui: &mut Ui, ic: Option<&str>, label: &str, color: Color32, clickable: bool) -> Response {
    let g = text(ui, label, 12.0, color);
    let lead = if ic.is_some() { 20.0 } else { 14.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + lead + 12.0, 26.0), if clickable { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    p.rect_filled(rect, 13, a(color, if clickable && resp.hovered() { 0.18 } else { 0.1 }));
    match ic {
        Some(i) => icon(p, pos2(rect.min.x + 16.0, rect.center().y), 14.0, i, color),
        None => { p.circle_filled(pos2(rect.min.x + 13.0, rect.center().y), 3.0, color); }
    }
    ui.painter().galley(pos2(rect.min.x + lead + 6.0, rect.center().y - g.size().y / 2.0), g, color);
    if clickable { hand(resp) } else { resp }
}

/// Kwadratowy przycisk z ikoną.
pub fn icon_btn(ui: &mut Ui, ic: &str, size: f32, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, 10, if hov { ICON_BG } else { CARD });
    p.rect_stroke(rect, 10, Stroke::new(1.0, CARD_LINE), StrokeKind::Inside);
    icon(p, rect.center(), 18.0, ic, if hov { TEXT } else { LABEL });
    hand(resp).on_hover_text(tip)
}

/// Przycisk-ikona bez tła (ołówek, ✕ w wierszach). `danger` = czerwony po najechaniu.
pub fn ghost_icon(ui: &mut Ui, ic: &str, tip: &str, danger: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.painter().rect_filled(rect, 9, ICON_BG);
    }
    icon(ui.painter(), rect.center(), 16.0, ic, if hov { if danger { crate::look::RED } else { TEXT } } else { MUTED });
    hand(resp).on_hover_text(tip)
}

/// Okrągły przycisk akcji (▶ posłuchaj, + dodaj).
pub fn round_btn(ui: &mut Ui, ic: &str, size: f32, tip: &str, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), if enabled { Sense::click() } else { Sense::hover() });
    let hov = enabled && resp.hovered();
    let fill = if !enabled { TRACK } else if hov { Color32::from_rgb(160, 240, 255) } else { ACCENT };
    ui.painter().circle_filled(rect.center(), size / 2.0, fill);
    icon(ui.painter(), rect.center(), size * 0.45, ic, BG);
    let resp = if enabled { hand(resp) } else { resp };
    resp.on_hover_text(tip)
}

/// Przycisk z tekstem: `solid` = akcentowy, inaczej obrysowany.
pub fn button(ui: &mut Ui, ic: Option<&str>, label: &str, solid: bool, enabled: bool) -> Response {
    let g = text(ui, label, 13.0, TEXT);
    let lead = if ic.is_some() { 22.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + lead + 30.0, 38.0), if enabled { Sense::click() } else { Sense::hover() });
    let hov = enabled && resp.hovered();
    let p = ui.painter();
    let col = if !enabled { MUTED } else if solid { BG } else { TEXT };
    if solid {
        p.rect_filled(rect, 11, if !enabled { TRACK } else if hov { Color32::from_rgb(160, 240, 255) } else { ACCENT });
    } else {
        if hov {
            p.rect_filled(rect, 11, ICON_BG);
        }
        p.rect_stroke(rect, 11, Stroke::new(1.0, Color32::from_rgb(42, 48, 67)), StrokeKind::Inside);
    }
    let mut x = rect.min.x + 15.0;
    if let Some(i) = ic {
        icon(p, pos2(x + 8.0, rect.center().y), 16.0, i, col);
        x += lead;
    }
    let g = text(ui, label, 13.0, col);
    ui.painter().galley(pos2(x, rect.center().y - g.size().y / 2.0), g, col);
    if enabled { hand(resp) } else { resp }
}

/// Segmenty na całą szerokość (opcjonalnie z ikoną). Zwraca kliknięty indeks.
pub fn segments(ui: &mut Ui, id: &str, items: &[(&str, &str)], selected: usize, tips: &[&str]) -> Option<usize> {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 12, WELL);
    p.rect_stroke(rect, 12, Stroke::new(1.0, CARD_LINE), StrokeKind::Inside);
    let n = items.len().max(1) as f32;
    let inner = rect.shrink(4.0);
    let sw = (inner.width() - 4.0 * (n - 1.0)) / n;
    let mut out = None;
    for (i, (ic, label)) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(inner.min.x + i as f32 * (sw + 4.0), inner.min.y), vec2(sw, inner.height()));
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        let on = i == selected;
        let hov = resp.hovered();
        if on {
            ui.painter().rect_filled(r, 9, Color32::from_rgb(28, 33, 49));
        } else if hov {
            ui.painter().rect_filled(r, 9, Color32::from_rgb(20, 24, 36));
        }
        let col = if on { TEXT } else if hov { TEXT2 } else { LABEL };
        let mut g = text(ui, label, 12.5, col);
        if g.size().x > sw - 8.0 {
            g = text(ui, label, 11.0, col);
        }
        let iw = if ic.is_empty() || sw < g.size().x + 30.0 { 0.0 } else { 22.0 };
        let x0 = r.center().x - (g.size().x + iw) / 2.0;
        if iw > 0.0 {
            icon(ui.painter(), pos2(x0 + 8.0, r.center().y), 16.0, ic, col);
        }
        ui.painter().galley(pos2(x0 + iw, r.center().y - g.size().y / 2.0), g, col);
        let resp = match tips.get(i) { Some(t) if !t.is_empty() => resp.on_hover_text(*t), _ => resp };
        if hand(resp).clicked() && !on {
            out = Some(i);
        }
    }
    out
}

/// Suwak z ikoną z lewej i wartością z prawej. `t` w 0..1.
pub fn icon_slider(ui: &mut Ui, ic: &str, tip: &str, t: &mut f32, value: &str) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click_and_drag());
    let resp = hand(resp).on_hover_text(tip);
    let x0 = rect.min.x + 32.0;
    let x1 = rect.max.x - 60.0;
    if (resp.dragged() || resp.clicked()) && let Some(p) = resp.interact_pointer_pos() {
        *t = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
    }
    let p = ui.painter();
    let y = rect.center().y;
    icon(p, pos2(rect.min.x + 9.0, y), 18.0, ic, LABEL);
    p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(4.0, TRACK));
    let tx = x0 + *t * (x1 - x0);
    p.line_segment([pos2(x0, y), pos2(tx, y)], Stroke::new(4.0, ACCENT));
    let hot = resp.hovered() || resp.dragged();
    if hot {
        p.circle_filled(pos2(tx, y), 11.0, a(ACCENT, 0.15));
    }
    p.circle_filled(pos2(tx, y), 7.0, TEXT);
    let g = text(ui, value, 12.5, TEXT);
    ui.painter().galley(pos2(rect.max.x - g.size().x, y - g.size().y / 2.0), g, TEXT);
    resp
}

/// Pokrętło: łuk 270°, wartość w środku, podpis pod spodem. Przeciąganie w górę/w prawo zwiększa.
pub fn knob(ui: &mut Ui, w: f32, label: &str, t: &mut f32, value: &str, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 90.0), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::ResizeVertical).on_hover_text(tip);
    if resp.dragged() {
        let d = resp.drag_delta();
        *t = (*t + (d.x - d.y) / 180.0).clamp(0.0, 1.0);
    }
    if resp.hovered() {
        let s = ui.input(|i| i.smooth_scroll_delta.y);
        if s != 0.0 {
            *t = (*t + s / 600.0).clamp(0.0, 1.0);
        }
    }
    let p = ui.painter();
    let c = pos2(rect.center().x, rect.min.y + 32.0);
    let r = 24.0;
    let arc = |from: f32, to: f32| -> Vec<Pos2> {
        let n = 40;
        (0..=n).map(|i| {
            let deg = 135.0 + (from + (to - from) * i as f32 / n as f32) * 270.0;
            let a = deg.to_radians();
            c + vec2(a.cos(), a.sin()) * r
        }).collect()
    };
    p.add(Shape::line(arc(0.0, 1.0), Stroke::new(5.0, Color32::from_rgb(30, 35, 51))));
    if *t > 0.005 {
        p.add(Shape::line(arc(0.0, *t), Stroke::new(5.0, if resp.hovered() || resp.dragged() { Color32::from_rgb(150, 238, 255) } else { ACCENT })));
    }
    let g = ui.painter().layout_no_wrap(value.to_owned(), FontId::proportional(11.5), TEXT);
    ui.painter().galley(c - g.size() / 2.0, g, TEXT);
    let g = text(ui, label, 11.0, LABEL);
    ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.max.y - g.size().y - 2.0), g, LABEL);
    resp
}

/// Słupki wysiłku (rosnące). Zwraca kliknięty indeks.
pub fn effort_bars(ui: &mut Ui, names: &[String], selected: Option<usize>) -> Option<usize> {
    let mut out = None;
    for (i, n) in names.iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 30.0), Sense::click());
        let h = 10.0 + i as f32 * 6.0;
        let bar = Rect::from_min_max(pos2(rect.center().x - 5.0, rect.max.y - h), pos2(rect.center().x + 5.0, rect.max.y));
        let on = selected.is_some_and(|s| i <= s);
        let col = if on { VIOLET } else if resp.hovered() { Color32::from_rgb(70, 64, 110) } else { Color32::from_rgb(38, 43, 60) };
        ui.painter().rect_filled(bar, 3, col);
        if hand(resp).on_hover_text(n).clicked() {
            out = Some(i);
        }
    }
    out
}

/// Kolorowe kółka głosów z literą. Zwraca kliknięty głos.
pub fn voice_circles(ui: &mut Ui, width: f32, voices: &[String], current: &str) -> Option<String> {
    let gap = 5.0;
    let n = voices.len().max(1) as f32;
    let d = ((width - gap * (n - 1.0)) / n).clamp(21.0, 36.0);
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    let hue = |v: &str, i: usize| -> Color32 {
        const F: [Color32; 5] = [Color32::from_rgb(247, 168, 200), Color32::from_rgb(111, 231, 255), Color32::from_rgb(255, 184, 107), Color32::from_rgb(255, 214, 120), Color32::from_rgb(200, 170, 255)];
        const M: [Color32; 5] = [Color32::from_rgb(167, 139, 250), Color32::from_rgb(94, 240, 160), Color32::from_rgb(143, 168, 255), Color32::from_rgb(120, 220, 210), Color32::from_rgb(180, 200, 120)];
        if v.starts_with('M') { M[i % 5] } else { F[i % 5] }
    };
    let mut out = None;
    let (mut fi, mut mi) = (0, 0);
    for v in voices {
        let i = if v.starts_with('M') { mi += 1; mi - 1 } else { fi += 1; fi - 1 };
        let col = hue(v, i);
        let (rect, resp) = ui.allocate_exact_size(vec2(d, d), Sense::click());
        let on = v == current;
        let c = rect.center();
        let p = ui.painter();
        let r = d / 2.0;
        if on {
            p.circle_stroke(c, r - 1.0, Stroke::new(2.0, col));
        }
        p.circle_filled(c, if on { r - 4.5 } else { r - 2.0 }, if on || resp.hovered() { col } else { col.gamma_multiply(0.55) });
        let g = ui.painter().layout_no_wrap(v.clone(), FontId::proportional(10.5), BG);
        ui.painter().galley(c - g.size() / 2.0, g, BG);
        let tip = format!("{v} · {}", if v.starts_with('M') { "męski" } else { "żeński" });
        if hand(resp).on_hover_text(tip).clicked() && !on {
            out = Some(v.clone());
        }
    }
    out
}

/// Szary żeton informacyjny z ikoną (rozmiar, VRAM, plik).
pub fn info_chip(ui: &mut Ui, ic: &str, label: &str, color: Color32, tip: &str) -> Response {
    let g = text(ui, label, 11.5, color);
    let lead = if ic.is_empty() { 0.0 } else { 17.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + lead + 18.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 7, ICON_BG);
    if !ic.is_empty() {
        icon(ui.painter(), pos2(rect.min.x + 9.0 + 6.0, rect.center().y), 12.0, ic, color);
    }
    ui.painter().galley(pos2(rect.min.x + 9.0 + lead, rect.center().y - g.size().y / 2.0), g, color);
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
}

/// Pozycja paska sekcji: ikona w kafelku + słowo pod spodem, opcjonalna plakietka.
pub fn rail_item(ui: &mut Ui, ic: &str, label: &str, on: bool, badge: Option<(&str, Color32, Color32)>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 54.0), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    let tile = Rect::from_center_size(pos2(rect.center().x, rect.min.y + 21.0), vec2(40.0, 34.0));
    if on {
        p.rect_filled(tile, 10, a(ACCENT, 0.13));
    } else if hov {
        p.rect_filled(tile, 10, Color32::from_rgb(18, 21, 34));
    }
    let col = if on { ACCENT } else if hov { TEXT } else { SOFT };
    icon(p, tile.center(), 20.0, ic, col);
    let tc = if on || hov { TEXT } else { SOFT };
    let g = text(ui, label, 10.5, tc);
    ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.max.y - g.size().y - 1.0), g, tc);
    if let Some((b, bg, fg)) = badge {
        let g = ui.painter().layout_no_wrap(b.to_owned(), FontId::proportional(9.5), fg);
        let br = Rect::from_min_size(pos2(tile.max.x - 8.0, tile.min.y - 4.0), vec2((g.size().x + 8.0).max(16.0), 16.0));
        ui.painter().rect_filled(br, 8, bg);
        ui.painter().galley(br.center() - g.size() / 2.0, g, fg);
    }
    hand(resp).on_hover_text(label)
}

/// Linia oddzielająca (pasek sekcji).
pub fn rail_gap(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(72.0, 17.0), Sense::hover());
    ui.painter().line_segment([pos2(rect.center().x - 14.0, rect.center().y), pos2(rect.center().x + 14.0, rect.center().y)], Stroke::new(1.0, Color32::from_rgb(23, 26, 38)));
}

/// Pole tekstowe w ciemnej „studni” z ikoną z lewej. Zwraca odpowiedź pola.
pub fn field(ui: &mut Ui, ic: &str, value: &mut String, hint: &str, w: f32, mono: bool) -> Response {
    egui::Frame::new().fill(DEEP).stroke(Stroke::new(1.0, Color32::from_rgb(26, 30, 44))).corner_radius(11)
        .inner_margin(egui::Margin { left: 12, right: 12, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.set_width(w - 24.0);
            ui.horizontal(|ui| {
                ui.set_height(38.0);
                if !ic.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    icon(ui.painter(), r.center(), 18.0, ic, MUTED);
                    ui.add_space(2.0);
                }
                let font = if mono { FontId::monospace(13.0) } else { FontId::proportional(13.5) };
                ui.add(crate::look::bare_edit(value, font, ui.available_width(), hint).min_size(vec2(0.0, 38.0)).align(egui::Align2::LEFT_CENTER))
            }).inner
        }).inner
}

/// Wieloliniowe pole w „studni”.
pub fn area(ui: &mut Ui, value: &mut String, hint: &str, rows: usize) -> Response {
    egui::Frame::new().fill(DEEP).stroke(Stroke::new(1.0, Color32::from_rgb(26, 30, 44))).corner_radius(12).inner_margin(12)
        .show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(value).frame(egui::Frame::new()).font(FontId::proportional(13.5)).text_color(TEXT)
                .desired_width(f32::INFINITY).desired_rows(rows).hint_text(egui::RichText::new(hint).color(FAINT)).margin(egui::Margin::ZERO))
        }).inner
}

/// Tytuł strony (cienki, 26 px).
pub fn title(ui: &mut Ui, s: &str) {
    ui.label(egui::RichText::new(s).font(crate::look::light(26.0)).color(TEXT));
}

/// Szary tekst pomocniczy.
pub fn note(ui: &mut Ui, s: &str) {
    ui.label(egui::RichText::new(s).size(12.0).color(MUTED));
}

/// Miniatura stylu chmury (0 chmura, 1 knight rider, 2 orb, 3 halo, 4 fala, 5 galaktyka, 6 czarna dziura).
pub fn style_tile(ui: &mut Ui, w: f32, style: usize, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, w.min(48.0)), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, 12, if on { a(ACCENT, 0.08) } else { WELL });
    p.rect_stroke(rect, 12, Stroke::new(1.0, if on { ACCENT } else if hov { Color32::from_rgb(42, 48, 67) } else { CARD_LINE }), StrokeKind::Inside);
    let c = rect.center();
    let s = (rect.height() * 0.62).min(rect.width() * 0.62) / 32.0;
    let pt = |x: f32, y: f32| c + vec2((x - 16.0) * s, (y - 16.0) * s);
    let amber = crate::look::AMBER;
    match style {
        0 => {
            p.circle_filled(pt(16.0, 16.0), 10.0 * s, a(ACCENT, 0.25));
            p.circle_filled(pt(13.0, 14.0), 5.0 * s, a(ACCENT, 0.7));
            p.circle_filled(pt(19.0, 18.0), 4.0 * s, a(VIOLET, 0.8));
        }
        1 => {
            p.rect_filled(Rect::from_min_max(pt(4.0, 14.0), pt(28.0, 18.0)), 2, Color32::from_rgb(42, 18, 24));
            p.rect_filled(Rect::from_min_max(pt(12.0, 14.0), pt(22.0, 18.0)), 2, crate::look::RED);
        }
        2 => {
            p.circle_filled(pt(16.0, 16.0), 9.0 * s, ACCENT);
            p.circle_filled(pt(13.0, 13.0), 3.0 * s, Color32::from_rgb(228, 251, 255));
        }
        3 => { p.circle_stroke(pt(16.0, 16.0), 10.0 * s, Stroke::new(2.5 * s, ACCENT)); }
        4 => {
            let pts: Vec<Pos2> = (0..=24).map(|i| {
                let x = 3.0 + 26.0 * i as f32 / 24.0;
                pt(x, 16.0 - 6.0 * ((x - 3.0) / 26.0 * std::f32::consts::TAU * 1.3).sin())
            }).collect();
            p.add(Shape::line(pts, Stroke::new(2.5 * s, ACCENT)));
        }
        5 => {
            let pts: Vec<Pos2> = (0..=60).map(|i| {
                let t = i as f32 / 60.0 * std::f32::consts::TAU * 2.2;
                let r = 1.0 + t * 1.1;
                pt(16.0 + r * t.cos(), 16.0 + r * t.sin())
            }).collect();
            p.add(Shape::line(pts, Stroke::new(2.0 * s, VIOLET)));
        }
        _ => {
            let pts: Vec<Pos2> = (0..=40).map(|i| {
                let t = i as f32 / 40.0 * std::f32::consts::TAU;
                pt(16.0 + 13.0 * t.cos(), 16.0 + 4.0 * t.sin())
            }).collect();
            p.add(Shape::closed_line(pts, Stroke::new(2.0 * s, amber)));
            p.circle_filled(pt(16.0, 16.0), 6.0 * s, Color32::BLACK);
            p.circle_stroke(pt(16.0, 16.0), 6.0 * s, Stroke::new(1.5 * s, amber));
        }
    }
    hand(resp)
}

/// Kafelek integracji: ikona w kolorowym kwadracie, nazwa, podpis, kropka stanu.
pub fn item_tile(ui: &mut Ui, w: f32, ic: &str, color: Color32, name: &str, sub: &str, dot: Color32, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 124.0), Sense::click());
    let hov = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, 16, if selected { a(ACCENT, 0.05) } else { CARD });
    p.rect_stroke(rect, 16, Stroke::new(1.0, if selected { a(ACCENT, 0.5) } else if hov { Color32::from_rgb(42, 48, 67) } else { CARD_LINE }), StrokeKind::Inside);
    let ib = Rect::from_min_size(rect.min + vec2(16.0, 16.0), vec2(42.0, 42.0));
    p.rect_filled(ib, 12, a(color, 0.13));
    crate::look::draw_icon(p, ib.center(), 22.0, ic, color);
    p.circle_filled(pos2(rect.max.x - 20.0, rect.min.y + 20.0), 4.0, dot);
    let tw = w - 32.0;
    let gn = ui.painter().layout(name.to_owned(), FontId::proportional(14.0), TEXT, tw);
    let gs = ui.painter().layout(sub.to_owned(), FontId::proportional(11.5), MUTED, tw);
    let y = rect.max.y - 16.0 - gs.size().y;
    ui.painter().galley(pos2(rect.min.x + 16.0, y - 3.0 - gn.size().y), gn, TEXT);
    ui.painter().galley(pos2(rect.min.x + 16.0, y), gs, MUTED);
    hand(resp)
}

/// Kafelek „Dodaj” (przerywana ramka).
pub fn add_tile(ui: &mut Ui, w: f32, h: f32, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hov = resp.hovered() || active;
    let col = if hov { TEXT } else { LABEL };
    let stroke = Stroke::new(1.0, if active { a(ACCENT, 0.5) } else if hov { Color32::from_rgb(60, 68, 92) } else { Color32::from_rgb(42, 48, 67) });
    let r = rect.shrink(0.5);
    let dash = |a0: Pos2, b0: Pos2| {
        let len = (b0 - a0).length();
        let n = (len / 8.0) as usize;
        for i in 0..n {
            let t0 = i as f32 / n as f32;
            let t1 = (i as f32 + 0.55) / n as f32;
            ui.painter().line_segment([a0 + (b0 - a0) * t0, a0 + (b0 - a0) * t1], stroke);
        }
    };
    let k = 16.0;
    dash(pos2(r.min.x + k, r.min.y), pos2(r.max.x - k, r.min.y));
    dash(pos2(r.min.x + k, r.max.y), pos2(r.max.x - k, r.max.y));
    dash(pos2(r.min.x, r.min.y + k), pos2(r.min.x, r.max.y - k));
    dash(pos2(r.max.x, r.min.y + k), pos2(r.max.x, r.max.y - k));
    for (cx, cy, a0) in [(r.min.x + k, r.min.y + k, 180.0f32), (r.max.x - k, r.min.y + k, 270.0), (r.max.x - k, r.max.y - k, 0.0), (r.min.x + k, r.max.y - k, 90.0)] {
        let pts: Vec<Pos2> = (0..=6).map(|i| {
            let t = (a0 + 90.0 * i as f32 / 6.0).to_radians();
            pos2(cx + k * t.cos(), cy + k * t.sin())
        }).collect();
        ui.painter().add(Shape::line(pts, stroke));
    }
    icon(ui.painter(), rect.center() - vec2(0.0, 10.0), 20.0, "plus", col);
    let g = text(ui, "Dodaj", 13.0, col);
    ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.center().y + 6.0), g, col);
    hand(resp)
}
