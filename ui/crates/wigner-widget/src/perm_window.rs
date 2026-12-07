//! Okienko „Wigner prosi o zgodę” (tryb agenta): małe, zawsze na wierzchu, w prawym dolnym rogu nad paskiem
//! zadań. Nie kradnie fokusu (na prezentacji strzałki dalej idą do PowerPointa) — klik działa i bez niego.
//! Odpowiedź: przyciski, Enter / Esc (gdy ma fokus) albo głosem „tak / nie / zawsze” (rozstrzyga asystent).

use super::*;
use wigner_proto::model::PermReq;

const PERM_VIEWPORT: &str = "wigner-perm";
const SIZE: [f32; 2] = [408.0, 214.0];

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
            .with_transparent(false)
            .with_has_shadow(false)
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
            });
        }
        self
    }

    /// Najstarsza żywa prośba (i ile jeszcze czeka).
    pub(super) fn perm_open(&self) -> Option<(PermReq, usize)> {
        let count = self.model.perm_requests.len() + usize::from(self.perm_demo.is_some());
        self.model.perm_requests.first().or(self.perm_demo.as_ref()).cloned().map(|r| (r, count))
    }

    fn perm_ui(&mut self, ui: &mut egui::Ui) {
        let Some((r, n)) = self.perm_open() else { return };
        let rect = ui.max_rect();
        let plum = Color32::from_rgb(204, 177, 255);
        let painter = ui.painter();
        painter.rect_filled(rect, 0, Color32::from_rgb(17, 15, 23));
        // Lekki gradient u góry zostaje w granicach nieprzezroczystego okna.
        let mut mesh = egui::Mesh::default();
        for (pt, color) in [
            (rect.left_top(), Color32::from_rgb(31, 24, 42)),
            (rect.right_top(), Color32::from_rgb(48, 32, 57)),
            (rect.right_bottom(), Color32::from_rgb(18, 16, 23)),
            (rect.left_bottom(), Color32::from_rgb(18, 16, 23)),
        ] {
            mesh.colored_vertex(pt, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(mesh);
        let inner = rect.shrink2(egui::vec2(20.0, 14.0));
        let mut footer = inner;
        footer.min.y = footer.max.y - 34.0;
        let mut body = inner;
        body.max.y = footer.top() - 9.0;
        let details_id = ui.make_persistent_id(("permission_details", &r.id));
        let details = ui.data(|d| d.get_temp::<bool>(details_id).unwrap_or(false));
        let mut answer = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(egui::vec2(18.0, 24.0), egui::Sense::hover());
                look::spark(ui.painter(), mark.center(), 8.5, plum);
                ui.label(egui::RichText::new("Wigner").strong().color(look::TEXT));
                if n > 1 {
                    ui.label(egui::RichText::new(format!("{n} w kolejce")).size(11.0).color(look::DIM));
                }
                if !r.note.is_empty() || r.always.is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if details { "Wróć" } else { "•••" };
                        if ui.add(egui::Button::new(egui::RichText::new(label).color(plum))
                            .frame(false).min_size(egui::vec2(36.0, 24.0))).on_hover_text("Więcej opcji").clicked() {
                            ui.data_mut(|d| d.insert_temp(details_id, !details));
                        }
                    });
                }
            });
            ui.add_space(7.0);
            egui::ScrollArea::vertical().id_salt(("perm_body", &r.id, details))
                .max_height(ui.available_height()).show(ui, |ui| {
                if details {
                    if !r.note.is_empty() {
                        ui.add(egui::Label::new(egui::RichText::new(&r.note).color(look::TEXT2)).wrap());
                    }
                    if let Some(rule) = &r.always {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(format!("Stała zgoda · {rule}")).size(12.5).color(plum));
                        if ui.button("Zawsze pozwalaj").clicked() {
                            answer = Some("always");
                        }
                    }
                } else {
                    ui.add(egui::Label::new(egui::RichText::new(&r.title).font(look::light(26.0)).color(look::TEXT)).wrap());
                    ui.add_space(5.0);
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            let top = ui.cursor().min;
                            let response = ui.add(egui::Label::new(egui::RichText::new(&r.detail).monospace().color(look::TEXT2)).wrap());
                            ui.painter().vline(top.x - 8.0, response.rect.y_range(), egui::Stroke::new(2.0, plum));
                        });
                }
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(footer).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            if decision_icon(ui, false, plum).clicked() {
                answer = Some("deny");
            }
            if decision_icon(ui, true, plum).clicked() {
                answer = Some("allow");
            }
            if !details && let Some(rule) = &r.always {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Zawsze…").color(look::DIM))
                        .frame(false)).on_hover_text(rule).clicked() {
                        ui.data_mut(|d| d.insert_temp(details_id, true));
                    }
                });
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            answer = Some("deny");
        } else if answer.is_none() && ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            answer = Some("allow");
        }
        if let Some(d) = answer {
            let what = match d {
                "allow" => "zgoda",
                "always" => "zgoda na zawsze",
                _ => "odmowa",
            };
            self.send(Command::PermAnswer { id: r.id.clone(), decision: d.into() }, what);
            // Dopiero perm_done usuwa prośbę z kolejki.
        }
    }
}

/// Zwykły przycisk egui zachowuje obsługę klawiatury, a znak rysujemy niezależnie od czcionki.
fn decision_icon(ui: &mut egui::Ui, allow: bool, accent: Color32) -> egui::Response {
    let (label, tip, fill, ink) = if allow {
        ("Pozwól raz", "Pozwól raz (Enter)", accent, Color32::from_rgb(44, 27, 61))
    } else {
        ("Odmów", "Odmów (Esc)", Color32::from_rgb(48, 41, 58), look::TEXT2)
    };
    let response = ui.add(egui::Button::new("").min_size(egui::vec2(36.0, 34.0))
        .corner_radius(12).fill(fill).stroke(egui::Stroke::NONE));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let center = response.rect.center();
    let stroke = egui::Stroke::new(2.0, ink);
    let point = |x, y| center + egui::vec2(x, y);
    let painter = ui.painter();
    if allow {
        painter.add(egui::Shape::line(vec![point(-7.0, 0.0), point(-2.0, 5.0), point(7.0, -5.0)], stroke));
    } else {
        painter.line_segment([point(-4.5, -4.5), point(4.5, 4.5)], stroke);
        painter.line_segment([point(-4.5, 4.5), point(4.5, -4.5)], stroke);
    }
    if response.hovered() || response.has_focus() {
        painter.rect_stroke(response.rect, 12, egui::Stroke::new(1.5, look::TEXT), egui::StrokeKind::Inside);
    }
    response.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}
