//! Czat z Wignerem: panel wysuwany obok chmury (klik w kulę, Ctrl+Alt+Space, tray).
//!
//! Jeden wątek jak w komunikatorze: na start ostatnia porcja z bufora transkrypcji (365 dni), starsze
//! dociągają się stronami przy przewijaniu do góry. Wiadomość wpisana tu idzie do mózgu bez bramki,
//! jak „Wigner, …”. Rozmowa w pokoju, która nie była do Wignera, zwija się w szarą pigułkę z liczbą.
//! Projekt: kanwa „Wigner — historia i czat tekstowy”.

use std::collections::HashSet;

use super::*;
use eframe::egui::{pos2, vec2, Align, CornerRadius, FontId, Key, Layout, Margin, Pos2, Rect, Sense, Shape, Stroke, StrokeKind};
use wigner_proto::event::ChatItem;

const CHAT_VIEWPORT: &str = "wigner-chat";
pub(super) const CHAT_SIZE: [f32; 2] = [420.0, 620.0];
/// Przerwa, po której w wątku stoi separator z godziną.
const GAP_S: f64 = 15.0 * 60.0;
/// Ile linii na stronę historii.
const PAGE: u32 = 120;

const PANEL: Color32 = Color32::from_rgb(12, 14, 22);
const HEARD_BG: Color32 = Color32::from_rgb(22, 27, 42);
const HEARD_LINE: Color32 = Color32::from_rgb(34, 40, 64);
const TYPED_BG: Color32 = Color32::from_rgb(19, 35, 58);
const TYPED_LINE: Color32 = Color32::from_rgb(28, 58, 90);
const WIG_BG: Color32 = Color32::from_rgb(15, 22, 38);
const WIG_LINE: Color32 = Color32::from_rgb(27, 42, 64);

/// Stan panelu czatu (część `State`).
#[derive(Default)]
pub(super) struct Chat {
    pub open: bool,
    input: String,
    dictating: bool,
    finishing_dictation: bool,
    attachment: Option<(String, egui::TextureHandle)>,
    image_job: Option<std::sync::mpsc::Receiver<Result<Option<PreparedImage>, String>>>,
    image_error: Option<String>,
    pinned: bool,
    /// Pokaż też rozmowę w pokoju (domyślnie tylko rozmowa z Wignerem).
    show_all: bool,
    pos: Option<[f32; 2]>,
    had_focus: bool,
    want_focus: bool,
    /// Dla którego połączenia (licznik `connects`) poprosiliśmy już o historię.
    asked_for: Option<u64>,
    /// Rozwinięte pigułki „rozmowa w pokoju” (czas pierwszej linii).
    expanded: HashSet<u64>,
    /// Doczytywanie starszych: wysokość treści w chwili prośby (żeby po wczytaniu nie skoczyło)
    /// i przesunięcie do ustawienia w następnej klatce.
    older_from_h: Option<f32>,
    next_offset: Option<f32>,
    /// Okno raz stworzone żyje dalej (tylko chowane) — tworzenie od nowa miga pustym oknem.
    pub created: bool,
    /// Widoczność ostatnio wysłana do okna.
    shown: Option<bool>,
    /// Ile klatek okno narysowało poza ekranem przy pierwszym otwarciu. Nowe okno viewportu eframe pokazuje
    /// od razu, zanim cokolwiek narysuje (puste, wielkie mignięcie), a ukrytego w ogóle nie maluje — więc
    /// rodzi się widoczne, ale za ekranem, i dopiero po narysowaniu wskakuje obok chmury.
    warm: u8,
    /// Okno już ma nasz rozmiar (eframe nakłada go dopiero przy pierwszej klatce, a rodzi okno w domyślnym
    /// rozmiarze Windowsa ~1440×790) — do tego czasu jest ukryte.
    sized: bool,
    born: Option<std::time::Instant>,
    /// Kiedy schowany (klik w kulę najpierw zabiera fokus i chowa — ten sam klik nie może otworzyć od nowa).
    hidden_at: Option<std::time::Instant>,
}

struct PreparedImage {
    jpeg: String,
    thumbnail: egui::ColorImage,
}

fn prepare_image(image: image::DynamicImage) -> Result<PreparedImage, String> {
    use base64::Engine;
    let image = if image.width().max(image.height()) > 2048 {
        image.thumbnail(2048, 2048)
    } else { image };
    let thumb = image.thumbnail(80, 48).to_rgba8();
    let thumbnail = egui::ColorImage::from_rgba_unmultiplied(
        [thumb.width() as usize, thumb.height() as usize], thumb.as_raw());
    // Composite transparency onto white for the JPEG sent to both models.
    let mut rgb = image::RgbImage::new(image.width(), image.height());
    for (out, pixel) in rgb.pixels_mut().zip(image.to_rgba8().pixels()) {
        let alpha = u32::from(pixel[3]);
        for i in 0..3 {
            out[i] = ((u32::from(pixel[i]) * alpha + 255 * (255 - alpha)) / 255) as u8;
        }
    }
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85)
        .encode_image(&rgb).map_err(|e| e.to_string())?;
    if bytes.len() > 5_000_000 { return Err("Obraz jest za duży.".into()); }
    Ok(PreparedImage { jpeg: base64::engine::general_purpose::STANDARD.encode(bytes), thumbnail })
}

