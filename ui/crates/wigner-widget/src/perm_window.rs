//! Okienko „Wigner prosi o zgodę” (tryb agenta): małe, zawsze na wierzchu, w prawym dolnym rogu nad paskiem
//! zadań. Nie kradnie fokusu (na prezentacji strzałki dalej idą do PowerPointa) — klik działa i bez niego.
//! Odpowiedź: przyciski, Enter / Esc (gdy ma fokus) albo głosem „tak / nie / zawsze” (rozstrzyga asystent).

use super::*;
use wigner_proto::model::PermReq;

const PERM_VIEWPORT: &str = "wigner-perm";
const SIZE: [f32; 2] = [480.0, 244.0];

impl WidgetApp {
    pub(super) fn perm_window(&self, ctx: &egui::Context) {
        let shooting = self.st.lock().map(|s| s.shooting).unwrap_or(false);
        let m = ctx.input(|i| i.viewport().monitor_size).unwrap_or(egui::vec2(1920.0, 1080.0));
        let pos = if shooting { [-4000.0, -4000.0] } else { [m.x - SIZE[0] - 18.0, m.y - SIZE[1] - 58.0] };
        let builder = egui::ViewportBuilder::default()
            .with_title("Wigner prosi o zgodę")
            .with_icon(crate::app_icon())
            .with_inner_size(SIZE)
            .with_position(pos)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let st = self.st.clone();
        ctx.show_viewport_deferred(ViewportId::from_hash_of(PERM_VIEWPORT), builder, move |ui, _class| {
            let Ok(mut s) = st.lock() else { return };
            egui::CentralPanel::no_frame().show(ui, |ui| s.perm_ui(ui));
            if s.shooting && !s.prefs_open {
                let ctx = ui.ctx().clone();
                s.take_screenshot(&ctx);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        });
    }
}

impl State {
    /// `WIGNER_PERM_DEMO=1` — przykładowa prośba do zrzutu ekranu okienka.
    pub(super) fn with_perm_demo(mut self) -> Self {
        if std::env::var("WIGNER_PERM_DEMO").is_ok() {
            self.perm_demo = Some(PermReq {
                id: "demo".into(),
                tool: "Bash".into(),
                title: "Uruchomić polecenie?".into(),
                detail: "du -sh ~/Downloads".into(),
                note: "sprawdzić, ile zajmuje folder Pobrane".into(),
                always: Some("polecenie „du …”".into()),
                deadline: now_unix() + 60.0,
                timeout_s: 60.0,
            });
        }
        self
    }

    /// Najstarsza żywa prośba (i ile jeszcze czeka).
    pub(super) fn perm_open(&self) -> Option<(PermReq, usize)> {
        let now = now_unix();
        let mut live: Vec<PermReq> = self.model.perm_requests.iter().filter(|r| r.deadline > now).cloned().collect();
        if let Some(d) = &self.perm_demo {
            live.push(PermReq { deadline: now + 42.0, ..d.clone() });   // tylko do zrzutów (WIGNER_PERM_DEMO)
        }
        let n = live.len();
        live.into_iter().next().map(|r| (r, n))
    }

    fn perm_ui(&mut self, ui: &mut egui::Ui) {
        let Some((r, n)) = self.perm_open() else { return };
        let now = now_unix();
        let rect = ui.max_rect().shrink(8.0);
        {
            let p = ui.painter();
            for (k, a) in [(10.0, 30u8), (5.0, 50u8)] {
                p.rect_filled(rect.expand(k * 0.4).translate(egui::vec2(0.0, k * 0.5)), 26, Color32::from_black_alpha(a));
            }
            p.rect_filled(rect, 22, Color32::from_rgb(10, 12, 20));
            p.rect_stroke(rect, 22, egui::Stroke::new(1.0, look::VIOLET.gamma_multiply(0.38)), egui::StrokeKind::Inside);
            // czas do odmowy: cienki pasek u dołu karty
            let frac = ((r.deadline - now) / r.timeout_s.max(1.0) as f64).clamp(0.0, 1.0) as f32;
            let y = rect.bottom() - 1.5;
            let x0 = rect.left() + 22.0;
            let x1 = x0 + (rect.width() - 44.0) * frac;
            p.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], egui::Stroke::new(2.0, look::VIOLET.gamma_multiply(0.7)));
        }
        let mut answer: Option<&str> = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(22.0, 16.0))), |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
            ui.horizontal(|ui| {
                let (d, _) = ui.allocate_exact_size(egui::vec2(12.0, 14.0), egui::Sense::hover());
                let pulse = 0.5 + 0.5 * (now as f32 * 3.0).sin();
                ui.painter().circle_filled(d.center(), 6.5, look::VIOLET.gamma_multiply(0.12 + 0.12 * pulse));
                ui.painter().circle_filled(d.center(), 3.5, look::VIOLET);
                ui.label(egui::RichText::new("WIGNER PROSI O ZGODĘ").font(egui::FontId::monospace(10.5)).color(Color32::from_rgb(185, 168, 255)).extra_letter_spacing(1.6));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{} s", (r.deadline - now).ceil().max(0.0) as u64)).font(egui::FontId::monospace(11.0)).color(look::FAINT));
                    if n > 1 {
                        ui.label(egui::RichText::new(format!("+{} w kolejce", n - 1)).size(11.0).color(look::FAINT));
                    }
                });
            });
            ui.add_space(2.0);
            ui.label(egui::RichText::new(&r.title).font(look::light(21.0)).color(look::TEXT));
            egui::Frame::new()
                .fill(look::FIELD)
                .stroke(egui::Stroke::new(1.0, Color32::from_rgb(30, 35, 51)))
                .corner_radius(12)
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(58.0).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&r.detail).font(egui::FontId::monospace(12.5)).color(Color32::from_rgb(207, 247, 255))).wrap());
                    });
                });
            if !r.note.is_empty() {
                let note: String = r.note.chars().take(150).collect();
                ui.add(egui::Label::new(egui::RichText::new(note).size(12.5).color(look::DIM)).wrap());
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if look::primary_sm(ui, "Pozwól", true).clicked() {
                    answer = Some("allow");
                }
                if let Some(a) = &r.always {
                    let short: String = a.chars().take(30).collect();
                    let label = if a.chars().count() > 30 { format!("Zawsze: {short}…") } else { format!("Zawsze: {short}") };
                    if look::ghost(ui, &label, look::ACCENT).on_hover_text(format!("zapamiętaj: {a} — bez pytania następnym razem")).clicked() {
                        answer = Some("always");
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if look::ghost(ui, "Odmów", Color32::from_rgb(255, 138, 156)).clicked() {
                        answer = Some("deny");
                    }
                });
            });
            ui.label(egui::RichText::new("albo powiedz: tak · nie · zawsze").size(11.5).color(Color32::from_rgb(94, 102, 128)));
        });
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            answer = Some("allow");
        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            answer = Some("deny");
        }
        if let Some(d) = answer {
            let what = match d {
                "allow" => "zgoda",
                "always" => "zgoda na zawsze",
                _ => "odmowa",
            };
            self.send(Command::PermAnswer { id: r.id.clone(), decision: d.into() }, what);
            // od razu chowamy (asystent i tak zaraz przyśle perm_done)
            self.model.perm_requests.retain(|x| x.id != r.id);
        }
    }
}
