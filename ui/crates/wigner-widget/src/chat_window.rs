//! Czat z Wignerem: panel wysuwany obok chmury (klik w kulę, Ctrl+Alt+Space, tray).
//!
//! Dwie zakładki: „Rozmowa” (ostatnie 24 h z bufora transkrypcji, na żywo) i „Historia” (te same linie
//! pocięte na rozmowy po przerwach, z wyszukiwarką). Wiadomość wpisana tu idzie do mózgu bez bramki,
//! jak „Wigner, …”. Rozmowa w pokoju, która nie była do Wignera, zwija się w szarą pigułkę z liczbą.
//! Projekt: kanwa „Wigner — historia i czat tekstowy”.

use std::collections::HashSet;

use super::*;
use eframe::egui::{pos2, vec2, Align, CornerRadius, FontId, Key, Layout, Margin, Pos2, Rect, Sense, Shape, Stroke, StrokeKind};
use wigner_proto::event::ChatItem;

const CHAT_VIEWPORT: &str = "wigner-chat";
pub(super) const CHAT_SIZE: [f32; 2] = [420.0, 620.0];
/// Przerwa, po której zaczyna się nowa rozmowa (separator z godziną, osobny wpis w historii).
const GAP_S: f64 = 15.0 * 60.0;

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
    tab: usize,
    input: String,
    search: String,
    pinned: bool,
    pos: Option<[f32; 2]>,
    had_focus: bool,
    want_focus: bool,
    /// Dla którego połączenia (licznik `connects`) poprosiliśmy już o historię.
    asked_for: Option<u64>,
    /// Rozwinięte pigułki „rozmowa w pokoju” (czas pierwszej linii).
    expanded: HashSet<u64>,
    /// Przewiń rozmowę do tej chwili (klik w historii).
    jump: Option<f64>,
    /// Okno raz stworzone żyje dalej (tylko chowane) — tworzenie od nowa miga pustym oknem.
    pub created: bool,
    /// Widoczność ostatnio wysłana do okna.
    shown: Option<bool>,
    /// Kiedy schowany (klik w kulę najpierw zabiera fokus i chowa — ten sam klik nie może otworzyć od nowa).
    hidden_at: Option<std::time::Instant>,
}