impl Chat {
    fn load_image(&mut self, ctx: &egui::Context, pasted: Option<std::sync::Arc<egui::ColorImage>>) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.image_job = Some(rx);
        self.image_error = None;
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        std::thread::spawn(move || {
            let result = (|| {
                let image = if let Some(pixels) = pasted {
                    if pixels.pixels.len() > 40_000_000 { return Err("Obraz jest za duży.".into()); }
                    let data = pixels.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                    image::RgbaImage::from_raw(pixels.width() as u32, pixels.height() as u32, data)
                        .ok_or("Niepoprawny obraz ze schowka")?.into()
                } else {
                    let Some(path) = rfd::FileDialog::new()
                        .add_filter("Obrazy", &["png", "jpg", "jpeg", "webp"]).pick_file() else { return Ok(None); };
                    let mut reader = image::ImageReader::open(path).map_err(|e| e.to_string())?;
                    let mut limits = image::Limits::default();
                    limits.max_alloc = Some(160_000_000);
                    reader.limits(limits);
                    reader.decode().map_err(|e| e.to_string())?
                };
                prepare_image(image).map(Some)
            })();
            let _ = tx.send(result);
            ctx.request_repaint_of(viewport);
        });
    }

    /// Otwórz obok chmury (`cloud` = prostokąt okna chmury na ekranie) i daj fokus polu tekstowemu.
    pub fn show(&mut self, cloud: Option<Rect>, monitor: Option<egui::Vec2>) {
        let [w, h] = CHAT_SIZE;
        let m = monitor.unwrap_or(vec2(1920.0, 1080.0));
        let pos = match cloud {
            Some(c) => {
                // po lewej od chmury, dołem równo z nią; przy lewej krawędzi ekranu — po prawej
                let x = if c.min.x - w - 8.0 >= 8.0 { c.min.x - w - 8.0 } else { c.max.x + 8.0 };
                let y = (c.max.y - h).clamp(8.0, (m.y - h - 8.0).max(8.0));
                [x.min(m.x - w - 8.0).max(8.0), y]
            }
            None => [m.x - w - 24.0, m.y - h - 64.0],
        };
        self.pos = Some(pos);
        self.open = true;
        if !self.created {
            // Pierwsze otwarcie: żadnych komend do okna, którego jeszcze nie ma — egui założyłoby je
            // z pustym opisem (domyślny rozmiar Windowsa, ~1440×790, widoczne od razu), zanim dostanie nasz.
            self.created = true;
            self.shown = Some(true);
            self.born = Some(std::time::Instant::now());
        }
        self.had_focus = false;
        self.want_focus = true;
    }

    pub fn hide(&mut self) {
        if self.open {
            self.hidden_at = Some(std::time::Instant::now());
        }
        self.open = false;
        self.had_focus = false;
    }

    /// Właśnie schowany (< 0,5 s)?
    pub fn just_hidden(&self) -> bool {
        self.hidden_at.is_some_and(|t| t.elapsed().as_millis() < 500)
    }

    /// Root: pokaż / schowaj żyjące okno, gdy zmienił się `open` (i ustaw je obok chmury).
    pub fn apply_visibility(&mut self, ctx: &egui::Context) {
        if !self.created || self.shown == Some(self.open) {
            return;
        }
        let id = chat_id();
        if self.open {
            if let Some(p) = self.pos.filter(|_| self.warm >= WARM_FRAMES) {
                ctx.send_viewport_cmd_to(id, ViewportCommand::OuterPosition(pos2(p[0], p[1])));
            }
            ctx.send_viewport_cmd_to(id, ViewportCommand::Visible(true));
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        } else {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Visible(false));
        }
        ctx.request_repaint_of(id);
        self.shown = Some(self.open);
    }
}

const WARM_FRAMES: u8 = 2;
const OFFSCREEN: [f32; 2] = [-32000.0, -32000.0];

fn chat_id() -> ViewportId {
    ViewportId::from_hash_of(CHAT_VIEWPORT)
}

impl WidgetApp {
    pub(super) fn chat_window(&self, ctx: &egui::Context) {
        let (pos, shooting, open, warm, sized) = match self.st.lock() {
            Ok(mut s) => {
                if !s.chat.sized {
                    let ok = ctx.input(|i| i.raw.viewports.get(&chat_id()).and_then(|v| v.outer_rect))
                        .is_some_and(|r| (r.width() - CHAT_SIZE[0]).abs() < 8.0 && (r.height() - CHAT_SIZE[1]).abs() < 8.0);
                    // zapas: gdyby informacja o oknie nie przyszła, pokaż i tak po 1 s
                    s.chat.sized = ok || s.chat.born.is_some_and(|b| b.elapsed().as_millis() > 1000);
                    ctx.request_repaint_after(std::time::Duration::from_millis(30));
                }
                (s.chat.pos.unwrap_or([200.0, 200.0]), s.shooting, s.chat.open, s.chat.warm >= WARM_FRAMES, s.chat.sized)
            }
            Err(_) => return,
        };
        let pos = if shooting { [-4000.0, -4000.0] } else if warm { pos } else { OFFSCREEN };
        // Nieprzezroczyste: przezroczyste okno bez WS_EX_LAYERED (patrz zorder.rs) daje białą obwódkę.
        let builder = egui::ViewportBuilder::default()
            .with_title("Wigner — czat")
            .with_icon(crate::app_icon())
            .with_inner_size(CHAT_SIZE)
            .with_position(pos)
            .with_visible(open && sized)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let st = self.st.clone();
        ctx.show_viewport_deferred(chat_id(), builder, move |ui, _class| {
            let Ok(mut s) = st.lock() else { return };
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                s.hide_chat();
            }
            if !s.chat.open {
                // schowane: nic nie rysujemy, root pokaże okno komendą
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
                return;
            }
            s.tick();
            egui::CentralPanel::no_frame().show(ui, |ui| s.chat_ui(ui));
            if s.chat.open && s.chat.warm < WARM_FRAMES {
                s.chat.warm += 1;
                if s.chat.warm >= WARM_FRAMES && !s.shooting {
                    if let Some(p) = s.chat.pos {
                        ui.ctx().send_viewport_cmd(ViewportCommand::OuterPosition(pos2(p[0], p[1])));
                    }
                    ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
                }
                ui.ctx().request_repaint();
            }
            if !s.chat.open {
                ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
                s.chat.shown = Some(false);
                ui.ctx().request_repaint_of(ViewportId::ROOT);
            }
            if s.shooting && !s.prefs_open {
                let ctx = ui.ctx().clone();
                s.take_screenshot(&ctx);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(66));
        });
    }
}

fn al(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (k.clamp(0.0, 1.0) * 255.0) as u8)
}

