//! Okno ustawień: pasek nawigacji po lewej + strony. Projekt: kanwa „Wigner · panel ustawień 2099”,
//! rząd „Redesign · nawigacja zamiast jednej ściany”.

use super::*;
use wigner_proto::event::{Profile, SituationAction, TaskKind};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Page {
    #[default]
    Assistant,
    Hearing,
    Personal,
    Now,
    Reminders,
    Watchers,
    Integrations,
    Look,
    System,
}

pub(super) struct TaskForm {
    kind: TaskKind,
    id: String,
    delete: bool,
    name: String,
    rule: String,
    file: String,
    columns: Option<String>,
    every_min: Option<f64>,
}

struct TaskRow<'a> {
    kind: TaskKind,
    id: &'a str,
    name: &'a str,
    rule: &'a str,
    file: &'a str,
    columns: Option<&'a [String]>,
    every_min: Option<f64>,
    enabled: bool,
    notify: Option<bool>,
}

impl TaskRow<'_> {
    fn show(&self, ui: &mut egui::Ui, form: &mut Option<TaskForm>) -> Option<Command> {
        let mut command = None;
        ui.push_id((self.kind, self.id), |ui| look::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(self.name);
                if let Some(min) = self.every_min {
                    ui.label(format!("co {min} min"));
                }
                if !self.enabled { ui.label("Wstrzymane"); }
            });
            let editing = form.as_mut().filter(|f| f.kind == self.kind && f.id == self.id);
            if let Some(f) = editing {
                let mut close = false;
                if f.delete {
                    ui.label("Usunąć to zadanie? Dotychczasowe wpisy zostaną w pliku.");
                    if ui.button("Usuń zadanie").clicked() {
                        command = Some(Command::RemoveTask { kind: self.kind, id: self.id.into() });
                        close = true;
                    }
                } else {
                    ui.label("Nazwa");
                    ui.text_edit_singleline(&mut f.name);
                    if let Some(min) = &mut f.every_min {
                        ui.label("Odstęp w minutach");
                        ui.add(egui::DragValue::new(min).range(2.0..=1440.0));
                        ui.label("Polecenie");
                        ui.text_edit_multiline(&mut f.rule);
                    } else {
                        ui.label("Wzorzec zdarzenia");
                        ui.text_edit_singleline(&mut f.rule);
                    }
                    ui.label("Plik docelowy");
                    ui.text_edit_singleline(&mut f.file);
                    if let Some(columns) = &mut f.columns {
                        ui.label("Kolumny (każda w osobnym wierszu)");
                        ui.text_edit_multiline(columns);
                    }
                    if ui.button("Zapisz").clicked() {
                        command = Some(Command::EditTask { kind: self.kind, id: self.id.into(),
                            name: f.name.clone(), rule: f.rule.clone(), file: f.file.clone(),
                            columns: f.columns.as_ref().map(|cols| cols.lines().map(str::to_owned).collect()), every_min: f.every_min });
                    }
                }
                if ui.button(if f.delete { "Anuluj" } else { "Zamknij edycję" }).clicked() || close {
                    *form = None;
                }
            } else {
                ui.add(egui::Label::new(self.rule).wrap());
                ui.add(egui::Label::new(self.file).wrap().selectable(true));
                if let Some(mut enabled) = self.notify {
                    if ui.checkbox(&mut enabled, "Powiadomienia o nowych wpisach").changed() {
                        command = Some(Command::SetOrderNotifications { id: self.id.into(), enabled });
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(if self.enabled { "Wstrzymaj" } else { "Wznów" }).clicked() {
                        command = Some(Command::SetTaskEnabled { kind: self.kind, id: self.id.into(), enabled: !self.enabled });
                    }
                    let edit = ui.button("Edytuj").clicked();
                    let delete = ui.button("Usuń").clicked();
                    if edit || delete {
                        *form = Some(TaskForm { kind: self.kind, id: self.id.into(), delete,
                            name: self.name.into(), rule: self.rule.into(), file: self.file.into(),
                            columns: self.columns.map(|cols| cols.join("\n")), every_min: self.every_min });
                    }
                });
            }
        }));
        ui.add_space(6.0);
        command
    }
}

/// (strona, nazwa, ikona z `look::draw_icon`, podtytuł)
const PAGES: [(Page, &str, &str, &str); 9] = [
    (Page::Assistant, "Asystent", "voice", "Mózg, głos i to, co Wigner może robić na Twoim komputerze."),
    (Page::Hearing, "Słuch", "wave", "Model, który zamienia mowę na tekst."),
    (Page::Personal, "Personalizacja", "person", "Jak Wigner ma z Tobą rozmawiać. Zawsze, w Claude i w Codexie, od następnego pytania."),
    (Page::Now, "Teraz", "clock", "Chwilowy kontekst. Wigner ustawia go sam, gdy coś się zaczyna, i sam go zamyka. Tu możesz go poprawić."),
    (Page::Reminders, "Przypomnienia", "bell", "Minutniki i przypomnienia. Przeżyją restart komputera."),
    (Page::Watchers, "Zadania", "ear", "Reguły zapisu zdarzeń i cykliczne zlecenia na podstawie rozmów."),
    (Page::Integrations, "Integracje", "plug", "Co jeszcze Wigner potrafi obsłużyć: światła, dom, pamięć, pliki."),
    (Page::Look, "Wygląd", "spark", "Chmura na pulpicie: styl, wielkość i kiedy jest na wierzchu. Podgląd w kuli po lewej."),
    (Page::System, "System", "sliders", "Aktualizacje i diagnostyka."),
];

impl Page {
    /// `WIGNER_PAGE=teraz` — do zrzutów ekranu konkretnej strony.
    pub fn from_env() -> Page {
        match std::env::var("WIGNER_PAGE").as_deref() {
            Ok("personalizacja") => Page::Personal,
            Ok("sluch") => Page::Hearing,
            Ok("teraz") => Page::Now,
            Ok("zadania" | "straznicy") => Page::Watchers,
            Ok("przypomnienia") => Page::Reminders,
            Ok("integracje") => Page::Integrations,
            Ok("wyglad") => Page::Look,
            Ok("system") => Page::System,
            _ => Page::Assistant,
        }
    }
}

// ---------------------------------------------------------------- szybkie wybory personalizacji

/// (pole, etykieta, [(wartość, napis)]) — "" = domyślne; wartości jak w brain.PROFILE_CHOICES.
const QUICK: [(&str, &str, &[(&str, &str)]); 4] = [
    ("tone", "Ton", &[("", "Domyślny"), ("warm", "Ciepły"), ("matter", "Rzeczowy"), ("playful", "Zabawny"), ("blunt", "Bezpośredni")]),
    ("enthusiasm", "Entuzjazm", &[("low", "Mniej"), ("", "Domyślnie"), ("high", "Więcej")]),
    ("length", "Zwięzłość", &[("short", "Zwięźle"), ("", "Domyślnie"), ("long", "Szczegółowo")]),
    ("address", "Forma", &[("", "Na ty"), ("pan", "Per pan"), ("pani", "Per pani")]),
];

fn quick_get<'a>(p: &'a Profile, key: &str) -> &'a str {
    match key {
        "tone" => &p.tone,
        "enthusiasm" => &p.enthusiasm,
        "length" => &p.length,
        _ => &p.address,
    }
}

fn quick_set(p: &mut Profile, key: &str, v: &str) {
    let f = match key {
        "tone" => &mut p.tone,
        "enthusiasm" => &mut p.enthusiasm,
        "length" => &mut p.length,
        _ => &mut p.address,
    };
    *f = v.to_owned();
}

/// Podgląd „Jaka jutro pogoda?” — mniej więcej tak zabrzmi przy danych wyborach (prawdziwe odpowiedzi pisze mózg).
pub fn example(p: &Profile) -> String {
    let short = p.length == "short";
    let mut ex = if short { "Jutro 18 stopni i słońce.".to_owned() } else { "Jutro 18 stopni i słońce, wieczorem może trochę popadać.".to_owned() };
    if p.tone == "blunt" {
        ex = ex.replace("może trochę popadać", "popada");
    }
    if p.length == "long" {
        ex += match p.address.as_str() {
            "pan" => " Rano tylko 9 stopni, więc kurtka się panu przyda.",
            "pani" => " Rano tylko 9 stopni, więc kurtka się pani przyda.",
            _ => " Rano tylko 9 stopni, więc kurtka się przyda.",
        };
    }
    if p.enthusiasm == "high" {
        if ex.ends_with('.') {
            ex.pop();
            ex.push('!');
        }
        if !short {
            ex += " Idealny dzień na spacer!";
        }
    }
    let name = p.name.trim();
    let pre = match p.tone.as_str() {
        "warm" => match p.address.as_str() {
            "pan" => "Dobra wiadomość, proszę pana: ".to_owned(),
            "pani" => "Dobra wiadomość, proszę pani: ".to_owned(),
            _ if !name.is_empty() => format!("Dobra wiadomość, {name}: "),
            _ => "Dobra wiadomość: ".to_owned(),
        },
        "playful" if p.enthusiasm == "low" => "Okulary przeciwsłoneczne się przydadzą. ".to_owned(),
        "playful" => "Okulary przeciwsłoneczne w gotowości! ".to_owned(),
        _ => String::new(),
    };
    if pre.ends_with(": ") {
        let mut c = ex.chars();
        let first = c.next().map(|f| f.to_lowercase().collect::<String>()).unwrap_or_default();
        ex = format!("{pre}{first}{}", c.as_str());
    } else {
        ex = pre + &ex;
    }
    if p.enthusiasm == "low" {
        ex = ex.replace('!', ".");
    }
    ex
}

// ---------------------------------------------------------------- klawisze szybkich akcji