impl Chat {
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
        self.created = true;
        self.had_focus = false;
        self.want_focus = true;
        self.tab = 0;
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
            if let Some(p) = self.pos {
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

fn chat_id() -> ViewportId {
    ViewportId::from_hash_of(CHAT_VIEWPORT)
}

impl WidgetApp {
    pub(super) fn chat_window(&self, ctx: &egui::Context) {
        let (pos, shooting, open) = match self.st.lock() {
            Ok(s) => (s.chat.pos.unwrap_or([200.0, 200.0]), s.shooting, s.chat.open),
            Err(_) => return,
        };
        let pos = if shooting { [-4000.0, -4000.0] } else { pos };
        // Nieprzezroczyste: przezroczyste okno bez WS_EX_LAYERED (patrz zorder.rs) daje białą obwódkę.
        let builder = egui::ViewportBuilder::default()
            .with_title("Wigner — czat")
            .with_icon(crate::app_icon())
            .with_inner_size(CHAT_SIZE)
            .with_position(pos)
            .with_visible(open)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let st = self.st.clone();
        ctx.show_viewport_deferred(chat_id(), builder, move |ui, _class| {
            let Ok(mut s) = st.lock() else { return };
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                s.chat.hide();
            }
            if !s.chat.open {
                // schowane: nic nie rysujemy, root pokaże okno komendą
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
                return;
            }
            s.tick();
            egui::CentralPanel::no_frame().show(ui, |ui| s.chat_ui(ui));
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
        "mic" => {
            p.rect_stroke(Rect::from_min_max(pt(-0.16, -0.46), pt(0.16, 0.12)), CornerRadius::same((s * 0.16) as u8), st, StrokeKind::Middle);
            let arc: Vec<Pos2> = (0..=12).map(|i| {
                let t = std::f32::consts::PI * i as f32 / 12.0;
                pt(-0.32 * t.cos(), -0.04 + 0.32 * t.sin())
            }).collect();
            p.add(Shape::line(arc, st));
            p.line_segment([pt(0.0, 0.28), pt(0.0, 0.46)], st);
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
    p.galley(pos2(rect.min.x + pad.x, y), galley.clone(), look::TEXT);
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
    resp
}

impl State {
    /// `WIGNER_CHAT=1` — czat otwarty od startu (zrzut ekranu panelu).
    pub(super) fn with_chat_demo(mut self) -> Self {
        if std::env::var("WIGNER_CHAT").is_ok() {
            self.chat.show(None, None);
            self.chat.pinned = true;
            if std::env::var("WIGNER_CHAT").as_deref() == Ok("historia") {
                self.chat.tab = 1;
            }
        }
        self
    }

    /// Prośba o historię raz na połączenie (po restarcie asystenta bufor dalej jest w SQLite).
    fn chat_need_history(&mut self) {
        if self.model.connected.is_some() && !self.model.chat_loaded && self.chat.asked_for != Some(self.model.counters.connects) {
            self.chat.asked_for = Some(self.model.counters.connects);
            let _ = self.commander.send(&Command::ChatHistory);
        }
    }

    pub(super) fn toggle_chat(&mut self, ctx: &egui::Context) {
        if self.chat.open {
            self.chat.hide();
        } else if !self.chat.just_hidden() {
            let cloud = ctx.input(|i| i.viewport().outer_rect);
            let monitor = ctx.input(|i| i.viewport().monitor_size);
            self.chat.show(cloud, monitor);
            self.chat_need_history();
        }
    }

    fn chat_send(&mut self) {
        let text = self.chat.input.trim().to_owned();
        if text.is_empty() {
            return;
        }
        match self.commander.send(&Command::ChatSend { text }) {
            Ok(()) => self.chat.input.clear(),
            Err(e) => self.cmd_status = Some((now_unix(), Err(e))),
        }
        self.chat.tab = 0;
        self.chat.jump = None;
    }

    fn chat_ui(&mut self, ui: &mut egui::Ui) {
        self.chat_need_history();
        let ctx = ui.ctx().clone();
        // fokus: zamknij, gdy klikniesz gdzie indziej (chyba że przypięty)
        match ctx.input(|i| i.viewport().focused) {
            Some(true) => self.chat.had_focus = true,
            Some(false) if self.chat.had_focus && !self.chat.pinned => {
                self.chat.hide();
                return;
            }
            _ => {}
        }
        if self.chat.want_focus {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.chat.hide();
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_btn(ui, "x", false, "Zwiń (Esc)").clicked() {
                    self.chat.hide();
                }
                if icon_btn(ui, "pin", self.chat.pinned, if self.chat.pinned { "Odepnij" } else { "Przypnij (nie chowaj po kliknięciu obok)" }).clicked() {
                    self.chat.pinned = !self.chat.pinned;
                }
                ui.add_space(4.0);
                if let Some(i) = look::segmented_sm(ui, "chat_tabs", &["Rozmowa", "Historia"], self.chat.tab) {
                    self.chat.tab = i;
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
        let footer_h = 58.0;
        let body_h = (ui.available_height() - footer_h).max(60.0);
        ui.allocate_ui(vec2(ui.available_width(), body_h), |ui| {
            ui.set_min_height(body_h);
            if self.chat.tab == 0 {
                self.chat_talk(ui);
            } else {
                self.chat_history_ui(ui);
            }
        });

        // ---- pole wpisywania
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.min.y + 2.0, Stroke::new(1.0, look::LINE_SOFT));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let voice = self.model.voice_replies.unwrap_or(true);
            if icon_btn(ui, if voice { "speaker" } else { "speaker_off" }, voice,
                        if voice { "Odpowiada głosem — kliknij: tylko tekst" } else { "Odpowiada tylko tekstem — kliknij: głosem" }).clicked() {
                self.send(Command::SetVoiceReplies { enabled: !voice }, if voice { "bez głosu" } else { "odpowiedzi głosem" });
            }
            let w = ui.available_width() - 40.0;
            let frame = egui::Frame::new()
                .fill(look::FIELD)
                .stroke(Stroke::new(1.0, Color32::from_rgb(42, 51, 80)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin { left: 12, right: 8, top: 8, bottom: 8 });
            frame.show(ui, |ui| {
                let te = egui::TextEdit::multiline(&mut self.chat.input)
                    .id_salt("chat_input")
                    .frame(egui::Frame::new())
                    .font(FontId::proportional(14.0))
                    .text_color(look::TEXT)
                    .desired_rows(1)
                    .desired_width(w - 22.0)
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
            let empty = self.chat.input.trim().is_empty();
            let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
            ui.painter().rect_filled(r, 9, if empty { Color32::from_rgb(26, 32, 51) } else { look::ACCENT });
            icon(ui.painter(), r.center(), 16.0, "send", if empty { look::FAINT } else { look::BG });
            if resp.on_hover_text("Wyślij (Enter)").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.chat_send();
            }
        });
    }

    /// Zakładka „Rozmowa”: bąbelki + zwinięta rozmowa w pokoju + na żywo „myśli” / „mówi”.
    fn chat_talk(&mut self, ui: &mut egui::Ui) {
        let items = self.model.chat.clone();
        let live = self.model.thinking || self.model.speaking;
        let live_text = self.model.speaking_text.clone().filter(|t| {
            live && !t.is_empty() && items.iter().rev().find(|l| l.kind == "assistant").is_none_or(|l| l.text != *t || l.t < now_unix() - 60.0)
        });
        let jump = self.chat.jump.take();
        let mut stick = jump.is_none();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(stick)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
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
                    if jump.is_some_and(|j| (l.t - j).abs() < 1e-6) {
                        let r = ui.min_rect();
                        ui.scroll_to_rect(Rect::from_min_size(pos2(r.min.x, ui.cursor().min.y), vec2(1.0, 1.0)), Some(Align::Min));
                        stick = false;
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
                        ui.label(job);
                    }
                });
        }
    }

    /// Zakładka „Historia”: rozmowy (cięte po przerwach), wyszukiwarka, klik = skok do rozmowy.
    fn chat_history_ui(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(look::FIELD)
            .stroke(Stroke::new(1.0, look::LINE))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin { left: 30, right: 10, top: 7, bottom: 7 })
            .show(ui, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.chat.search)
                        .frame(egui::Frame::new())
                        .font(FontId::proportional(13.5))
                        .text_color(look::TEXT)
                        .desired_width(ui.available_width())
                        .hint_text(egui::RichText::new("Szukaj…").color(look::FAINT))
                        .margin(Margin::ZERO),
                );
                icon(ui.painter(), pos2(r.rect.min.x - 15.0, r.rect.center().y), 14.0, "search", look::FAINT);
            });
        ui.add_space(6.0);