fn clock(t: f64) -> String {
    chrono::DateTime::from_timestamp(t as i64, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

fn day_label(t: f64) -> String {
    let Some(d) = chrono::DateTime::from_timestamp(t as i64, 0).map(|d| d.with_timezone(&chrono::Local).date_naive()) else {
        return String::new();
    };
    let today = chrono::Local::now().date_naive();
    if d == today {
        "DZIŚ".into()
    } else if Some(d) == today.pred_opt() {
        "WCZORAJ".into()
    } else {
        d.format("%d.%m").to_string()
    }
}

fn reply_in_history(items: &[ChatItem], chat_t: Option<f64>, spoken: &str) -> bool {
    if let Some(t) = chat_t {
        return items.binary_search_by(|l| l.t.total_cmp(&t)).is_ok();
    }
    // Starszy backend nie przekazuje klucza wpisu podczas odczytu.
    let last = items.iter().rev().find(|l| l.kind == "assistant" || l.kind == "typed" || l.to_me);
    last.is_some_and(|l| l.kind == "assistant" && l.t >= now_unix() - 60.0 && l.text.starts_with(spoken))
}

/// Linia rozmowy z Wignerem (bąbelek), a nie gadanie w pokoju.
fn is_talk(l: &ChatItem) -> bool {
    l.to_me || l.kind == "typed" || l.kind == "assistant"
}

fn key(t: f64) -> u64 {
    t.to_bits()
}

/// Mała ikonka rysowana kreską: "mic", "keys", "people", "speaker", "speaker_off", "pin", "x", "send", "search".
fn icon(p: &egui::Painter, c: Pos2, s: f32, kind: &str, col: Color32) {
    let st = Stroke::new(1.5, col);
    let pt = |x: f32, y: f32| c + vec2(x, y) * s;
    match kind {
        "stop" => { p.rect_filled(Rect::from_center_size(c, vec2(s * 0.62, s * 0.62)), 2, col); }
        "mic" | "mic_off" => {
            p.rect_stroke(Rect::from_min_max(pt(-0.16, -0.46), pt(0.16, 0.12)), CornerRadius::same((s * 0.16) as u8), st, StrokeKind::Middle);
            let arc: Vec<Pos2> = (0..=12).map(|i| {
                let t = std::f32::consts::PI * i as f32 / 12.0;
                pt(-0.32 * t.cos(), -0.04 + 0.32 * t.sin())
            }).collect();
            p.add(Shape::line(arc, st));
            p.line_segment([pt(0.0, 0.28), pt(0.0, 0.46)], st);
            if kind == "mic_off" {
                p.line_segment([pt(-0.43, -0.43), pt(0.43, 0.43)], st);
            }
        }
        "image" => {
            p.rect_stroke(Rect::from_min_max(pt(-0.45,-0.36), pt(0.45,0.36)), 2, st, StrokeKind::Inside);
            p.circle_filled(pt(-0.19,-0.12), s*0.06, col);
            p.add(Shape::line(vec![pt(-0.40,0.27), pt(-0.12,0.02), pt(0.03,0.14), pt(0.22,-0.07), pt(0.42,0.13)], st));
        }
        "keys" => {
            p.rect_stroke(Rect::from_min_max(pt(-0.46, -0.28), pt(0.46, 0.28)), CornerRadius::same(2), st, StrokeKind::Middle);
            for x in [-0.24, 0.0, 0.24] {
                p.circle_filled(pt(x, -0.08), 1.0, col);
            }
            p.line_segment([pt(-0.2, 0.12), pt(0.2, 0.12)], st);
        }
        "people" => {
            p.circle_stroke(pt(-0.14, -0.18), s * 0.15, st);
            p.circle_stroke(pt(0.22, -0.12), s * 0.12, st);
            let arc = |cx: f32, cy: f32, r: f32| -> Vec<Pos2> {
                (0..=10).map(|i| {
                    let t = std::f32::consts::PI * (1.0 + i as f32 / 10.0);
                    pt(cx + r * t.cos(), cy + r * t.sin() * 0.8)
                }).collect()
            };
            p.add(Shape::line(arc(-0.14, 0.4, 0.3), st));
            p.add(Shape::line(arc(0.24, 0.36, 0.22), st));
        }
        "speaker" | "speaker_off" => {
            p.add(Shape::closed_line(vec![pt(-0.42, -0.14), pt(-0.2, -0.14), pt(0.04, -0.36), pt(0.04, 0.36), pt(-0.2, 0.14), pt(-0.42, 0.14)], st));
            if kind == "speaker" {
                let arc: Vec<Pos2> = (0..=10).map(|i| {
                    let t = -0.9 + 1.8 * i as f32 / 10.0;
                    pt(0.1 + 0.24 * t.cos(), 0.24 * t.sin())
                }).collect();
                p.add(Shape::line(arc, st));
            } else {
                p.line_segment([pt(0.18, -0.16), pt(0.44, 0.16)], st);
                p.line_segment([pt(0.44, -0.16), pt(0.18, 0.16)], st);
            }
        }
        "pin" => {
            p.add(Shape::closed_line(vec![pt(-0.14, -0.42), pt(0.14, -0.42), pt(0.1, -0.08), pt(0.28, 0.1), pt(-0.28, 0.1), pt(-0.1, -0.08)], st));
            p.line_segment([pt(0.0, 0.1), pt(0.0, 0.46)], st);
        }
        "x" => {
            p.line_segment([pt(-0.3, -0.3), pt(0.3, 0.3)], st);
            p.line_segment([pt(0.3, -0.3), pt(-0.3, 0.3)], st);
        }
        "send" => {
            let st = Stroke::new(2.0, col);
            p.line_segment([pt(-0.34, 0.0), pt(0.34, 0.0)], st);
            p.add(Shape::line(vec![pt(0.04, -0.3), pt(0.34, 0.0), pt(0.04, 0.3)], st));
        }
        "search" => {
            p.circle_stroke(pt(-0.06, -0.06), s * 0.28, st);
            p.line_segment([pt(0.16, 0.16), pt(0.4, 0.4)], st);
        }
        _ => {}
    }
}

/// Okrągły przycisk-ikonka (hover = tło). `on` = podświetlony akcentem.
fn icon_btn(ui: &mut egui::Ui, kind: &str, on: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 8, al(look::ACCENT, 0.1));
    } else if resp.hovered() {
        p.rect_filled(rect, 8, Color32::from_rgb(26, 32, 51));
    }
    let col = if on { look::ACCENT } else if resp.hovered() { look::TEXT } else { look::DIM };
    icon(p, rect.center(), 16.0, kind, col);
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Mała kula Wignera (gradient z kółek).
fn mini_orb(p: &egui::Painter, c: Pos2, r: f32) {
    let deep = Color32::from_rgb(74, 43, 184);
    let mid = Color32::from_rgb(111, 124, 255);
    let hi = Color32::from_rgb(141, 235, 255);
    let lerp = |x: Color32, y: Color32, t: f32| {
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        Color32::from_rgb(m(x.r(), y.r()), m(x.g(), y.g()), m(x.b(), y.b()))
    };
    p.circle_filled(c, r * 1.5, al(mid, 0.12));
    let n = 12;
    for i in 0..n {
        let k = i as f32 / (n - 1) as f32;
        let col = if k < 0.5 { lerp(deep, mid, k / 0.5) } else { lerp(mid, hi, (k - 0.5) / 0.5) };
        p.circle_filled(c + vec2(-0.12, -0.15) * r * k, r * (1.0 - k * 0.85), col);
    }
}

/// Bąbelek z tekstem dopasowany do treści (max `maxw`). `right` = wyrównany do prawej.
#[allow(clippy::too_many_arguments)]
fn bubble(ui: &mut egui::Ui, text: &str, label: Option<(&str, Color32)>, fill: Color32, line: Color32, right: bool, side_icon: Option<(&str, &str)>, extra_dots: bool) -> egui::Response {
    let full = ui.available_width();
    let maxw = (full * 0.84).max(80.0);
    let font = FontId::proportional(14.0);
    let pad = vec2(12.0, 8.0);
    let galley = ui.painter().layout(text.to_owned(), font, look::TEXT, maxw - pad.x * 2.0);
    let lab = label.map(|(t, c)| ui.painter().layout_no_wrap(t.to_owned(), FontId::proportional(11.5), c));
    let lab_h = lab.as_ref().map_or(0.0, |g| g.size().y + 2.0);
    let dots_h = if extra_dots { 10.0 } else { 0.0 };
    let w = galley.size().x.max(lab.as_ref().map_or(0.0, |g| g.size().x)).max(if extra_dots { 34.0 } else { 0.0 }) + pad.x * 2.0;
    let h = galley.size().y + lab_h + dots_h + pad.y * 2.0;
    let icon_w = if side_icon.is_some() { 20.0 } else { 0.0 };
    let (row, resp) = ui.allocate_exact_size(vec2(full, h), Sense::hover());
    let x0 = if right { row.max.x - w } else { row.min.x };
    let rect = Rect::from_min_size(pos2(x0, row.min.y), vec2(w, h));
    let cr = if right {
        CornerRadius { nw: 14, ne: 14, sw: 14, se: 4 }
    } else {
        CornerRadius { nw: 14, ne: 14, sw: 4, se: 14 }
    };
    let p = ui.painter();
    p.rect_filled(rect, cr, fill);
    p.rect_stroke(rect, cr, Stroke::new(1.0, line), StrokeKind::Inside);
    let mut y = rect.min.y + pad.y;
    if let Some(g) = lab {
        p.galley(pos2(rect.min.x + pad.x, y), g, look::DIM);
        y += lab_h;
    }
    let text_rect = Rect::from_min_size(pos2(rect.min.x + pad.x, y), galley.size());
    if extra_dots {
        // „pisze dalej”: kursor
        let end = galley.rect.max;
        let cx = rect.min.x + pad.x + end.x + 3.0;
        p.rect_filled(Rect::from_min_size(pos2(cx.min(rect.max.x - 10.0), y + end.y - 15.0), vec2(6.0, 14.0)), 1, look::ACCENT);
    }
    if let Some((kind, tip)) = side_icon {
        let cx = if right { rect.min.x - icon_w / 2.0 - 2.0 } else { rect.max.x + icon_w / 2.0 + 2.0 };
        let c = pos2(cx, rect.max.y - 11.0);
        icon(p, c, 13.0, kind, look::FAINT);
        let hit = Rect::from_center_size(c, vec2(16.0, 16.0));
        ui.interact(hit, ui.scope_id().with(("chat_tip", rect.min.y as i64)), Sense::hover()).on_hover_text(tip);
    }
    let background = ui.interact(rect, resp.id.with("message"), Sense::click());
    let selection = ui.place(text_rect, egui::Label::new(galley).selectable(true));
    let message = selection.union(background);
    copy_menu(&message);
    message
}

// A secondary press can move egui's label cursor. Keep the settled selection
// for the popup before that press, including selections spanning several labels.
#[derive(Default)]
struct ChatSelection {
    viewport: Option<ViewportId>,
    selecting: bool,
    selected: String,
    menu_text: String,
    transcript: Option<Rect>,
    menu_at: Option<Pos2>,
}

impl egui::Plugin for ChatSelection {
    fn debug_name(&self) -> &'static str { "ChatSelection" }

    fn input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        self.menu_at = None;
        if self.viewport != Some(input.viewport_id) { return; }
        input.events.retain(|event| {
            if let egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, .. } = event
                && self.transcript.is_some_and(|rect| rect.contains(*pos))
            {
                if !pressed {
                    self.menu_at = Some(*pos);
                    self.menu_text.clone_from(&self.selected);
                }
                // A label treats every pointer press as the start of a new selection.
                return false;
            }
            true
        });
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        if self.viewport != Some(ui.ctx().viewport_id()) { return; }
        ui.input(|i| {
            if i.pointer.primary_pressed() || i.key_pressed(egui::Key::Escape) {
                self.selected.clear();
                self.selecting = false;
            }
            if i.pointer.is_decidedly_dragging() && i.pointer.primary_down()
                || (i.pointer.primary_released() && !i.pointer.primary_clicked())
                || i.pointer.button_double_clicked(egui::PointerButton::Primary)
                || i.pointer.button_triple_clicked(egui::PointerButton::Primary)
                || i.modifiers.shift
            {
                self.selecting = true;
            }
        });
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        if self.viewport != Some(ui.ctx().viewport_id()) { return; }
        if !ui.ctx().plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection() {
            self.selected.clear();
        } else if self.selecting {
            ui.ctx().output(|o| {
                for cmd in &o.commands {
                    if let egui::OutputCommand::TextSelectionSettled(text) = cmd {
                        self.selected.clone_from(text);
                    }
                }
            });
        }
    }
}