/// Ta sama lista co situation.SAFE_KEYS — podpowiedź w oknie, zanim asystent odrzuci.
const SAFE_KEYS: [&str; 27] = [
    "left", "right", "up", "down", "pageup", "pagedown", "home", "end", "space", "enter", "esc", "escape", "tab", "plus", "minus",
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
];
/// Gotowce w edycji akcji: (akcja, napis na klawiszu).
const ACTION_OPTS: [(&str, &str); 13] = [
    ("right", "→"), ("left", "←"), ("space", "spacja"), ("enter", "Enter"), ("esc", "Esc"), ("pagedown", "PgDn"), ("b", "B"), ("f5", "F5"),
    ("muzyka:pauza", "muzyka · pauza"), ("głośność:+10", "głośniej"), ("głośność:-10", "ciszej"),
    ("światło:przyciemnij", "światło · ciemniej"), ("światło:rozjaśnij", "światło · jaśniej"),
];

fn plain(s: &str) -> String {
    let t: String = s
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ą' => 'a', 'ć' => 'c', 'ę' => 'e', 'ł' => 'l', 'ń' => 'n', 'ó' => 'o', 'ś' => 's', 'ź' | 'ż' => 'z',
            c => c,
        })
        .collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// To samo co situation.safe_action: klawisze albo muzyka / głośność / światło → postać kanoniczna.
pub fn safe_action(spec: &str) -> Option<String> {
    let spec = spec.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((kind, arg)) = spec.split_once(':') else { return safe_keys(&spec) };
    let arg = arg.trim();
    match plain(kind).as_str() {
        "klawisz" | "klawisze" => safe_keys(arg),
        "muzyka" | "media" => {
            let v = match plain(arg).as_str() {
                "pauza" | "play" | "wznow" | "stop" => "pauza",
                "nastepny" | "nastepna" | "dalej" => "następny",
                "poprzedni" | "poprzednia" | "wstecz" => "poprzedni",
                _ => return None,
            };
            Some(format!("muzyka:{v}"))
        }
        "glosnosc" => {
            let a: String = arg.chars().filter(|c| !c.is_whitespace() && *c != '%').collect::<String>().to_lowercase();
            match plain(&a).as_str() {
                "wycisz" | "mute" => return Some("głośność:wycisz".into()),
                "odcisz" | "unmute" => return Some("głośność:odcisz".into()),
                _ => {}
            }
            if let Some(rest) = a.strip_prefix('+').or_else(|| a.strip_prefix('-')) {
                let n: i32 = rest.parse().ok()?;
                return (rest.len() <= 2 && (1..=50).contains(&n)).then(|| format!("głośność:{}{n}", if a.starts_with('-') { "-" } else { "+" }));
            }
            let n: i32 = a.parse().ok()?;
            (a.len() <= 3 && (0..=100).contains(&n)).then(|| format!("głośność:{n}"))
        }
        "swiatlo" | "swiatla" => {
            let (cmd, room) = arg.split_once('@').unwrap_or((arg, ""));
            let c = plain(cmd);
            let c = if let Some(n) = c.strip_prefix("jasnosc ") {
                let n: i32 = n.trim().parse().ok()?;
                if !(1..=100).contains(&n) {
                    return None;
                }
                format!("jasność {n}")
            } else {
                match c.as_str() {
                    "zgas" | "wylacz" => "zgaś",
                    "zapal" | "wlacz" => "zapal",
                    "przyciemnij" | "sciemnij" => "przyciemnij",
                    "rozjasnij" => "rozjaśnij",
                    _ => return None,
                }
                .to_owned()
            };
            let room = room.split_whitespace().collect::<Vec<_>>().join(" ");
            if room.chars().count() > 30 || !room.chars().all(|ch| ch.is_alphanumeric() || ch == ' ' || ch == '-') {
                return None;
            }
            Some(if room.is_empty() { format!("światło:{c}") } else { format!("światło:{c}@{room}") })
        }
        _ => None,
    }
}

/// Napis akcji w oknie: klawisze jak na klawiaturze, reszta słowami.
pub fn action_label(spec: &str) -> String {
    match spec.split_once(':') {
        Some(("muzyka", a)) => format!("muzyka · {a}"),
        Some(("głośność", a)) => match a {
            "wycisz" => "wycisz dźwięk".into(),
            "odcisz" => "dźwięk z powrotem".into(),
            a if a.starts_with('+') => format!("głośniej {a}"),
            a if a.starts_with('-') => format!("ciszej {}", a.replacen('-', "−", 1)),
            a => format!("głośność {a}%"),
        },
        Some(("światło", a)) => {
            let (c, r) = a.split_once('@').unwrap_or((a, ""));
            if r.is_empty() { format!("światło · {c}") } else { format!("światło · {c} · {r}") }
        }
        Some(("klawisz", k)) => key_label(k),
        _ => key_label(spec),
    }
}

pub fn safe_keys(k: &str) -> Option<String> {
    let combos: Vec<String> = k.split_whitespace().map(|c| c.to_lowercase()).collect();
    if combos.is_empty() || combos.len() > 4 {
        return None;
    }
    for c in &combos {
        let parts: Vec<&str> = c.split('+').collect();
        let (key, mods) = parts.split_last()?;
        let mut seen: Vec<&str> = vec![];
        for m in mods {
            if !matches!(*m, "shift" | "ctrl") || seen.contains(m) {
                return None;
            }
            seen.push(m);
        }
        let single = key.chars().count() == 1 && key.chars().all(|ch| ch.is_ascii_alphanumeric());
        if !(SAFE_KEYS.contains(key) || (single && !mods.contains(&"ctrl"))) {
            return None;
        }
    }
    Some(combos.join(" "))
}

pub fn key_label(k: &str) -> String {
    let one = |x: &str| -> String {
        match x {
            "right" => "→".into(),
            "left" => "←".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "space" => "spacja".into(),
            "enter" => "Enter".into(),
            "esc" | "escape" => "Esc".into(),
            "pagedown" => "PgDn".into(),
            "pageup" => "PgUp".into(),
            "plus" => "+".into(),
            "minus" => "−".into(),
            "ctrl" => "Ctrl".into(),
            "shift" => "Shift".into(),
            s if s.chars().count() == 1 => s.to_uppercase(),
            s => s.to_uppercase(),
        }
    };
    k.split_whitespace().map(|c| c.split('+').map(one).collect::<Vec<_>>().join("+")).collect::<Vec<_>>().join(" ")
}

fn act(phrases: &[&str], keys: &str) -> SituationAction {
    SituationAction { phrases: phrases.iter().map(|s| s.to_string()).collect(), keys: keys.into() }
}

/// Gotowce w pustym stanie: (nazwa, podpis, opis, minuty, akcje).
fn templates() -> Vec<(&'static str, &'static str, &'static str, f32, Vec<SituationAction>)> {
    vec![
        ("Prezentacja", "dalej, wstecz, czarny ekran",
         "Prowadzi prezentację i mówi głównie do publiczności; do asystenta tylko krótkie polecenia slajdów.", 60.0,
         vec![act(&["dalej", "następny slajd"], "right"), act(&["wstecz", "poprzedni slajd"], "left"), act(&["czarny ekran"], "b")]),
        ("Film", "pauza, przewiń, cofnij", "Ogląda film; do asystenta mówi krótko: pauza, przewiń, cofnij.", 120.0,
         vec![act(&["pauza", "stop"], "space"), act(&["przewiń"], "right"), act(&["cofnij"], "left")]),
        ("Gotowanie", "następny krok, wróć", "Gotuje według przepisu, ręce zajęte; do asystenta woła o kolejny krok.", 60.0,
         vec![act(&["dalej", "następny krok"], "pagedown"), act(&["wróć"], "pageup")]),
    ]
}

fn section_gap(ui: &mut egui::Ui) {
    ui.add_space(34.0);
}