        // rozmowy: kawałki między przerwami > GAP_S, tylko te z czymś do Wignera
        let items = &self.model.chat;
        let mut sessions: Vec<(usize, usize)> = Vec::new();
        let mut s0 = 0;
        for i in 1..=items.len() {
            if i == items.len() || items[i].t - items[i - 1].t > GAP_S {
                if items[s0..i].iter().any(is_talk) {
                    sessions.push((s0, i));
                }
                s0 = i;
            }
        }
        let q = self.chat.search.trim().to_lowercase();
        let mut jump = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut last_day = String::new();
            let mut shown = 0;
            for &(a, b) in sessions.iter().rev() {
                let part = &items[a..b];
                if !q.is_empty() && !part.iter().any(|l| l.text.to_lowercase().contains(&q) || l.who.to_lowercase().contains(&q)) {
                    continue;
                }
                let first = part.iter().find(|l| l.kind == "typed" || (l.to_me && l.kind == "heard")).or(part.first());
                let last_reply = part.iter().rev().find(|l| l.kind == "assistant");
                let day = day_label(part[0].t);
                if day != last_day {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&day).font(FontId::monospace(10.5)).color(look::FAINT).extra_letter_spacing(2.0));
                    last_day = day;
                }
                let title = first.map(|l| l.text.clone()).unwrap_or_default();
                let sub = last_reply.map(|l| l.text.clone()).unwrap_or_default();
                if session_row(ui, &title, &sub, &clock(part[0].t)).clicked() {
                    jump = first.map(|l| l.t);
                }
                shown += 1;
            }
            if shown == 0 {
                ui.add_space(30.0);
                look::centered_small(ui, if q.is_empty() { "Pusto — historia trzyma ostatnie 24 h." } else { "Nic takiego nie padło." }, look::FAINT);
            }
        });
        if let Some(t) = jump {
            self.chat.jump = Some(t);
            self.chat.tab = 0;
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

fn session_row(ui: &mut egui::Ui, title: &str, sub: &str, when: &str) -> egui::Response {
    let w = ui.available_width();
    let trunc = |s: &str, n: usize| {
        let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if s.chars().count() > n { format!("{}…", s.chars().take(n).collect::<String>()) } else { s }
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 10, Color32::from_rgb(17, 21, 34));
    }
    let tg = p.layout_no_wrap(when.to_owned(), FontId::proportional(12.0), look::FAINT);
    let tw = tg.size().x;
    p.galley(pos2(rect.max.x - 12.0 - tw, rect.min.y + 9.0), tg, look::FAINT);
    let g1 = p.layout(trunc(title, 60), FontId::proportional(13.5), look::TEXT, w - 36.0 - tw);
    let g1 = if g1.rows.len() > 1 { p.layout_no_wrap(trunc(title, 34), FontId::proportional(13.5), look::TEXT) } else { g1 };
    p.galley(pos2(rect.min.x + 12.0, rect.min.y + 8.0), g1, look::TEXT);
    let g2 = p.layout_no_wrap(trunc(sub, 50), FontId::proportional(12.5), look::DIM);
    p.with_clip_rect(rect.shrink(4.0)).galley(pos2(rect.min.x + 12.0, rect.min.y + 28.0), g2, look::DIM);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