fn copy_menu(response: &egui::Response) {
    let at = response.ctx.plugin::<ChatSelection>().lock().menu_at;
    let open = at.is_some_and(|pos| response.interact_rect.contains(pos) && response.contains_pointer());
    let mut popup = egui::Popup::context_menu(response);
    if open { popup = popup.open_memory(egui::SetOpenCommand::Bool(true)); }
    popup.show(|ui| {
        let selection = ui.ctx().plugin::<ChatSelection>();
        let text = selection.lock().menu_text.clone();
        if ui.add_enabled(!text.is_empty(), egui::Button::new("Kopiuj")).clicked() {
            ui.ctx().copy_text(text);
            ui.close();
        }
    });
}

impl State {
    /// `WIGNER_CHAT=1` — czat otwarty od startu (zrzut ekranu panelu).
    pub(super) fn with_chat_demo(mut self) -> Self {
        if std::env::var("WIGNER_CHAT").is_ok() {
            self.chat.show(None, None);
            self.chat.pinned = true;
        }
        self
    }

    /// Najnowsza strona historii raz na połączenie (po restarcie asystenta bufor dalej jest w SQLite).
    fn chat_need_history(&mut self) {
        if self.model.connected.is_some() && !self.model.chat_loaded && self.chat.asked_for != Some(self.model.counters.connects) {
            self.chat.asked_for = Some(self.model.counters.connects);
            self.model.chat_loading = true;
            let _ = self.commander.send(&Command::ChatHistory { before: None, limit: Some(PAGE), all: self.chat.show_all });
        }
    }