impl State {
    pub(super) fn prefs_ui(&mut self, ui: &mut egui::Ui) {
        let _p = crate::prof::span("prefs_ui");
        let full = ui.available_rect_before_wrap();
        let compact = full.width() < 720.0;
        let rail_w = if compact { 78.0 } else { 236.0 };
        let rail = egui::Rect::from_min_size(full.min, egui::vec2(rail_w, full.height()));
        let content = egui::Rect::from_min_max(egui::pos2(full.min.x + rail_w, full.min.y), full.max);
        ui.painter().line_segment([egui::pos2(rail.max.x, full.min.y), egui::pos2(rail.max.x, full.max.y)],
            egui::Stroke::new(1.0, Color32::from_rgb(15, 18, 27)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| self.rail_ui(ui, compact));
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            if self.page == Page::Integrations {
                self.integrations_ui(ui);
                return;
            }
            let side = if compact { 24 } else { 46 };
            egui::ScrollArea::vertical().id_salt(("page", self.page as u8)).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: side, right: side + 2, top: 40, bottom: 44 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                    let (_, title, _, sub) = PAGES.iter().copied().find(|p| p.0 == self.page).unwrap_or(PAGES[0]);
                    look::page_header(ui, title, sub);
                    ui.add_space(28.0);
                    let wide = ui.available_width() >= 520.0;
                    match self.page {
                        Page::Assistant => self.page_assistant(ui, wide),
                        Page::Hearing => self.page_hearing(ui),
                        Page::Personal => self.page_personal(ui),
                        Page::Now => self.page_now(ui),
                        Page::Watchers => self.page_watchers(ui),
                        Page::Reminders => self.page_reminders(ui),
                        Page::Look => self.page_look(ui, wide),
                        Page::System => self.page_system(ui),
                        Page::Integrations => {}
                    }
                });
            });
        });
    }

    fn rail_ui(&mut self, ui: &mut egui::Ui, compact: bool) {
        let h = ui.max_rect().height();
        egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: if compact { 20 } else { 26 }, bottom: 18 }).show(ui, |ui| {
            ui.set_min_height(h - 44.0);
            ui.vertical_centered(|ui| self.hero_ui(ui, if compact { 50.0 } else { 116.0 }, !compact));
            ui.add_space(if compact { 12.0 } else { 16.0 });
            let now = now_unix();
            let sit_badge = self.model.situation.as_ref().filter(|s| s.1 > now).map(|s| format!("{} min", ((s.1 - now) / 60.0).ceil().max(1.0) as u64));
            let rem_n = self.model.reminders.as_ref().map(|r| r.len()).unwrap_or(0);
            let rem_badge = (rem_n > 0).then(|| rem_n.to_string());
            // plakietka „Słuchu”: postęp pobierania albo silnik aktywnego modelu
            let asr_badge = self.model.asr.as_ref().and_then(|a| match &a.busy {
                Some(b) => Some(format!("{:.0}%", b.frac * 100.0)),
                None => a.models.iter().find(|m| m.active).map(|m| if m.engine == "cohere" { "cohere" } else { "whisper" }.to_owned()),
            });
            let mut go = None;
            for (p, label, icon, _) in PAGES {
                let badge = match p {
                    Page::Now => sit_badge.as_deref().map(|t| (t, look::VIOLET, true)),
                    Page::Reminders => rem_badge.as_deref().map(|t| (t, look::FAINT, false)),
                    Page::Assistant if self.model.operating => Some(("steruje", look::RED, true)),
                    Page::Hearing => asr_badge.as_deref().map(|t| (t, look::ACCENT, true)),
                    _ => None,
                };
                if look::nav_item(ui, icon, label, self.page == p, badge, compact).clicked() {
                    go = Some(p);
                }
                ui.add_space(2.0);
            }
            if let Some(p) = go {
                self.page = p;
                self.sit_edit = None;
            }
            if !compact {
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    let st = self.updater.status.lock().map(|s| s.clone()).unwrap_or_default();
                    let (dot, word) = if st.behind > 0 { (look::ACCENT, "jest nowa wersja") } else if st.checked.is_some() { (look::GREEN, "aktualna") } else { (look::FAINT, "wersja") };
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.0, dot);
                        let v: String = st.version.chars().take(7).collect();
                        ui.label(egui::RichText::new(if v.is_empty() { word.to_owned() } else { format!("{word} · {v}") })
                            .font(egui::FontId::monospace(11.0)).color(Color32::from_rgb(94, 102, 128)));
                    });
                });
            }
        });
    }

    // ------------------------------------------------------------------ Słuch

    fn page_hearing(&mut self, ui: &mut egui::Ui) {
        use crate::asr_picker::{self, Action, Mode, Row};
        let Some(asr) = self.model.asr.clone() else {
            // starszy asystent nie wysłał listy sam — poproś (najwyżej co 3 s)
            let id = ui.scope_id().with("asr-asked");
            let now = now_unix();
            if ui.ctx().data(|d| d.get_temp::<f64>(id)).is_none_or(|t| now - t > 3.0) {
                ui.ctx().data_mut(|d| d.insert_temp(id, now));
                self.send(Command::AsrList, "lista modeli mowy");
            }
            look::centered_small(ui, "…", look::FAINT);
            return;
        };
        if let Some(sw) = &asr.switching {
            let name = asr.models.iter().find(|m| &m.id == sw).map(|m| m.name.as_str()).unwrap_or(sw);
            let text = match asr.warming {
                // stary silnik dalej słucha — nowy przejmie po rozgrzewce
                Some([done, total]) => format!("rozgrzewam {name} {done}/{total}"),
                None => format!("ładuję {name}…"),
            };
            look::dot_chip(ui, &text, true, look::VIOLET, false);
            ui.add_space(10.0);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        } else if let Some([done, total]) = asr.warming {
            look::dot_chip(ui, &format!("rozgrzewam {done}/{total}"), true, look::AMBER, false);
            ui.add_space(10.0);
        }
        let rows: Vec<Row> = asr.models.iter().map(|m| Row {
            id: m.id.clone(),
            name: m.name.clone(),
            size_gb: m.size_gb,
            vram_gb: m.vram_gb,
            note: m.note.clone(),
            engine: m.engine.clone(),
            engine_gb: m.engine_gb,
            recommended: m.recommended,
            installed: m.installed,
            active: m.active,
            progress: asr.busy.as_ref().filter(|b| b.id == m.id).map(|b| (b.frac, b.done_gb, b.total_gb)),
            vram_short: m.vram_short,
        }).collect();
        if asr.busy.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        match asr_picker::list(ui, &rows, Mode::Manage, &[]) {
            Some(Action::Use(id)) => self.send(Command::AsrUse { id }, "przełączam model mowy"),
            Some(Action::Get(id)) => {
                if asr.busy.is_some() {
                    self.cmd_status = Some((now_unix(), Err("już coś pobieram — poczekaj".into())));
                } else {
                    self.send(Command::AsrInstall { id }, "pobieram model mowy");
                }
            }
            Some(Action::Cancel(_)) => self.send(Command::AsrCancel, "anuluję pobieranie"),
            Some(Action::Remove(id)) => self.send(Command::AsrRemove { id }, "usuwam model mowy"),
            _ => {}
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let cohere = rows.iter().any(|r| r.active && r.engine == "cohere");
            if look::switch(ui, asr.clean, "Bez „yyy”")
                .on_hover_text(if cohere { "bez yyy, eee i powtórzeń" } else { "bez yyy, eee i powtórzeń — tylko Cohere" })
                .clicked()
            {
                self.send(Command::AsrClean { enabled: !asr.clean }, "tryb bez yyy");
            }
            ui.add_space(18.0);
            let disk: f32 = asr.models.iter().map(|m| m.disk_gb).sum();
            asr_picker::icon_chip(ui, "disk", &format!("{} GB", asr_picker::gb(disk)), look::FAINT, "modele mowy na dysku");
        });
    }

    // ------------------------------------------------------------------ Asystent

    fn page_assistant(&mut self, ui: &mut egui::Ui, wide: bool) {
        let gap = 34.0;
        if let Some(current) = self.model.mic_processing.filter(|_| self.model.devices_switchable && self.model.connected.is_some()) {
            look::section(ui, "mikrofon");
            let mut listening = self.model.listening.unwrap_or(true);
            if self.model.listening.is_some() && ui.add_enabled(!self.listening_change, egui::Checkbox::new(&mut listening, "Nasłuchuj")).changed() {
                self.set_listening(listening);
            }
            if self.mic_draft.is_some_and(|(value, sent)| value == current || sent.elapsed().as_secs() >= 2) {
                self.mic_draft = None;
            }
            let previous = self.mic_draft.map_or(current, |(value, _)| value);
            let mut draft = previous;
            if let Some(i) = look::segmented_sm(ui, "mic-channel", &["Miks 1 + 2", "Wejście 1", "Wejście 2"], draft.channel.into()) {
                draft.channel = i as u8;
            }
            ui.add_space(6.0);
            egui::Grid::new("mic-processing").spacing([14.0, 5.0]).show(ui, |ui| {
                for (title, value, range, suffix, step) in [
                    ("Wzmocnienie", &mut draft.gain_db, -12.0..=30.0, " dB", 0.1),
                    ("Próg kompresora", &mut draft.threshold_db, -48.0..=0.0, " dBFS", 0.1),
                    ("Kompresja", &mut draft.ratio, 1.0..=20.0, ":1", 0.1),
                    ("Limit szczytów", &mut draft.ceiling_db, -12.0..=0.0, " dBFS", 0.1),
                ] {
                    ui.colored_label(look::TEXT2, title);
                    ui.add(egui::Slider::new(value, range).step_by(step).suffix(suffix).trailing_fill(true));
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            let device = self.model.current_device;
            if self.studio.as_ref().and_then(|s| s.as_ref().ok()).is_some_and(|s| s.device != device) {
                self.studio = None;
            }
            if !listening || self.listening_change {
                self.studio = None;
            } else if self.model.muted {
                self.studio = None;
                ui.colored_label(look::DIM, "Mikrofon wyciszony");
            } else if self.model.connected.is_some_and(|addr| addr.ip().is_loopback()) {
                let studio = self.studio.get_or_insert_with(|| crate::mic_studio::Studio::open(device));
                match studio {
                    Ok(studio) => studio.ui(ui, draft),
                    Err(msg) => { ui.colored_label(look::RED, msg.as_str()); }
                }
            }
            if draft != previous {
                match self.commander.send(&Command::SetMicProcessing { processing: draft }) {
                    Ok(()) => self.mic_draft = Some((draft, Instant::now())),
                    Err(msg) => { self.cmd_status = Some((now_unix(), Err(msg))); }
                }
            }
            ui.add_space(gap);
        }
        if let Some(current) = self.model.transcript_privacy.clone() {
            look::section(ui, "ochrona transkrypcji");
            if current.0 {
                ui.colored_label(look::GREEN, format!("Ochrona włączona · ostatnie {} s", current.2));
            } else {
                ui.colored_label(look::DIM, "Ochrona wyłączona");
            }
            let mut draft = self.privacy_draft.take().unwrap_or_else(|| current.clone());
            ui.checkbox(&mut draft.0, "Włącz kasowanie na hasło");
            ui.horizontal_wrapped(|ui| {
                ui.label("Hasło");
                ui.add(egui::TextEdit::singleline(&mut draft.1).desired_width(280.0).hint_text("Słowo lub całe zdanie"));
                ui.label("Kasuj ostatnie");
                ui.add(egui::DragValue::new(&mut draft.2).range(1..=300).suffix(" s"));
            });
            ui.colored_label(look::DIM, "Powiedz całe hasło przed kolejnym poleceniem do Wignera.");
            let has_phrase = !draft.1.trim().is_empty();
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(draft != current && (!draft.0 || has_phrase), egui::Button::new("Zapisz")).clicked() {
                    if let Err(msg) = self.commander.send(&Command::SetTranscriptPrivacy {
                        enabled: draft.0, word: draft.1.trim().into(), seconds: draft.2,
                    }) {
                        self.cmd_status = Some((now_unix(), Err(msg)));
                    }
                }
                if ui.add_enabled(has_phrase && self.model.listening != Some(false) && !self.model.muted,
                                  egui::Button::new("Przetestuj hasło")).clicked() {
                    if let Err(msg) = self.commander.send(&Command::TestTranscriptPrivacy { word: draft.1.trim().into() }) {
                        self.cmd_status = Some((now_unix(), Err(msg)));
                    }
                }
            });
            if let Some(result) = self.model.privacy_test.as_deref() {
                let (message, color) = match result {
                    "listening" => ("Próba trwa. Powiedz całe hasło.", look::ACCENT),
                    "matched" => ("Próba zaliczona. Historia zachowana.", look::GREEN),
                    "timeout" => ("Próba zakończona bez dopasowania.", look::AMBER),
                    _ => ("", look::DIM),
                };
                ui.colored_label(color, message);
                if let Some((text, partial)) = &self.model.privacy_test_preview {
                    if text.is_empty() {
                        ui.colored_label(look::DIM, "Whisper nie rozpoznał tekstu w ostatniej wypowiedzi.");
                    } else {
                        ui.colored_label(look::DIM, if *partial { "Whisper · wynik wstępny" } else { "Whisper · ostatnia wypowiedź" });
                        ui.label(text);
                    }
                } else if result == "listening" {
                    ui.colored_label(look::DIM, if self.model.vad { "Słyszę mowę…" } else { "Czekam na rozpoznany tekst…" });
                }
            }
            if let Some((at, outcome)) = self.model.last_transcript_erase {
                let (title, color) = transcript_feedback(outcome);
                let at = chrono::DateTime::from_timestamp(at as i64, 0)
                    .map(|date| date.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
                    .unwrap_or_default();
                ui.colored_label(color, format!("{title} · {at}"));
                if let TranscriptEraseOutcome::Done { seconds, deleted } = outcome {
                    ui.label(format!("Zakres: ostatnie {seconds} s · usunięte wpisy: {deleted}"));
                }
            }
            if draft != current {
                self.privacy_draft = Some(draft);
            }
            ui.add_space(gap);
        }
        // ---------------- mózg
        look::section(ui, "mózg");
        if let Some(b) = self.model.brain.clone() {
            let mut cmd = None;
            ui.horizontal_wrapped(|ui| {
                let kinds = ["claude", "codex"];
                let en: Vec<bool> = kinds.iter().map(|k| b.options.get(*k).is_some_and(|o| !o.is_empty())).collect();
                let sel = kinds.iter().position(|k| *k == b.brain).unwrap_or(0);
                if let Some(i) = look::segmented(ui, &["Claude", "Codex"], sel, &en) {
                    cmd = Some(Command::SetBrain { brain: kinds[i].into(), model: None, effort: None, thinking: None });
                }
                ui.add_space(4.0);
                for m in b.options.get(&b.brain).cloned().unwrap_or_default() {
                    let short = m.strip_prefix("gpt-6-").unwrap_or(&m).to_owned();
                    if look::text_choice(ui, &short, m == b.model).on_hover_text(&m).clicked() && m != b.model {
                        cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(m.clone()), effort: b.effort.clone(), thinking: None });
                    }
                }
                ui.add_space(6.0);
                let think = look::chip(ui, "✦", "myślenie", b.thinking, look::VIOLET)
                    .on_hover_text(if b.thinking { "dokładniej, ale wolniej" } else { "wyłączone: szybsza odpowiedź" });
                if think.clicked() {
                    cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(b.model.clone()), effort: b.effort.clone(), thinking: Some(!b.thinking) });
                }
            });
            let efforts = b.efforts.get(&b.brain).cloned().unwrap_or_default();
            if b.thinking && !efforts.is_empty() {
                ui.horizontal(|ui| {
                    for e in &efforts {
                        if look::text_choice(ui, e, b.effort.as_deref() == Some(e)).on_hover_text("wysiłek").clicked() {
                            cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(b.model.clone()), effort: Some(e.clone()), thinking: None });
                        }
                    }
                });
            }
            if let Some(c) = cmd {
                let what = human(&c);
                self.send(c, &what);
            }
        } else {
            ui.label(egui::RichText::new("czekam na asystenta").color(look::FAINT));
        }
        ui.add_space(gap);

        // ---------------- głos
        look::section(ui, "wyjście głosowe");
        let current = self.model.current_output;
        let mut picked = current;
        let default = "Domyślne urządzenie systemowe";
        ui.add_enabled_ui(self.model.connected.is_some(), |ui| {
            let label = self.model.outputs.iter().find(|d| Some(d.index) == current)
                .map_or(default, |d| d.name.as_str());
            egui::ComboBox::from_id_salt("voice_output").selected_text(label).show_ui(ui, |ui| {
                ui.selectable_value(&mut picked, None, default);
                for d in &self.model.outputs {
                    ui.selectable_value(&mut picked, Some(d.index), &d.name);
                }
            });
        });
        if picked != current {
            self.send(Command::SetOutputDevice { index: picked }, "zmień wyjście głosowe");
        }
        ui.add_space(gap);
        match self.model.voice.clone() {
            Some(v) if v.available => {
                let cur = v.voice.clone().unwrap_or_default();
                let gender = if cur.starts_with('M') { "męski" } else { "żeński" };
                look::section(ui, &format!("głos · {cur} {gender}"));
                let mut out = Vec::new();
                ui.horizontal(|ui| {
                    if let Some(pick) = look::voice_dots(ui, &v.voices, &cur) {
                        out.push(Command::SetVoice { voice: Some(pick), speed: None, steps: None });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if look::icon_button(ui, look::Icon::Play, 40.0, true).on_hover_text("posłuchaj").clicked() {
                            out.push(Command::PreviewVoice);
                        }
                    });
                });
                // Własna kopia wartości: trzymamy ją, dopóki asystent nie potwierdzi zmiany (albo 4 s),
                // inaczej suwak w chwili puszczenia myszy wracał do starej wartości i nic nie wysyłał.
                let id = ui.make_persistent_id("voice_sliders");
                let now = now_unix();
                let (mut speed, mut steps, mut at) = ui.data(|d| d.get_temp::<(f32, u32, f64)>(id)).unwrap_or((v.speed, v.steps, 0.0));
                let confirmed = (speed - v.speed).abs() < 0.001 && steps == v.steps;
                if now - at > 4.0 || (confirmed && !ui.ctx().input(|i| i.pointer.any_down())) {
                    (speed, steps) = (v.speed, v.steps);
                }
                let mut ts = look::lin(speed, 0.7, 2.0);
                let mut tq = look::lin(steps as f32, 5.0, 12.0);
                let (r1, r2) = two_cols(ui, wide, |ui| look::slider(ui, "tempo", "tempo", &mut ts, &format!("{speed:.2}×")),
                    |ui| look::slider(ui, "jakosc", "jakość", &mut tq, &format!("{steps}")));
                if r1.dragged() || r1.clicked() {
                    speed = (look::unlin(ts, 0.7, 2.0) * 20.0).round() / 20.0;
                    at = now;
                }
                if r2.dragged() || r2.clicked() {
                    steps = look::unlin(tq, 5.0, 12.0).round() as u32;
                    at = now;
                }
                if (r1.drag_stopped() || r1.clicked()) && (speed - v.speed).abs() > 0.001 {
                    out.push(Command::SetVoice { voice: None, speed: Some(speed), steps: None });
                    at = now;
                }
                if (r2.drag_stopped() || r2.clicked()) && steps != v.steps {
                    out.push(Command::SetVoice { voice: None, speed: None, steps: Some(steps) });
                    at = now;
                }
                ui.data_mut(|d| d.insert_temp(id, (speed, steps, at)));
                for c in out {
                    let what = human(&c);
                    self.send(c, &what);
                }
            }
            Some(v) => {
                look::section(ui, "głos");
                ui.label(egui::RichText::new(format!("{} — serwer głosu nie działa", v.engine)).color(look::FAINT));
            }
            None => {
                look::section(ui, "głos");
                ui.label(egui::RichText::new("czekam na asystenta").color(look::FAINT));
            }
        }
        ui.add_space(gap);

        if let Some(on) = self.model.voice_replies {
            let mut flip = false;
            look::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                flip = look::setting_row(ui, "Odpowiadaj głosem",
                    "Wyłączone: odpowiedzi tylko jako napisy pod chmurą (napisy włączysz w Wyglądzie). Przypomnienia i minutniki dalej mówią. To samo jest w menu traya.",
                    on, true).clicked();
            });
            if flip {
                self.send(Command::SetVoiceReplies { enabled: !on }, if on { "bez głosu, same napisy" } else { "odpowiedzi głosem" });
            }
            ui.add_space(34.0);
        }
        look::section(ui, "sterowanie komputerem");
        ui.add_space(6.0);
        let mut cmd = None;
        look::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut first = true;
            if let Some(on) = self.model.overlay_on {
                if look::setting_row(ui, "Ramka „Wigner steruje komputerem”",
                    "Świecąca ramka i pigułka na ekranie, gdy Wigner przejmuje mysz i klawiaturę. Działa przy każdym przejęciu, nie tylko z szybkich akcji.",
                    on, first).clicked()
                {
                    cmd = Some(Command::SetOverlay { enabled: !on });
                }
                first = false;
            }
            if let Some(on) = self.model.fast_on {
                if look::setting_row(ui, "Szybkie komendy",
                    "Światła, muzyka, głośność i minutnik od razu, bez czekania na mózg: około 1 s zamiast 3,5 s. Tylko gdy całe zdanie jest samą komendą.",
                    on, first).clicked()
                {
                    cmd = Some(Command::SetFast { enabled: !on });
                }
                first = false;
            }
            if let Some((separate, model)) = self.model.operator.clone() {
                if look::setting_row(ui, "Osobny model do sterowania pulpitem",
                    "Gdy Wigner przejmuje mysz i klawiaturę (klikanie po programach), robi to wybrany model: mocniejszy lepiej celuje, ale jest wolniejszy i droższy. Wyłączone: ten sam model co w rozmowie.",
                    separate, first).clicked()
                {
                    cmd = Some(Command::SetOperator { separate: Some(!separate), model: None });
                }
                first = false;
                if separate {
                    let brain_kind = self.model.brain.as_ref().map(|b| b.brain.clone()).unwrap_or_default();
                    let opts = self.model.brain.as_ref().and_then(|b| b.options.get(&brain_kind).cloned()).unwrap_or_default();
                    egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 18, top: 0, bottom: 12 }).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("model operatora").size(12.5).color(look::DIM));
                            ui.add_space(4.0);
                            for m in &opts {
                                let short = m.strip_prefix("gpt-6-").unwrap_or(m).to_owned();
                                if look::text_choice(ui, &short, *m == model).on_hover_text(m.as_str()).clicked() && *m != model {
                                    cmd = Some(Command::SetOperator { separate: None, model: Some(m.clone()) });
                                }
                            }
                        });
                    });
                }
            }
            if first {
                egui::Frame::new().inner_margin(18).show(ui, |ui| ui.label(egui::RichText::new("czekam na asystenta").color(look::FAINT)));
            }
        });
        if let Some(c) = cmd {
            let what = match c {
                Command::SetFast { enabled: true } => "szybkie komendy wł.",
                Command::SetFast { .. } => "szybkie komendy wył.",
                Command::SetOverlay { enabled: true } => "ramka sterowania wł.",
                Command::SetOverlay { .. } => "ramka sterowania wył.",
                Command::SetOperator { separate: Some(true), .. } => "osobny model operatora",
                Command::SetOperator { separate: Some(false), .. } => "operator na modelu rozmowy",
                _ => "model operatora zmieniony",
            };
            self.send(c, what);
        }
        self.brain_perms_card(ui);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, Color32::from_rgb(255, 59, 78));
            ui.label(egui::RichText::new("Gdy Wigner trzyma mysz, ikonka w trayu ma czerwoną kropkę. Twój klik albo Esc zawsze go zatrzymuje.")
                .size(12.0).color(look::FAINT));
        });
    }

    fn brain_perms_card(&mut self, ui: &mut egui::Ui) {
        let Some((web, agent, dir, rules)) = self.model.brain_perms.clone() else { return };
        ui.add_space(34.0);
        look::section(ui, "uprawnienia mózgu");
        ui.add_space(6.0);
        if !self.agent_dir_dirty {
            self.agent_dir_edit = dir.clone();
        }
        let mut cmd: Option<(Command, String)> = None;
        look::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            if look::setting_row(ui, "Internet",
                "Czytanie stron i API (WebFetch): pogoda, kursy, artykuły. Tylko czytanie, więc bez pytania. Bez tego zostaje sama wyszukiwarka.",
                web || agent, true).clicked() && !agent
            {
                cmd = Some((Command::SetBrainPerms { web: Some(!web), agent: None, dir: None }, if web { "internet wył." } else { "internet wł." }.into()));
            }
            if look::setting_row(ui, "Pełny agent",
                "Bash, zapis i edycja plików, szukanie po dysku, jak Claude Code. Czytanie leci samo, a każde polecenie i zmiana pliku czeka na Twoją zgodę: okienko w rogu ekranu i pytanie głosem. Tylko z Claude'em.",
                agent, false).clicked()
            {
                cmd = Some((Command::SetBrainPerms { web: None, agent: Some(!agent), dir: None }, if agent { "agent wył." } else { "agent wł." }.into()));
            }
            if agent {
                egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 18, top: 0, bottom: 14 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let r = look::field(ui, "Folder roboczy", &mut self.agent_dir_edit, true, false, "np. F:\\Projects");
                    if r.changed() {
                        self.agent_dir_dirty = true;
                    }
                    if self.agent_dir_dirty && (r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        let d = self.agent_dir_edit.trim().to_owned();
                        if !d.is_empty() && d != dir {
                            cmd = Some((Command::SetBrainPerms { web: None, agent: None, dir: Some(d.clone()) }, format!("folder agenta: {d}")));
                        }
                        self.agent_dir_dirty = false;
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Zapamiętane zgody").size(12.0).color(look::DIM));
                    if rules.is_empty() {
                        ui.label(egui::RichText::new("brak — „Zawsze” w okienku zgody doda tu wąską regułę (np. tylko „git status”)").size(12.0).color(look::FAINT));
                    }
                    for (i, rule) in rules.iter().enumerate() {
                        if look::reminder_row(ui, "zawsze", rule, look::ACCENT) {
                            cmd = Some((Command::RemovePermRule { index: i }, "usunięta zgoda".into()));
                        }
                    }
                });
            }
        });
        if let Some((c, what)) = cmd {
            self.send(c, &what);
        }
    }

    // ------------------------------------------------------------------ Personalizacja

    fn page_personal(&mut self, ui: &mut egui::Ui) {
        let Some(saved) = self.model.profile.clone() else {
            ui.label(egui::RichText::new("czekam na asystenta").color(look::FAINT));
            return;
        };
        if !self.prof_dirty {
            self.prof = saved.clone();
        }
        look::section(ui, "styl rozmowy");
        ui.add_space(6.0);
        let mut pick: Option<(Profile, String)> = None;
        look::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (key, label, opts)) in QUICK.iter().enumerate() {
                if i > 0 {
                    let r = ui.available_rect_before_wrap();
                    ui.painter().line_segment([egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.min.y)], egui::Stroke::new(1.0, Color32::from_rgb(17, 20, 31)));
                }
                egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 14, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(96.0, 38.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(*label).size(14.0).color(look::TEXT));
                        });
                        let cur = quick_get(&saved, key);
                        let sel = opts.iter().position(|o| o.0 == cur).or_else(|| opts.iter().position(|o| o.0.is_empty())).unwrap_or(0);
                        let labels: Vec<&str> = opts.iter().map(|o| o.1).collect();
                        if let Some(j) = look::segmented_sm(ui, key, &labels, sel) {
                            let mut p = saved.clone();
                            quick_set(&mut p, key, opts[j].0);
                            pick = Some((p, format!("{}: {}", label.to_lowercase(), opts[j].1.to_lowercase())));
                        }
                    });
                });
            }
        });
        if let Some((p, what)) = pick {
            self.send(Command::SetProfile(p), &what);
        }

        // podgląd
        ui.add_space(14.0);
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(28, 34, 52)))
            .corner_radius(18)
            .inner_margin(egui::Margin { left: 18, right: 18, top: 14, bottom: 14 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    egui::Frame::new().fill(Color32::from_rgb(16, 19, 30)).corner_radius(egui::CornerRadius { nw: 16, ne: 16, sw: 16, se: 4 })
                        .inner_margin(egui::Margin::symmetric(14, 8))
                        .show(ui, |ui| ui.label(egui::RichText::new("Jaka jutro pogoda?").size(13.0).color(look::DIM)));
                });
                ui.add_space(8.0);
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                    let c = r.center();
                    ui.painter().circle_filled(c, 11.0, Color32::from_rgb(74, 43, 184));
                    ui.painter().circle_filled(c + egui::vec2(-1.5, -1.5), 8.0, Color32::from_rgb(111, 124, 255));
                    ui.painter().circle_filled(c + egui::vec2(-2.5, -2.5), 4.5, Color32::from_rgb(141, 235, 255));
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(egui::RichText::new(example(&self.prof_preview(&saved))).size(14.5).color(look::TEXT)).wrap());
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("podgląd z przykładu, prawdziwe odpowiedzi pisze mózg").size(11.5).color(Color32::from_rgb(94, 102, 128)));
            });

        // o tobie
        section_gap(ui);
        look::section(ui, "o tobie");
        ui.add_space(6.0);
        let r0 = look::field(ui, "Twoje imię", &mut self.prof.name, false, false, "jak Wigner ma się do Ciebie zwracać");
        ui.add_space(6.0);
        let r1 = look::area_field(ui, "Ty i Twój dom", &mut self.prof.about, 3, "Kim jesteś, gdzie mieszkasz, kto jeszcze jest w domu…");
        counter(ui, &self.prof.about);
        section_gap(ui);
        look::section(ui, "własne instrukcje");
        ui.add_space(6.0);
        let r2 = look::area_field(ui, "Wszystko, czego nie ma w szybkich wyborach", &mut self.prof.style, 2, "np. temperatury bez „około”, przy pracy bez żartów");
        counter(ui, &self.prof.style);
        if r0.changed() || r1.changed() || r2.changed() {
            self.prof_dirty = true;
        }
        let over = self.prof.about.chars().count() > 2000 || self.prof.style.chars().count() > 2000;
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.set_min_height(46.0);
            if !self.prof_dirty {
                return;
            }
            if !over && look::primary(ui, "Zapisz").clicked() {
                let mut p = saved.clone();
                p.name = self.prof.name.trim().to_owned();
                p.about = self.prof.about.clone();
                p.style = self.prof.style.clone();
                self.send(Command::SetProfile(p), "profil zapisany — nowa sesja mózgu za 2 s");
                self.prof_dirty = false;
            }
            if look::text_choice(ui, "Cofnij", false).clicked() {
                self.prof_dirty = false; // następna klatka wczyta z asystenta
            }
            let msg = if over { "za długie — najwyżej 2000 znaków na pole" } else { "niezapisane · szybkie wybory zapisują się same" };
            ui.label(egui::RichText::new(msg).size(12.0).color(if over { look::RED } else { look::FAINT }));
        });
    }

    /// Profil do podglądu: zapisane szybkie wybory + imię z pola (też niezapisane — widać od razu).
    fn prof_preview(&self, saved: &Profile) -> Profile {
        Profile { name: self.prof.name.clone(), ..saved.clone() }
    }

    // ------------------------------------------------------------------ Teraz

    fn page_now(&mut self, ui: &mut egui::Ui) {
        let now = now_unix();
        // „Co teraz robisz?” → mózg układa sytuację i akcje
        let asking = self.model.situation_asking.clone();
        let mut submit = false;
        egui::Frame::new()
            .fill(Color32::from_rgb(9, 11, 18))
            .stroke(egui::Stroke::new(1.0, look::VIOLET.gamma_multiply(0.3)))
            .corner_radius(27)
            .inner_margin(egui::Margin { left: 16, right: 6, top: 6, bottom: 6 })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 42.0), egui::Sense::hover());
                    look::spark(ui.painter(), r.center(), 8.0, look::VIOLET);
                    ui.add_space(4.0);
                    let w = (ui.available_width() - 130.0).max(80.0);
                    let te = ui.add(look::bare_edit(&mut self.ask_text, egui::FontId::proportional(14.5), w, "Co teraz robisz? np. oglądam zdjęcia")
                        .min_size(egui::vec2(w, 42.0)).align(egui::Align2::LEFT_CENTER));
                    if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if asking.is_some() {
                            ui.add_space(12.0);
                            ui.label(egui::RichText::new("Wigner dobiera akcje…").size(12.5).color(Color32::from_rgb(185, 168, 255)));
                        } else if look::primary_sm(ui, "Ustaw", !self.ask_text.trim().is_empty()).clicked() {
                            submit = true;
                        }
                    });
                });
            });
        let text = self.ask_text.trim().to_owned();
        if submit && asking.is_none() && !text.is_empty() {
            self.send(Command::AskSituation { text: text.clone() }, &format!("Wigner ustawia: {text}"));
            self.ask_text.clear();
        }
        ui.add_space(18.0);
        match self.model.situation.clone().filter(|s| s.1 > now) {
            Some((text, until, actions)) => self.now_card(ui, &text, until, &actions),
            None => self.now_empty(ui),
        }
    }

    fn now_card(&mut self, ui: &mut egui::Ui, text: &str, until: f64, actions: &[SituationAction]) {
        let now = now_unix();
        let left_min = ((until - now) / 60.0).ceil().max(1.0);
        let mut cmd: Option<(Command, String)> = None;
        egui::Frame::new()
            .fill(Color32::from_rgb(10, 12, 21))
            .stroke(egui::Stroke::new(1.0, look::VIOLET.gamma_multiply(0.22)))
            .corner_radius(22)
            .inner_margin(egui::Margin { left: 24, right: 24, top: 20, bottom: 18 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let w = (ui.available_width() - 120.0).max(120.0);
                    ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 14.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 7.0, look::VIOLET.gamma_multiply(0.18));
                            ui.painter().circle_filled(r.center(), 3.5, look::VIOLET);
                            let since = self.model.situation_since;
                            let how = if since > 0.0 { format!("TRWA · OD {} MIN", ((now - since) / 60.0).floor().max(0.0) as u64) } else { "TRWA".to_owned() };
                            ui.label(egui::RichText::new(how).font(egui::FontId::monospace(10.5)).color(Color32::from_rgb(185, 168, 255)).extra_letter_spacing(1.6));
                        });
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(egui::RichText::new(text).size(16.0).color(look::TEXT)).wrap());
                    });
                    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Max), |ui| {
                                ui.label(egui::RichText::new(" min").size(15.0).color(look::DIM));
                                ui.label(egui::RichText::new(format!("{}", left_min as u64)).font(look::light(34.0)).color(look::TEXT));
                            });
                        });
                        ui.label(egui::RichText::new("do końca").size(11.5).color(look::FAINT));
                    });
                });
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if look::ghost(ui, "+15 min", look::TEXT2).clicked() {
                        cmd = Some((Command::SetSituation { text: text.into(), minutes: (left_min + 15.0) as f32, actions: actions.to_vec() }, "+15 min".into()));
                    }
                    if look::ghost(ui, "+1 h", look::TEXT2).clicked() {
                        cmd = Some((Command::SetSituation { text: text.into(), minutes: (left_min + 60.0).min(480.0) as f32, actions: actions.to_vec() }, "+1 h".into()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if look::ghost(ui, "Zakończ teraz", Color32::from_rgb(255, 138, 156)).clicked() {
                            cmd = Some((Command::ClearSituation, "sytuacja zakończona".into()));
                        }
                    });
                });
            });
        ui.add_space(8.0);
        ui.add(egui::Label::new(egui::RichText::new("Opis i akcje układa Wigner, a opis widzi bramka przy każdej wypowiedzi. Zmieniło się coś? Napisz wyżej albo popraw pojedynczą akcję niżej.")
            .size(12.0).color(Color32::from_rgb(94, 102, 128))).wrap());

        section_gap(ui);
        ui.horizontal(|ui| {
            look::section(ui, "szybkie akcje");
            ui.add_space(6.0);
            ui.label(egui::RichText::new("całe zdanie = fraza → klawisz od razu, po cichu, bez mózgu").size(12.0).color(Color32::from_rgb(94, 102, 128)));
        });
        ui.add_space(6.0);
        let n = actions.len();
        let editing_new = self.sit_edit == Some(n);
        if n > 0 || editing_new {
            look::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                for i in 0..n + usize::from(editing_new) {
                    if i > 0 {
                        let r = ui.available_rect_before_wrap();
                        ui.painter().line_segment([egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.min.y)], egui::Stroke::new(1.0, Color32::from_rgb(17, 20, 31)));
                    }
                    if self.sit_edit == Some(i) {
                        if let Some(new) = self.action_editor(ui) {
                            let mut list = actions.to_vec();
                            if i < n {
                                list[i] = new;
                            } else {
                                list.push(new);
                            }
                            cmd = Some((Command::SetSituation { text: text.into(), minutes: left_min as f32, actions: list }, "akcja zapisana".into()));
                        }
                    } else if let Some(a) = actions.get(i) {
                        match action_row(ui, a) {
                            Some(RowAct::Edit) => {
                                self.sit_edit = Some(i);
                                self.sit_draft_phr = a.phrases.join(", ");
                                self.sit_draft_key = a.keys.clone();
                            }
                            Some(RowAct::Remove) => {
                                let list: Vec<_> = actions.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, x)| x.clone()).collect();
                                cmd = Some((Command::SetSituation { text: text.into(), minutes: left_min as f32, actions: list }, "akcja usunięta".into()));
                            }
                            None => {}
                        }
                    }
                }
            });
        } else {
            ui.label(egui::RichText::new("Bez szybkich akcji: tu Wigner uznał, że nie są potrzebne. Możesz dodać własną.").size(12.5).color(look::FAINT));
        }
        ui.add_space(10.0);
        if self.sit_edit.is_none() && look::add_pill(ui, "dodaj akcję", false).clicked() {
            self.sit_edit = Some(n);
            self.sit_draft_phr.clear();
            self.sit_draft_key = "right".into();
        }
        if let Some((c, what)) = cmd {
            self.sit_edit = None;
            self.send(c, &what);
        }
    }

    /// Edycja jednej akcji w wierszu. Zwraca gotową akcję po „Zapisz akcję”.
    fn action_editor(&mut self, ui: &mut egui::Ui) -> Option<SituationAction> {
        let mut out = None;
        egui::Frame::new().fill(Color32::from_rgb(12, 15, 25)).corner_radius(16).inner_margin(egui::Margin::symmetric(18, 16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            look::field(ui, "Frazy, po przecinku", &mut self.sit_draft_phr, false, false, "np. dalej, następny slajd");
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Co zrobić").size(12.0).color(look::DIM));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let cur = safe_action(&self.sit_draft_key).unwrap_or_default();
                for (k, label) in ACTION_OPTS {
                    if look::keycap(ui, label, cur == k, true).on_hover_text(k).clicked() {
                        self.sit_draft_key = k.to_owned();
                    }
                }
                egui::Frame::new().fill(look::FIELD).stroke(egui::Stroke::new(1.0, Color32::from_rgb(42, 49, 70))).corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.add(look::bare_edit(&mut self.sit_draft_key, egui::FontId::monospace(12.0), 150.0, "inny, np. shift+f5, głośność:30"));
                    });
            });
            let ok = safe_action(&self.sit_draft_key);
            let (hint, col) = match &ok {
                Some(k) if !k.contains(':') => (format!("Wciśnie: {}", key_label(k)), look::FAINT),
                Some(k) => (format!("Zrobi: {}", action_label(k)), look::FAINT),
                None => ("Tego nie można przypiąć. Klawisze: strzałki, PgUp/PgDn, spacja, Enter, Esc, F1–F12, +/−, pojedyncze litery. \
                          Albo muzyka:pauza / głośność:-10 / światło:przyciemnij.".to_owned(), look::RED),
            };
            ui.add(egui::Label::new(egui::RichText::new(hint).size(12.0).color(col)).wrap());
            ui.add_space(6.0);
            let phrases: Vec<String> = self.sit_draft_phr.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
            ui.horizontal(|ui| {
                if look::primary_sm(ui, "Zapisz akcję", ok.is_some() && !phrases.is_empty()).clicked() {
                    out = ok.clone().map(|keys| SituationAction { phrases: phrases.clone(), keys });
                }
                if look::text_choice(ui, "Anuluj", false).clicked() {
                    self.sit_edit = None;
                }
            });
        });
        out
    }

    fn now_empty(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(120.0, 120.0), egui::Sense::hover());
            let c = r.center();
            let p = ui.painter();
            p.circle_stroke(c, 60.0, egui::Stroke::new(1.0, Color32::from_rgb(20, 24, 38)));
            p.circle_stroke(c, 42.0, egui::Stroke::new(1.0, Color32::from_rgb(30, 36, 54)));
            p.circle_filled(c, 20.0, Color32::from_rgb(12, 14, 22));
            p.circle_stroke(c, 20.0, egui::Stroke::new(1.0, look::VIOLET.gamma_multiply(0.3)));
            look::draw_icon(p, c, 22.0, "clock", look::VIOLET);
            ui.add_space(14.0);
            ui.label(egui::RichText::new("Nic się teraz nie dzieje").font(look::light(22.0)).color(look::TEXT));
            ui.add_space(4.0);
            ui.set_max_width(440.0);
            ui.add(egui::Label::new(egui::RichText::new("Gdy zaczniesz prezentację albo film, Wigner sam ustawi tu kontekst i szybkie akcje. Możesz też napisać mu wyżej, co robisz, albo kliknąć gotowca.")
                .size(13.5).color(look::FAINT)).wrap());
        });
        ui.add_space(20.0);
        let mut pick = None;
        ui.horizontal(|ui| {
            let total = 3.0 * 176.0 + 2.0 * 10.0;
            ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
            ui.spacing_mut().item_spacing.x = 10.0;
            for (i, (name, sub, ..)) in templates().into_iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(176.0, 78.0), egui::Sense::click());
                let hov = resp.hovered();
                let p = ui.painter();
                p.rect_filled(rect, 18, if hov { look::SURFACE } else { Color32::from_rgb(9, 11, 18) });
                p.rect_stroke(rect, 18, egui::Stroke::new(1.0, if hov { look::VIOLET.gamma_multiply(0.45) } else { Color32::from_rgb(26, 31, 46) }), egui::StrokeKind::Inside);
                p.text(rect.min + egui::vec2(14.0, 18.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(14.0), look::TEXT);
                p.text(rect.min + egui::vec2(14.0, 44.0), egui::Align2::LEFT_TOP, sub, egui::FontId::proportional(11.5), look::FAINT);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    pick = Some(i);
                }
            }
        });
        if let Some(i) = pick {
            let (name, _, text, minutes, actions) = templates().swap_remove(i);
            self.send(Command::SetSituation { text: text.into(), minutes, actions }, &format!("sytuacja: {}", name.to_lowercase()));
        }
    }

    // ------------------------------------------------------------------ Przypomnienia, Wygląd, System

    fn page_watchers(&mut self, ui: &mut egui::Ui) {
        if self.model.connected.is_none() {
            ui.label("Brak połączenia z Wignerem.");
            return;
        }
        let Some(items) = &self.model.watchers else {
            ui.label("Czekam na listę zadań.");
            return;
        };
        let mut action = None;
        look::section(ui, "Zadania zdarzeniowe");
        if items.is_empty() { ui.label("Brak zadań zdarzeniowych."); }
        for w in items {
            let row = TaskRow { kind: TaskKind::Watcher, id: &w.id, name: &w.name, rule: &w.pattern,
                file: &w.file, columns: Some(&w.columns), enabled: w.enabled, notify: None, every_min: None };
            action = row.show(ui, &mut self.task_form).or(action);
        }
        ui.add_space(12.0);
        look::section(ui, "Zadania cykliczne");
        if self.model.standing_orders.is_empty() { ui.label("Brak zadań cyklicznych."); }
        for o in &self.model.standing_orders {
            let row = TaskRow { kind: TaskKind::Order, id: &o.id, name: &o.name, rule: &o.task,
                file: &o.file, columns: None, enabled: o.enabled, notify: Some(o.notify), every_min: Some(o.every_min) };
            action = row.show(ui, &mut self.task_form).or(action);
        }
        if let Some(command) = action {
            self.send(command, "zmiana zadania");
        }
        if let Some((t, msg)) = &self.model.last_error {
            if now_unix() - t < 30.0 && ["edit_task", "remove_task", "set_task_enabled", "set_order_notifications"].iter().any(|c| msg.contains(c)) {
                ui.colored_label(look::AMBER, msg);
            }
        }
    }

    fn page_reminders(&mut self, ui: &mut egui::Ui) {
        let gap = 26.0;
        let now = now_unix();
        if self.model.reminders.as_ref().is_none_or(|r| r.is_empty()) {
            ui.label(egui::RichText::new("Nic nie czeka. Dodaj niżej albo powiedz: „przypomnij mi jutro o dziewiątej…”.").size(13.0).color(look::FAINT));
            ui.add_space(8.0);
        }
        // ---------------- przypomnienia
        let mut remove = None;
        for r in self.model.reminders.clone().unwrap_or_default() {
            let left = r.due - now;
            let rep = r.repeat != "none" && !r.repeat.is_empty();
            let head = r.label.strip_suffix(&format!(": {}", r.text)).unwrap_or(&r.label).to_owned();
            let (time, rep_txt) = head.split_once(", ").map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or((head.clone(), String::new()));
            let when = if (0.0..3600.0).contains(&left) && (r.kind == "minutnik" || left < 600.0) {
                format!("{}:{:02}", (left / 60.0) as u64, (left % 60.0) as u64)
            } else {
                time
            };
            let color = if r.kind == "minutnik" { look::AMBER } else if rep { look::ACCENT } else { look::VIOLET };
            let text = if rep_txt.is_empty() { r.text.clone() } else { format!("{} · {rep_txt}", r.text) };
            if look::reminder_row(ui, &when, &text, color) {
                remove = Some(r.id.clone());
            }
        }
        if let Some(id) = remove {
            self.send(Command::RemoveReminder { id }, "usuń przypomnienie");
        }
        ui.add_space(6.0);
        let reps = [("none", "raz"), ("daily", "codziennie"), ("weekdays", "dni robocze"), ("weekly", "co tydzień")];
        let mut add = false;
        look::pill_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let tr = ui.add(look::bare_edit(&mut self.rem_time, egui::FontId::monospace(13.5), 46.0, "18:00").char_limit(5).min_size(egui::vec2(46.0, 36.0)).align(egui::Align2::LEFT_CENTER));
                tr.on_hover_text("godzina (GG:MM)");
                let text_w = (ui.available_width() - 170.0).max(80.0);
                let te = ui.add(look::bare_edit(&mut self.rem_text, egui::FontId::proportional(13.5), text_w, "o czym przypomnieć?").min_size(egui::vec2(text_w, 36.0)).align(egui::Align2::LEFT_CENTER));
                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    add = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if look::icon_button(ui, look::Icon::Plus, 36.0, true).on_hover_text("dodaj").clicked() {
                        add = true;
                    }
                    if look::chip(ui, "↻", reps[self.rem_repeat].1, self.rem_repeat > 0, look::ACCENT).on_hover_text("powtarzanie").clicked() {
                        self.rem_repeat = (self.rem_repeat + 1) % reps.len();
                    }
                });
            });
        });
        if add {
            let text = self.rem_text.trim().to_owned();
            match parse_hhmm(&self.rem_time) {
                Some((h, m)) if !text.is_empty() => {
                    self.send(Command::AddReminder { text: text.clone(), at: format!("{h:02}:{m:02}"), repeat: reps[self.rem_repeat].0.into() }, &format!("przypomnienie {h:02}:{m:02} {text}"));
                    self.rem_text.clear();
                    self.rem_repeat = 0;
                }
                None => self.cmd_status = Some((now_unix(), Err("godzina w formacie GG:MM, np. 18:30".into()))),
                _ => {}
            }
        }
        ui.add_space(gap);

    }

    fn page_look(&mut self, ui: &mut egui::Ui, wide: bool) {
        let gap = 34.0;
        look::section(ui, "podgląd w kuli");
        ui.add_space(4.0);
        self.preview_switch(ui);
        section_gap(ui);
        // ---------------- chmura
        ui.horizontal(|ui| {
            look::section(ui, "chmura");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::icon_button(ui, look::Icon::Reset, 26.0, false).on_hover_text("ustawienia domyślne").clicked() {
                    let addr = self.prefs.addr.clone();
                    self.prefs = Prefs { addr, ..Prefs::default() };
                    self.placed = false;
                }
                if look::icon_button(ui, look::Icon::Corner, 26.0, false).on_hover_text("wróć do rogu ekranu").clicked() {
                    self.prefs.pos = None;
                    self.placed = false;
                }
            });
        });
        {
            let p = &mut self.prefs;
            let mut t_size = look::lin(p.size, 120.0, 900.0);
            let mut t_part = look::logn(p.particles as f32, 4096.0, 262_144.0);
            let mut t_bri = look::logn(p.brightness, 0.05, 2.0);
            let mut t_trail = look::lin(p.trail, 0.0, 0.95);
            let mut t_pt = look::logn(p.point_size, 0.004, 0.04);
            let mut t_spin = look::lin(p.spin, -1.0, 1.0);
            let (size, parts, bri, trail, pt, spin) = (p.size, p.particles, p.brightness, p.trail, p.point_size, p.spin);
            two_cols(ui, wide, |ui| look::slider(ui, "size", "wielkość", &mut t_size, &format!("{size:.0} px")).on_hover_text("wielkość efektu na pulpicie"),
                |ui| look::slider(ui, "parts", "cząstki", &mut t_part, &format!("{}k", parts / 1024)));
            two_cols(ui, wide, |ui| look::slider(ui, "bri", "jasność", &mut t_bri, &format!("{bri:.2}")),
                |ui| look::slider(ui, "trail", "smuga", &mut t_trail, &format!("{trail:.2}")));
            two_cols(ui, wide, |ui| look::slider(ui, "pt", "iskry", &mut t_pt, &format!("{:.1}", pt * 100.0)),
                |ui| look::slider(ui, "spin", "obrót", &mut t_spin, &format!("{spin:+.2}")));
            p.size = look::unlin(t_size, 120.0, 900.0).round();
            p.particles = (look::unlog(t_part, 4096.0, 262_144.0) / 1024.0).round() as u32 * 1024;
            p.brightness = look::unlog(t_bri, 0.05, 2.0);
            p.trail = look::unlin(t_trail, 0.0, 0.95);
            p.point_size = look::unlog(t_pt, 0.004, 0.04);
            p.spin = look::unlin(t_spin, -1.0, 1.0);
            // bez dryfu przy samym wyświetlaniu: zaokrąglenia nie mogą „zmieniać” preferencji co klatkę
            if (p.brightness - bri).abs() < 1e-4 { p.brightness = bri; }
            if (p.trail - trail).abs() < 1e-4 { p.trail = trail; }
            if (p.point_size - pt).abs() < 1e-6 { p.point_size = pt; }
            if (p.spin - spin).abs() < 1e-4 { p.spin = spin; }
            if p.particles.abs_diff(parts) < 1024 { p.particles = parts; }
            if (p.size - size).abs() < 0.5 { p.size = size; }
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let p = &mut self.prefs;
            for (i, name) in wigner_cloud::STYLES.iter().enumerate() {
                if look::chip(ui, "", name, p.style == i as u32, look::VIOLET).clicked() {
                    p.style = i as u32;
                }
            }
        });
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new("na wierzchu").size(13.0).color(look::DIM));
            ui.add_space(8.0);
            let opts = [Layer::Desktop, Layer::Active, Layer::Top];
            let cur = match self.prefs.layer {
                Layer::Desktop | Layer::Normal => 0,
                Layer::Active => 1,
                Layer::Top => 2,
            };
            let r = look::segmented(ui, &["nigdy", "gdy myśli i odpowiada", "zawsze"], cur, &[true, true, true]);
            if let Some(i) = r {
                self.prefs.layer = opts[i];
            }
        });
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new("płynność").size(13.0).color(look::DIM))
                .on_hover_text("klatki na sekundę chmury: więcej = gładziej, ale więcej CPU");
            ui.add_space(8.0);
            let opts = [30u32, 60, 120, 240];
            let cur = opts.iter().position(|&f| f >= self.prefs.fps).unwrap_or(3);
            if let Some(i) = look::segmented(ui, &["30", "60", "120", "240"], cur, &[true; 4]) {
                self.prefs.fps = opts[i];
            }
        });
        ui.add_space(gap);

        look::section(ui, "chmura na pulpicie");
        ui.add_space(6.0);
        look::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = &mut self.prefs;
            if look::setting_row(ui, "Widoczna", "Chmura na pulpicie. Wyłączona: Wigner dalej słucha, tylko go nie widać.", p.visible, true).clicked() {
                p.visible = !p.visible;
            }
            if p.layer == Layer::Active && look::setting_row(ui, "Także gdy słyszy mowę", "Pokaż chmurę już w chwili wykrycia głosu.", p.show_on_speech, false).clicked() {
                p.show_on_speech = !p.show_on_speech;
            }
            if look::setting_row(ui, "Napisy", "To, co Wigner mówi, pojawia się pod chmurą.", p.subtitles, false).clicked() {
                p.subtitles = !p.subtitles;
            }
            if look::setting_row(ui, "Przypięta", "Klik przelatuje przez chmurę do pulpitu, nie da się jej przesunąć.", p.locked, false).clicked() {
                p.locked = !p.locked;
            }
        });
    }

    fn page_system(&mut self, ui: &mut egui::Ui) {
        let gap = 34.0;
        // ---------------- aktualizacje
        let st = self.updater.status.lock().map(|s| s.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            look::section(ui, "aktualizacje");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::icon_button(ui, look::Icon::Refresh, 26.0, false).on_hover_text("sprawdź teraz").clicked() {
                    self.updater.check_now();
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let (dot, text) = if st.updating {
                (look::ACCENT, "aktualizuję — za chwilę wstanę od nowa".to_owned())
            } else if st.checking {
                (look::AMBER, "sprawdzam…".to_owned())
            } else if let Some(e) = &st.error {
                (look::RED, e.clone())
            } else if st.behind > 0 {
                (look::ACCENT, format!("jest nowa wersja ({} {})", st.behind, if st.behind == 1 { "zmiana" } else { "zmian" }))
            } else if st.checked.is_some() {
                (look::GREEN, "aktualna".to_owned())
            } else {
                (look::FAINT, "sprawdzę za chwilę".to_owned())
            };
            look::dot_chip(ui, &text, true, dot, false);
            if !st.version.is_empty() {
                ui.label(egui::RichText::new(&st.version).font(egui::FontId::monospace(11.5)).color(look::FAINT))
                    .on_hover_text(st.last.as_deref().map(|l| format!("ostatnio: {l}")).unwrap_or_default());
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if look::chip(ui, "↻", "automatycznie", self.prefs.auto_update, look::ACCENT)
                .on_hover_text("nowe wersje z GitHuba instalują się same, gdy nic nie mówisz")
                .clicked()
            {
                self.prefs.auto_update = !self.prefs.auto_update;
            }
            if st.behind > 0 && !st.updating && look::chip(ui, "↓", "aktualizuj teraz", false, look::ACCENT).clicked() {
                let _ = self.prefs.save();
                self.updater.spawn_update(true);
            }
        });
        ui.add_space(gap);

        look::section(ui, "diagnostyka");
        ui.add_space(6.0);
        look::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            if look::setting_row(ui, "Czasy etapów", "Ile trwał Whisper, bramka, mózg, głos i akcja przy ostatnich odpowiedziach. Rozkład jest niżej i w linijce pod chmurą.",
                self.prefs.debug_timing, true).clicked()
            {
                self.prefs.debug_timing = !self.prefs.debug_timing;
            }
        });
        if self.prefs.debug_timing {
            ui.add_space(18.0);
            latency_panel(ui, &self.model);
        }
    }
}

enum RowAct {
    Edit,
    Remove,
}

/// Wiersz akcji: frazy → klawisz(e), ołówek, ✕.
fn action_row(ui: &mut egui::Ui, a: &SituationAction) -> Option<RowAct> {
    let mut out = None;
    egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 10, top: 10, bottom: 10 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            let keys: Vec<String> = if a.keys.contains(':') { vec![action_label(&a.keys)] } else { a.keys.split_whitespace().map(key_label).collect() };
            let right_w = keys.iter().map(|k| k.chars().count() as f32 * 8.0 + 26.0).sum::<f32>() + 30.0 + 76.0;
            let w = (ui.available_width() - right_w).max(60.0);
            ui.allocate_ui_with_layout(egui::vec2(w, 30.0), egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for p in &a.phrases {
                    look::phrase(ui, p);
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if look::row_icon(ui, "remove", "usuń akcję").clicked() {
                    out = Some(RowAct::Remove);
                }
                if look::row_icon(ui, "edit", "edytuj akcję").clicked() {
                    out = Some(RowAct::Edit);
                }
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.x = 5.0;
                for k in keys.iter().rev() {
                    look::keycap(ui, k, false, false);
                }
                let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                let c = r.center();
                let st = egui::Stroke::new(1.6, Color32::from_rgb(74, 81, 104));
                ui.painter().line_segment([c - egui::vec2(7.0, 0.0), c + egui::vec2(7.0, 0.0)], st);
                ui.painter().line_segment([c + egui::vec2(2.0, -5.0), c + egui::vec2(7.0, 0.0)], st);
                ui.painter().line_segment([c + egui::vec2(2.0, 5.0), c + egui::vec2(7.0, 0.0)], st);
            });
        });
    });
    out
}