    /// Kolejna, starsza strona (przewinięte do góry).
    fn chat_load_older(&mut self, content_h: f32) {
        if self.model.chat_loading || !self.model.chat_more || self.model.connected.is_none() {
            return;
        }
        let Some(oldest) = self.model.chat.first().map(|l| l.t) else { return };
        if self.commander.send(&Command::ChatHistory { before: Some(oldest), limit: Some(PAGE), all: self.chat.show_all }).is_ok() {
            self.model.chat_loading = true;
            self.chat.older_from_h = Some(content_h);
        }
    }

    pub(super) fn toggle_chat(&mut self, ctx: &egui::Context) {
        if self.chat.open {
            self.hide_chat();
        } else if !self.chat.just_hidden() {
            let cloud = ctx.input(|i| i.viewport().outer_rect);
            let monitor = ctx.input(|i| i.viewport().monitor_size);
            self.chat.show(cloud, monitor);
            self.chat_need_history();
        }
    }

    pub(super) fn receive_dictation(&mut self, msg: &ClientMsg) {
        use wigner_proto::event::EventKind;
        match msg {
            ClientMsg::Event(e) if !e.replay => match &e.kind {
                EventKind::ChatDictation { text } if self.chat.dictating => {
                    if !self.chat.input.is_empty() && !self.chat.input.ends_with(char::is_whitespace) {
                        self.chat.input.push(' ');
                    }
                    self.chat.input.push_str(text);
                }
                EventKind::ChatMic { armed: false } => {
                    self.chat.dictating = false;
                    self.chat.finishing_dictation = false;
                }
                _ => {}
            },
            ClientMsg::Disconnected { .. } => {
                self.chat.dictating = false;
                self.chat.finishing_dictation = false;
            }
            _ => {}
        }
    }

    fn set_dictation(&mut self, armed: bool) {
        match self.commander.send(&Command::SetChatMic { armed }) {
            Ok(()) => {
                self.chat.dictating = true;
                self.chat.finishing_dictation = !armed;
            }
            Err(e) => self.chat.image_error = Some(e),
        }
    }

    fn hide_chat(&mut self) {
        if self.chat.dictating && !self.chat.finishing_dictation { self.set_dictation(false); }
        self.chat.hide();
    }

    fn chat_send(&mut self) {
        if self.chat.dictating { return; }
        let text = self.chat.input.trim().to_owned();
        if self.chat.image_job.is_some() || (text.is_empty() && self.chat.attachment.is_none()) { return; }
        let image_jpeg = self.chat.attachment.as_ref().map(|(jpeg, _)| jpeg.clone());
        match self.commander.send(&Command::ChatSend { text, image_jpeg }) {
            Ok(()) => {
                self.chat.input.clear();
                self.chat.attachment = None;
                self.chat.image_error = None;
            }
            Err(e) => self.chat.image_error = Some(e),
        }
    }

    fn chat_ui(&mut self, ui: &mut egui::Ui) {
        self.chat_need_history();
        let ctx = ui.ctx().clone();
        // fokus: zamknij, gdy klikniesz gdzie indziej (chyba że przypięty)
        match ctx.input(|i| i.viewport().focused) {
            Some(true) => self.chat.had_focus = true,
            Some(false) if self.chat.had_focus && !self.chat.pinned && self.chat.image_job.is_none() && !self.chat.want_focus => {
                self.hide_chat();
                return;
            }
            _ => {}
        }
        if let Some(result) = self.chat.image_job.as_ref().and_then(|job| job.try_recv().ok()) {
            self.chat.image_job = None;
            self.chat.want_focus = true;
            match result {
                Ok(Some(image)) => {
                    let thumbnail = ctx.load_texture("chat-preview", image.thumbnail, Default::default());
                    self.chat.attachment = Some((image.jpeg, thumbnail));
                }
                Ok(None) => {}
                Err(e) => self.chat.image_error = Some(e),
            }
        }
        let pasted = ctx.input(|i| i.events.iter().find_map(|e| match e {
            egui::Event::PasteImage(image) => Some(image.clone()),
            _ => None,
        }));
        if let Some(image) = pasted { self.chat.load_image(&ctx, Some(image)); }
        if self.chat.want_focus {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hide_chat();
            return;
        }

        let outer = ui.max_rect();
        {
            let p = ui.painter();
            p.rect_filled(outer, 0, PANEL);
            p.rect_stroke(outer, 0, Stroke::new(1.0, Color32::from_rgb(42, 51, 80)), StrokeKind::Inside);
        }
        let inner = outer.shrink2(vec2(14.0, 10.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        let ui = &mut child;

        // ---- nagłówek (za niego można przeciągać okno). Uchwyt PRZED przyciskami — późniejsze
        // widżety leżą wyżej i to one dostają klik.
        let head_rect = Rect::from_min_size(inner.min, vec2(inner.width(), 32.0));
        let drag = ui.interact(head_rect, ui.scope_id().with("chat_drag"), Sense::drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            mini_orb(ui.painter(), r.center(), 9.0);
            let name = self.model.name.clone().unwrap_or_else(|| "Wigner".into());
            ui.label(egui::RichText::new(name).size(15.0).strong().color(look::TEXT));
            let mood = if self.model.connected.is_some() { assistant::mood_from(&self.model) } else { Mood::Dormant };
            let dot = match mood {
                Mood::Dormant => look::FAINT,
                Mood::Thinking | Mood::Pondering => look::AMBER,
                Mood::Speaking => look::ACCENT,
                _ => look::GREEN,
            };
            let (r, resp) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 6.0, al(dot, 0.18));
            ui.painter().circle_filled(r.center(), 3.5, dot);
            resp.on_hover_text(if self.model.connected.is_some() { mood.label() } else { "brak połączenia z asystentem" });
            let voice = self.model.voice_replies.unwrap_or(true);
            if icon_btn(ui, if voice { "speaker" } else { "speaker_off" }, voice,
                        if voice { "Odpowiada głosem — kliknij: tylko tekst" } else { "Odpowiada tylko tekstem — kliknij: głosem" }).clicked() {
                self.send(Command::SetVoiceReplies { enabled: !voice }, if voice { "bez głosu" } else { "odpowiedzi głosem" });
            }
            if let Some(listening) = self.model.listening.filter(|_| self.model.connected.is_some()) {
                let tip = if self.listening_change { "Zmieniam nasłuch…" }
                    else if listening { "Nasłuch włączony — kliknij, żeby wyłączyć" }
                    else { "Nasłuch wyłączony — kliknij, żeby włączyć" };
                let kind = if listening { "mic" } else { "mic_off" };
                if ui.add_enabled_ui(!self.listening_change, |ui| icon_btn(ui, kind, listening, tip)).inner.clicked() {
                    self.set_listening(!listening);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_btn(ui, "x", false, "Zwiń (Esc)").clicked() {
                    self.hide_chat();
                }
                let all = self.chat.show_all;
                if icon_btn(ui, "people", all, if all { "Ukryj rozmowę w pokoju" } else { "Pokaż też rozmowę w pokoju (nie do Wignera)" }).clicked() {
                    // inna lista od asystenta: od nowa, najnowsza strona
                    self.chat.show_all = !all;
                    self.chat.asked_for = None;
                    self.chat.older_from_h = None;
                    self.model.chat.clear();
                    self.model.chat_loaded = false;
                    self.model.chat_more = false;
                    self.model.chat_loading = false;
                }
                if icon_btn(ui, "pin", self.chat.pinned, if self.chat.pinned { "Odepnij" } else { "Przypnij (nie chowaj po kliknięciu obok)" }).clicked() {
                    self.chat.pinned = !self.chat.pinned;
                }
            });
        });
        if !self.chat.open {
            return;
        }
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.min.y + 4.0, Stroke::new(1.0, look::LINE_SOFT));
        ui.add_space(10.0);