fn counter(ui: &mut egui::Ui, s: &str) {
    let n = s.chars().count();
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.label(egui::RichText::new(format!("{n} / 2000")).font(egui::FontId::monospace(11.0)).color(if n > 2000 { look::RED } else { Color32::from_rgb(74, 81, 104) }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_python_rules() {
        assert_eq!(safe_keys("Right").as_deref(), Some("right"));
        assert_eq!(safe_keys("ctrl+plus").as_deref(), Some("ctrl+plus"));
        assert_eq!(safe_keys("shift+f5").as_deref(), Some("shift+f5"));
        assert!(safe_keys("alt+f4").is_none());
        assert!(safe_keys("ctrl+s").is_none());
        assert!(safe_keys("win+d").is_none());
        assert!(safe_keys("right right right right right").is_none());
        assert_eq!(key_label("ctrl+plus"), "Ctrl++");
        assert_eq!(key_label("right"), "→");
        assert_eq!(key_label("b"), "B");
        assert_eq!(safe_action("Muzyka: wznów").as_deref(), Some("muzyka:pauza"));
        assert_eq!(safe_action("glosnosc: +5 %").as_deref(), Some("głośność:+5"));
        assert_eq!(safe_action("głośność:-10").as_deref(), Some("głośność:-10"));
        assert_eq!(safe_action("Światło: zgaś @ salon").as_deref(), Some("światło:zgaś@salon"));
        assert_eq!(safe_action("światło:jasność 30").as_deref(), Some("światło:jasność 30"));
        assert!(safe_action("głośność:+80").is_none());
        assert!(safe_action("skrypt:demo.ps1").is_none());
        assert!(safe_action("światło:zgaś@salon; rm -rf").is_none());
        assert_eq!(safe_action("right").as_deref(), Some("right"));
        assert_eq!(action_label("głośność:-10"), "ciszej −10");
        assert_eq!(action_label("światło:przyciemnij@salon"), "światło · przyciemnij · salon");
    }

    #[test]
    fn example_follows_choices() {
        let mut p = Profile::default();
        assert_eq!(example(&p), "Jutro 18 stopni i słońce, wieczorem może trochę popadać.");
        p.length = "short".into();
        p.tone = "warm".into();
        p.name = "Ola".into();
        assert_eq!(example(&p), "Dobra wiadomość, Ola: jutro 18 stopni i słońce.");
        p.address = "pani".into();
        p.enthusiasm = "high".into();
        assert_eq!(example(&p), "Dobra wiadomość, proszę pani: jutro 18 stopni i słońce!");
    }
}