        // ---- treść
        let font = FontId::proportional(14.0);
        let spacing = ui.spacing().item_spacing;
        let edit_frame = egui::Frame::new()
            .fill(look::FIELD)
            .stroke(Stroke::new(1.0, Color32::from_rgb(42, 51, 80)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin { left: 12, right: 8, top: 8, bottom: 8 });
        let margin = edit_frame.total_margin().sum();
        // Dwa przyciski po 30 px, wysyłka 34 px i trzy odstępy w wierszu.
        let edit_width = (ui.available_width() - 94.0 - 3.0 * spacing.x - margin.x).max(1.0);
        let line_h = ui.fonts_mut(|f| f.row_height(&font));
        let text_h = ui.painter().layout(self.chat.input.clone(), font.clone(), look::TEXT, edit_width).size().y;
        let edit_height = text_h.max(line_h).min((ui.available_height() * 0.4).clamp(line_h, 6.0 * line_h));
        let row_height = (edit_height + margin.y).max(34.0);
        let has_preview = self.chat.dictating || self.chat.attachment.is_some() || self.chat.image_error.is_some() || self.chat.image_job.is_some();
        let preview_h = if has_preview { 32.0 + spacing.y } else { 0.0 };
        let can_interrupt = self.model.speaking || self.model.thinking || self.model.operating;
        let actions_h = 28.0 + spacing.y;
        let body_h = (ui.available_height() - preview_h - actions_h - row_height - 10.0 - 2.0 * spacing.y).max(1.0);
        ui.allocate_ui(vec2(ui.available_width(), body_h), |ui| {
            ui.set_min_height(body_h);
            self.chat_talk(ui);
        });

        ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
            if can_interrupt {
                let stop = egui::Button::new(egui::RichText::new("■  Przerwij").color(look::RED))
                    .fill(look::RED.gamma_multiply(0.12))
                    .min_size(vec2(102.0, 28.0));
                if ui.add(stop).on_hover_text("Utnij mowę i zatrzymaj bieżące zadanie").clicked() {
                    self.send(Command::ChatInterrupt, "przerwij");
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let enabled = self.model.connected.is_some() && self.model.ready && !can_interrupt && !self.chat.dictating;
                let button = egui::Button::new(egui::RichText::new("Wtrąć się").color(look::ACCENT))
                    .fill(look::ACCENT.gamma_multiply(0.12))
                    .min_size(vec2(102.0, 28.0));
                if ui.add_enabled(enabled, button)
                    .on_hover_text("Wigner dorzuci swoje trzy grosze albo zacznie nowy temat. Szkic zostaje w polu.")
                    .clicked()
                {
                    self.send(Command::ChatInterject, "wtrąć się");
                }
            });
        });

        // ---- pole wpisywania
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.min.y + 2.0, Stroke::new(1.0, look::LINE_SOFT));
        ui.add_space(10.0);
        if has_preview {
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::left_to_right(Align::Center), |ui| {
                if let Some((_, tex)) = &self.chat.attachment {
                    ui.add(egui::Image::new(tex).max_size(vec2(64.0, 30.0)));
                    if icon_btn(ui, "x", false, "Usuń obraz").clicked() { self.chat.attachment = None; }
                }
                if self.chat.dictating {
                    ui.label(egui::RichText::new(if self.chat.finishing_dictation { "Kończę transkrypcję…" } else { "Dyktowanie · kliknij ■, aby zakończyć" }).color(look::ACCENT));
                }
                if let Some(error) = &self.chat.image_error {
                    ui.add(egui::Label::new(error).truncate()).on_hover_text(error);
                } else if self.chat.image_job.is_some() {
                    ui.label("Wczytywanie obrazu…");
                }
            });
        }
        ui.horizontal(|ui| {
            let active = self.chat.dictating;
            let listening = self.model.listening != Some(false);
            let can_record = self.model.connected.is_some() && self.model.ready && !self.model.muted && listening && !self.listening_change;
            ui.add_enabled_ui(!self.chat.finishing_dictation && (active || can_record), |ui| {
                let tip = if active { "Zakończ dyktowanie" } else { "Dyktuj do pola wiadomości" };
                if icon_btn(ui, if active { "stop" } else { "mic" }, active, tip).clicked() {
                    self.set_dictation(!active);
                }
            }).response.on_disabled_hover_text(if !listening { "Nasłuch wyłączony" }
                else if self.model.muted { "Mikrofon jest wyciszony" } else { "Mikrofon niedostępny" });
            if icon_btn(ui, "image", false, "Dodaj obraz z pliku (Ctrl+V ze schowka)").clicked() && self.chat.image_job.is_none() {
                self.chat.load_image(&ctx, None);
            }
            edit_frame.show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(edit_width, edit_height), Layout::top_down(Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt("chat_input_scroll")
                        .auto_shrink([false, false]).min_scrolled_height(0.0).max_height(edit_height)
                        .show(ui, |ui| {
                            let te = egui::TextEdit::multiline(&mut self.chat.input)
                                .id_salt("chat_input")
                                .frame(egui::Frame::new())
                                .font(font)
                                .text_color(look::TEXT)
                                .desired_rows(1)
                                .desired_width(ui.available_width())
                                .return_key(Some(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter)))
                                .hint_text(egui::RichText::new("Napisz do Wignera…").color(look::FAINT))
                                .margin(Margin::ZERO);
                            let resp = ui.add(te);
                            if self.chat.want_focus {
                                resp.request_focus();
                                self.chat.want_focus = false;
                            }
                            if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift) {
                                self.chat_send();
                            }
                        });
                });
            });
            let empty = self.chat.dictating || self.chat.image_job.is_some() || (self.chat.input.trim().is_empty() && self.chat.attachment.is_none());
            let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
            ui.painter().rect_filled(r, 9, if empty { Color32::from_rgb(26, 32, 51) } else { look::ACCENT });
            icon(ui.painter(), r.center(), 16.0, "send", if empty { look::FAINT } else { look::BG });
            if resp.on_hover_text("Wyślij (Enter)").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.chat_send();
            }
        });
    }

    /// Wątek: bąbelki + zwinięta rozmowa w pokoju + na żywo „myśli” / „mówi”; u góry doczytywanie.
    fn chat_talk(&mut self, ui: &mut egui::Ui) {
        {
            let plugin = ui.ctx().plugin_or_default::<ChatSelection>();
            let mut state = plugin.lock();
            state.viewport = Some(ui.ctx().viewport_id());
            state.transcript = Some(ui.available_rect_before_wrap().intersect(ui.clip_rect()));
        }
        // pożyczamy linie na czas rysowania (bez klonowania całej historii co klatkę)
        let all_items = std::mem::take(&mut self.model.chat);
        // na żywo przychodzi wszystko — bez „pokaż wszystko” gadanie w pokoju nie wchodzi do wątku
        let shown: Vec<ChatItem>;
        let items: &[ChatItem] = if self.chat.show_all {
            &all_items
        } else {
            shown = all_items.iter().filter(|l| is_talk(l)).cloned().collect();
            &shown
        };
        let live = self.model.thinking || self.model.speaking;
        let live_text = self.model.speaking_text.as_deref().filter(|text| {
            self.model.speaking && !text.is_empty() && !reply_in_history(items, self.model.speaking_chat_t, text)
        }).map(str::to_owned);
        let (loading, more) = (self.model.chat_loading, self.model.chat_more);
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true);
        if let Some(y) = self.chat.next_offset.take() {
            area = area.vertical_scroll_offset(y);
        }
        let out = area.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                if !items.is_empty() && (loading || more) {
                    look::centered_small(ui, "wczytuję starsze…", look::FAINT);
                } else if !items.is_empty() && self.model.chat_loaded {
                    look::centered_small(ui, "początek historii (ostatnie 365 dni)", look::FAINT);
                }
                if items.is_empty() && !live {
                    ui.add_space(40.0);
                    look::centered_small(ui, if self.model.connected.is_some() { "Jeszcze nic nie padło. Napisz albo powiedz „Wigner, …”." } else { "Brak połączenia z asystentem." }, look::FAINT);
                }
                let mut prev_t: Option<f64> = None;
                let mut i = 0;
                while i < items.len() {
                    let l = &items[i];
                    if prev_t.is_none_or(|p| l.t - p > GAP_S) {
                        let label = if day_label(l.t) == "DZIŚ" { clock(l.t) } else { format!("{} · {}", day_label(l.t), clock(l.t)) };
                        let g = ui.painter().layout_no_wrap(label, FontId::monospace(10.5), look::FAINT);
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 2.0), Sense::hover());
                        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.min.y), g, look::FAINT);
                    }
                    if !is_talk(l) {
                        // zbij kolejne linie „w pokoju” w jedną pigułkę
                        let start = i;
                        while i < items.len() && !is_talk(&items[i]) && (i == start || items[i].t - items[i - 1].t <= GAP_S) {
                            i += 1;
                        }
                        self.room_group(ui, &items[start..i]);
                        prev_t = Some(items[i - 1].t);
                        continue;
                    }
                    match l.kind.as_str() {
                        "assistant" => {
                            bubble(ui, &l.text, None, WIG_BG, WIG_LINE, false, None, false);
                        }
                        "typed" => {
                            bubble(ui, &l.text, None, TYPED_BG, TYPED_LINE, true, Some(("keys", "napisane")), false);
                        }
                        _ => {
                            let who = short_name(&l.who);
                            bubble(ui, &l.text, who.as_deref().map(|w| (w, look::DIM)), HEARD_BG, HEARD_LINE, true, Some(("mic", "powiedziane")), false);
                        }
                    }
                    prev_t = Some(l.t);
                    i += 1;
                }
                if let Some(t) = &live_text {
                    bubble(ui, t, None, WIG_BG, WIG_LINE, false, None, true);
                } else if self.model.thinking {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    let r = Rect::from_min_size(row.min, vec2(52.0, 30.0));
                    let p = ui.painter();
                    let cr = CornerRadius { nw: 14, ne: 14, sw: 4, se: 14 };
                    p.rect_filled(r, cr, WIG_BG);
                    p.rect_stroke(r, cr, Stroke::new(1.0, Color32::from_rgb(58, 46, 31)), StrokeKind::Inside);
                    let t = ui.input(|i| i.time) as f32;
                    for k in 0..3 {
                        let ph = ((t * 3.0 - k as f32 * 0.6).sin() * 0.5 + 0.5).max(0.25);
                        p.circle_filled(pos2(r.min.x + 16.0 + k as f32 * 10.0, r.center().y), 3.0, al(look::AMBER, ph));
                    }
                }
                ui.add_space(4.0);
            });
        self.model.chat = all_items;
        let content_h = out.content_size.y;
        // właśnie doszła starsza strona: przesuń widok o to, co doszło nad nim — zostajesz, gdzie byłeś
        if !self.model.chat_loading {
            if let Some(h0) = self.chat.older_from_h.take() {
                self.chat.next_offset = Some(out.state.clamped_offset().y + (content_h - h0).max(0.0));
            }
        }
        // przy samej górze (i jest co czytać) — dociągnij starsze
        if out.state.clamped_offset().y < 60.0 {
            self.chat_load_older(content_h);
        }
    }

    /// Pigułka „ludzie · N”; po kliknięciu rozwija linie rozmowy w pokoju.
    fn room_group(&mut self, ui: &mut egui::Ui, lines: &[ChatItem]) {
        let k = key(lines[0].t);
        let open = self.chat.expanded.contains(&k);
        let speech = lines.iter().filter(|l| l.kind != "sound").count();
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        let label = format!("{}", if speech > 0 { speech } else { lines.len() });
        let g = ui.painter().layout_no_wrap(label, FontId::proportional(12.0), look::FAINT);
        let pw = g.size().x + 38.0;
        let pill = Rect::from_center_size(row.center(), vec2(pw, 22.0));
        let p = ui.painter();
        let line = Stroke::new(1.0, look::LINE_SOFT);
        p.hline(row.min.x..=pill.min.x - 6.0, row.center().y, line);
        p.hline(pill.max.x + 6.0..=row.max.x, row.center().y, line);
        p.rect_filled(pill, 11, if resp.hovered() { Color32::from_rgb(20, 24, 36) } else { PANEL });
        p.rect_stroke(pill, 11, Stroke::new(1.0, look::LINE), StrokeKind::Inside);
        icon(p, pos2(pill.min.x + 14.0, pill.center().y), 13.0, "people", look::FAINT);
        p.galley(pos2(pill.min.x + 26.0, pill.center().y - g.size().y / 2.0), g, look::FAINT);
        let resp = resp.on_hover_text(if open { "Zwiń rozmowę w pokoju" } else { "Rozmowa w pokoju, nie do Wignera — pokaż" }).on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            if open {
                self.chat.expanded.remove(&k);
            } else {
                self.chat.expanded.insert(k);
            }
        }
        if open {
            egui::Frame::new()
                .stroke(Stroke::new(1.0, look::LINE))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for l in lines {
                        let mut job = egui::text::LayoutJob::default();
                        let f = |c: Color32| egui::TextFormat { font_id: FontId::proportional(13.0), color: c, ..Default::default() };
                        if let Some(w) = short_name(&l.who) {
                            job.append(&format!("{w}: "), 0.0, f(look::VIOLET));
                        }
                        job.append(&l.text, 0.0, f(look::FAINT));
                        job.wrap.max_width = ui.available_width();
                        copy_menu(&ui.add(egui::Label::new(job).selectable(true)));
                    }
                });
        }
    }

}

/// „Józef (głos 2)” → „Józef”; „głos 3” zostaje; pusty → None.
fn short_name(who: &str) -> Option<String> {
    let w = who.trim();
    if w.is_empty() || w.starts_with("człowiek") {
        return None;
    }
    Some(w.split(" (").next().unwrap_or(w).to_owned())
}


#[cfg(test)]
mod chat_reply_tests {
    use super::*;

    #[test]
    fn double_click_copies_only_the_selected_word() {
        let ctx = egui::Context::default();
        ctx.add_plugin(ChatSelection { viewport: Some(ctx.viewport_id()), transcript: Some(Rect::EVERYTHING), ..Default::default() });
        let mut word = egui::Pos2::ZERO;
        let mut frame = |time, events| {
            let input = egui::RawInput { time: Some(time), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let response = bubble(ui, "jeden dwa trzy", None, WIG_BG, WIG_LINE, false, None, false);
                let prefix = ui.painter().layout_no_wrap("jeden d".into(), FontId::proportional(14.0), look::TEXT);
                word = pos2(response.rect.left() + 12.0 + prefix.size().x, response.rect.center().y);
            });
            out.textures_delta.clear();
            (word, out.platform_output.commands)
        };
        let (pos, _) = frame(0.0, vec![]);
        for (index, pressed) in [true, false, true, false].into_iter().enumerate() {
            frame(0.05 * (index + 1) as f64, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE },
            ]);
        }
        let (_, commands) = frame(0.25, vec![egui::Event::Copy]);
        assert!(commands.iter().any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(t) if t == "dwa")));
        let mouse = |pos, button, pressed| vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE },
        ];
        frame(0.35, mouse(pos, egui::PointerButton::Secondary, true));
        frame(0.40, mouse(pos, egui::PointerButton::Secondary, false));
        // A native copy while the popup is open reads the live, painted selection.
        let (_, open_menu) = frame(0.45, vec![egui::Event::Copy]);
        assert!(open_menu.iter().any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(t) if t == "dwa")));
        let item = pos + vec2(20.0, 12.0);
        frame(0.50, mouse(item, egui::PointerButton::Primary, true));
        let (_, commands) = frame(0.55, mouse(item, egui::PointerButton::Primary, false));
        assert!(commands.iter().any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(t) if t == "dwa")));
    }

    #[test]
    fn chat_image_round_trips_as_jpeg_with_a_thumbnail() {
        use base64::Engine;
        let pixels = image::RgbaImage::from_pixel(2100, 100, image::Rgba([0, 0, 0, 0]));
        let ready = prepare_image(pixels.into()).unwrap();
        let data = base64::engine::general_purpose::STANDARD.decode(ready.jpeg).unwrap();
        let jpeg = image::load_from_memory(&data).unwrap().to_rgb8();
        assert_eq!(jpeg.width(), 2048);
        assert!(jpeg.get_pixel(0, 0).0.iter().all(|c| *c > 250));
        assert!(ready.thumbnail.width() <= 80);
    }

    #[test]
    fn history_replaces_partial_speech_only_for_the_same_reply() {
        let reply = ChatItem {
            t: 12.0, kind: "assistant".into(), text: "Tak. Druga część.".into(),
            who: String::new(), to_me: false,
        };
        let items = [reply];
        assert!(!reply_in_history(&[], Some(12.0), "Tak."));
        assert!(reply_in_history(&items, Some(12.0), "Tak."));
        assert!(!reply_in_history(&items, Some(25.0), "Tak."));
    }
}
