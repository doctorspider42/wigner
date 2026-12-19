//! Okno ustawień: wąski pasek ikon po lewej + strony z kafelkami. Projekt: kanwa
//! „Wigner — redesign preferencji” (mało tekstu, więcej ikon, szczegóły w podpowiedziach).

use super::*;
use crate::kit;
use wigner_proto::event::{OrderOptions, Profile, SituationAction, TaskKind};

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
    options: OrderOptions,
}

struct TaskRow<'a> {
    kind: TaskKind,
    id: &'a str,
    name: &'a str,
    rule: &'a str,
    file: &'a str,
    columns: Option<&'a [String]>,
    every_min: Option<f64>,
    options: OrderOptions,
    enabled: bool,
    notify: Option<bool>,
}

impl TaskRow<'_> {
    fn show(&self, ui: &mut egui::Ui, form: &mut Option<TaskForm>) -> Option<Command> {
        let mut command = None;
        let order = self.every_min.is_some();
        ui.push_id((self.kind, self.id), |ui| kit::card_frame().inner_margin(egui::Margin { left: 16, right: 12, top: 12, bottom: 14 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !self.enabled {
                ui.multiply_opacity(0.55);
            }
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 8.0);
            let mut edit = false;
            let mut delete = false;
            ui.horizontal(|ui| {
                if let Some(min) = self.every_min {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(56.0, 44.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 11, kit::a(look::ACCENT, 0.1));
                    ui.painter().text(r.center() - egui::vec2(0.0, 6.0), egui::Align2::CENTER_CENTER, format!("{min:.0}"), egui::FontId::proportional(15.0), look::ACCENT);
                    ui.painter().text(r.center() + egui::vec2(0.0, 10.0), egui::Align2::CENTER_CENTER, "min", egui::FontId::proportional(10.0), look::ACCENT);
                    ui.add_space(6.0);
                }
                let right = if self.notify.is_some() { 4.0 * 34.0 + 10.0 } else { 3.0 * 34.0 + 10.0 };
                let w = (ui.available_width() - right).max(60.0);
                ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(egui::Label::new(egui::RichText::new(self.name).size(14.5).color(look::TEXT)).truncate());
                    if order {
                        ui.add(egui::Label::new(egui::RichText::new(self.rule).size(12.0).color(kit::MUTED)).truncate()).on_hover_text(self.rule);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if kit::switch(ui, self.enabled).on_hover_text(if self.enabled { "wstrzymaj" } else { "wznów" }).clicked() {
                        command = Some(Command::SetTaskEnabled { kind: self.kind, id: self.id.into(), enabled: !self.enabled });
                    }
                    ui.add_space(6.0);
                    delete = kit::ghost_icon(ui, "trash", "usuń", true).clicked();
                    edit = kit::ghost_icon(ui, "edit", "edytuj", false).clicked();
                    if let Some(on) = self.notify {
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 9, kit::ICON_BG);
                        }
                        kit::icon(ui.painter(), r.center(), 16.0, "bell", if on { look::ACCENT } else { kit::MUTED });
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(if on { "powiadomienia o nowych wpisach: wł." } else { "powiadomienia o nowych wpisach: wył." }).clicked()
                        {
                            command = Some(Command::SetOrderNotifications { id: self.id.into(), enabled: !on });
                        }
                    }
                });
            });
            if edit || delete {
                *form = Some(TaskForm { kind: self.kind, id: self.id.into(), delete,
                    name: self.name.into(), rule: self.rule.into(), file: self.file.into(),
                    columns: self.columns.map(|cols| cols.join("\n")), every_min: self.every_min, options: self.options });
            }
            let editing = form.as_mut().filter(|f| f.kind == self.kind && f.id == self.id);
            if let Some(f) = editing {
                let mut close = false;
                ui.add_space(4.0);
                if f.delete {
                    kit::note(ui, "Usunąć to zadanie? Dotychczasowe wpisy zostaną w pliku.");
                    ui.horizontal(|ui| {
                        if kit::button(ui, Some("trash"), "Usuń", true, true).clicked() {
                            command = Some(Command::RemoveTask { kind: self.kind, id: self.id.into() });
                            close = true;
                        }
                        if kit::button(ui, None, "Anuluj", false, true).clicked() {
                            close = true;
                        }
                    });
                } else {
                    let w = ui.available_width();
                    kit::field(ui, "edit", &mut f.name, "nazwa", w, false);
                    if let Some(min) = &mut f.every_min {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                            kit::icon(ui.painter(), r.center(), 16.0, "refresh", kit::MUTED);
                            ui.add(egui::DragValue::new(min).range(2.0..=1440.0).suffix(" min"));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Myślenie");
                            ui.selectable_value(&mut f.options.thinking, None, "Jak w rozmowie");
                            ui.selectable_value(&mut f.options.thinking, Some(true), "Włączone");
                            ui.selectable_value(&mut f.options.thinking, Some(false), "Wyłączone");
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Wcześniejsza rozmowa");
                            ui.add(egui::DragValue::new(&mut f.options.context_min).range(0..=1440).suffix(" min"))
                                .on_hover_text("Tylko jako tło dla nowego okresu. Ustaw 0, żeby je wyłączyć.");
                        });
                        ui.horizontal_wrapped(|ui| {
                            if kit::switch(ui, f.options.previous_entry).clicked() {
                                f.options.previous_entry = !f.options.previous_entry;
                            }
                            ui.label("Dołącz ostatni wpis z raportu")
                                .on_hover_text("Ostatni wiersz tabeli lub końcówka tekstu pomaga zachować styl i ciągłość.");
                        });
                        kit::area(ui, &mut f.rule, "polecenie dla mózgu", 2);
                    } else {
                        kit::field(ui, "chat", &mut f.rule, "wzorzec zdarzenia", w, false);
                    }
                    kit::field(ui, "file", &mut f.file, "plik docelowy", w, true);
                    if let Some(columns) = &mut f.columns {
                        kit::area(ui, columns, "kolumny, każda w osobnym wierszu", 2);
                    }
                    ui.horizontal(|ui| {
                        if kit::button(ui, Some("check"), "Zapisz", true, true).clicked() {
                            command = Some(Command::EditTask { kind: self.kind, id: self.id.into(),
                                options: order.then_some(f.options),
                                name: f.name.clone(), rule: f.rule.clone(), file: f.file.clone(),
                                columns: f.columns.as_ref().map(|cols| cols.lines().map(str::to_owned).collect()), every_min: f.every_min });
                        }
                        if kit::button(ui, None, "Zamknij", false, true).clicked() {
                            close = true;
                        }
                    });
                }
                if close {
                    *form = None;
                }
            } else if !order {
                kit::info_chip(ui, "chat", self.rule, kit::LABEL, "wzorzec zdarzenia");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    let file = self.file.rsplit(['\\', '/']).next().unwrap_or(self.file);
                    kit::info_chip(ui, "file", file, kit::LABEL, self.file);
                    if let Some(cols) = self.columns.filter(|c| !c.is_empty()) {
                        kit::info_chip(ui, "columns", &cols.join(" · "), kit::LABEL, "kolumny");
                    }
                });
            }
        }));
        command
    }
}

/// (strona, tytuł, słowo w pasku, ikona z `kit::icon`)
const PAGES: [(Page, &str, &str, &str); 9] = [
    (Page::Assistant, "Asystent", "Asystent", "spark"),
    (Page::Hearing, "Słuch", "Słuch", "mic"),
    (Page::Personal, "Ty", "Ty", "person"),
    (Page::Now, "Teraz", "Teraz", "clock"),
    (Page::Reminders, "Przypomnienia", "Przypom.", "bell"),
    (Page::Watchers, "Zadania", "Zadania", "tasks"),
    (Page::Integrations, "Dom i integracje", "Dom", "plug"),
    (Page::Look, "Wygląd", "Wygląd", "look"),
    (Page::System, "System", "System", "sliders"),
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

/// Wyszukiwarka ustawień: (napis, strona). Szukamy po napisie bez polskich znaków.
const SEARCH: &[(&str, Page)] = &[
    ("Mózg · Claude albo Codex", Page::Assistant), ("Model mózgu", Page::Assistant), ("Myślenie i wysiłek", Page::Assistant),
    ("Głos asystenta", Page::Assistant), ("Syntezator mowy · Phonon, Supertonic", Page::Assistant), ("Głośność mowy", Page::Assistant), ("Tempo mowy", Page::Assistant),
    ("Jakość głosu", Page::Assistant), ("Wyjście głosowe · głośniki, słuchawki", Page::Assistant),
    ("Mów na głos · same napisy", Page::Assistant), ("Szybkie komendy", Page::Assistant), ("Ramka sterowania komputerem", Page::Assistant),
    ("Osobny operator pulpitu", Page::Assistant), ("Internet dla mózgu", Page::Assistant), ("Pełny agent · zgody · folder", Page::Assistant),
    ("Imię asystenta", Page::Assistant),
    ("Model mowy · Whisper · Cohere", Page::Hearing), ("Bez yyy i powtórzeń", Page::Hearing), ("Mikrofon · urządzenie", Page::Hearing),
    ("Nasłuch · wycisz mikrofon", Page::Hearing), ("Wzmocnienie · kompresor · limit", Page::Hearing), ("Hasło kasujące transkrypcję", Page::Hearing),
    ("Ton rozmowy", Page::Personal), ("Entuzjazm · długość odpowiedzi", Page::Personal), ("Forma · na ty · per pan", Page::Personal),
    ("Twoje imię", Page::Personal), ("Ty i Twój dom", Page::Personal), ("Własne zasady", Page::Personal),
    ("Sytuacja teraz · szybkie akcje", Page::Now), ("Prezentacja · film · gotowanie", Page::Now),
    ("Przypomnienia", Page::Reminders), ("Minutniki", Page::Reminders),
    ("Zadania · reguły · cykliczne", Page::Watchers),
    ("Philips Hue · światła", Page::Integrations), ("Home Assistant", Page::Integrations), ("Pamięć o domownikach", Page::Integrations),
    ("Zitter Browser Bridge", Page::Integrations), ("Pliki · folder", Page::Integrations), ("Integracje · serwery MCP", Page::Integrations),
    ("Styl chmury", Page::Look), ("Wielkość chmury", Page::Look), ("Cząstki · jasność · smuga · iskry · obrót", Page::Look),
    ("Na wierzchu", Page::Look), ("Płynność · fps", Page::Look), ("Chmura widoczna · napisy · przypięta", Page::Look),
    ("Aktualizacje", Page::System), ("Czasy etapów · diagnostyka", Page::System),
];

fn short_model(m: &str) -> String {
    m.strip_prefix("gpt-6-").unwrap_or(m).to_owned()
}

/// Ikona urządzenia wyjścia po nazwie.
fn device_icon(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["słuch", "sluch", "headphone", "headset", "arctis", "airpods", "buds", "earphone"].iter().any(|k| n.contains(k)) {
        "headphones"
    } else if ["monitor", "hdmi", "display", "nvidia", "tv"].iter().any(|k| n.contains(k)) {
        "tv"
    } else {
        "speaker"
    }
}

/// Krótka nazwa urządzenia: „Głośniki (Realtek(R) Audio)” → „Głośniki · Realtek”.
fn short_device(name: &str) -> String {
    let (a, b) = name.split_once(" (").unwrap_or((name, ""));
    let b = b.split(['(', ')', ' ']).find(|s| !s.is_empty()).unwrap_or("");
    let a = a.trim().trim_start_matches("Mikrofon").trim();
    let a = if a.is_empty() { name } else { a };
    if b.is_empty() || a.chars().count() > 14 { a.to_owned() } else { format!("{a} · {b}") }
}

/// Wiersz z podpisem-ikoną po lewej (Ty → styl rozmowy).
fn icon_row<R>(ui: &mut egui::Ui, ic: &str, tip: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 9, kit::ICON_BG);
        kit::icon(ui.painter(), r.center(), 16.0, ic, kit::LABEL);
        resp.on_hover_text(tip);
        ui.add_space(4.0);
        body(ui)
    }).inner
}

impl State {
    pub(super) fn prefs_ui(&mut self, ui: &mut egui::Ui) {
        let _p = crate::prof::span("prefs_ui");
        let full = ui.available_rect_before_wrap();
        let rail_w = 84.0;
        let rail = egui::Rect::from_min_size(full.min, egui::vec2(rail_w, full.height()));
        let content = egui::Rect::from_min_max(egui::pos2(full.min.x + rail_w, full.min.y), full.max);
        ui.painter().rect_filled(rail, 0, Color32::from_rgb(8, 9, 15));
        ui.painter().line_segment([egui::pos2(rail.max.x, full.min.y), egui::pos2(rail.max.x, full.max.y)],
            egui::Stroke::new(1.0, Color32::from_rgb(18, 21, 31)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| self.rail_ui(ui));
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            let side = if content.width() < 640.0 { 20 } else { 34 };
            egui::ScrollArea::vertical().id_salt(("page", self.page as u8)).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: side, right: side + 2, top: 24, bottom: 34 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    self.page_head(ui);
                    ui.add_space(14.0);
                    match self.page {
                        Page::Assistant => self.page_assistant(ui),
                        Page::Hearing => self.page_hearing(ui),
                        Page::Personal => self.page_personal(ui),
                        Page::Now => self.page_now(ui),
                        Page::Watchers => self.page_watchers(ui),
                        Page::Reminders => self.page_reminders(ui),
                        Page::Integrations => self.integrations_ui(ui),
                        Page::Look => self.page_look(ui),
                        Page::System => self.page_system(ui),
                    }
                });
            });
            self.toast(ui, content);
        });
    }

    /// Komunikat po akcji (✓ wysłano / ✕ błąd) w prawym dolnym rogu.
    fn toast(&self, ui: &egui::Ui, area: egui::Rect) {
        let msg = match (&self.tray_error, &self.cmd_status) {
            (_, Some((t, r))) if now_unix() - t < 4.0 => Some(match r {
                Ok(s) => (format!("✓ {}", s.trim_start_matches("wysłano: ")), look::TEXT2),
                Err(e) => (format!("✕ {e}"), look::RED),
            }),
            (Some(e), _) => Some((format!("tray nie wstał: {e}"), look::RED)),
            _ => None,
        };
        let Some((text, col)) = msg else { return };
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::NULL.with("prefs-toast")));
        let g = p.layout(text, egui::FontId::proportional(12.5), col, (area.width() - 80.0).max(120.0));
        let r = egui::Rect::from_min_size(area.max - g.size() - egui::vec2(46.0, 40.0), g.size() + egui::vec2(24.0, 16.0));
        p.rect_filled(r, 10, Color32::from_rgb(26, 30, 44));
        p.galley(r.min + egui::vec2(12.0, 8.0), g, col);
    }

    fn rail_ui(&mut self, ui: &mut egui::Ui) {
        let now = now_unix();
        let sit_badge = self.model.situation.as_ref().filter(|s| s.1 > now).map(|s| format!("{}m", ((s.1 - now) / 60.0).ceil().max(1.0) as u64));
        let rem_n = self.model.reminders.as_ref().map(|r| r.len()).unwrap_or(0);
        let rem_badge = (rem_n > 0).then(|| rem_n.to_string());
        let asr_badge = self.model.asr.as_ref().and_then(|a| a.busy.as_ref().map(|b| format!("{:.0}%", b.frac * 100.0)));
        let operating = self.model.operating;
        let badge = |p: Page| -> Option<(String, Color32, Color32)> {
            match p {
                Page::Now => sit_badge.clone().map(|t| (t, look::VIOLET, Color32::from_rgb(11, 8, 32))),
                Page::Reminders => rem_badge.clone().map(|t| (t, Color32::from_rgb(35, 40, 56), look::TEXT)),
                Page::Assistant if operating => Some(("!".into(), look::RED, look::BG)),
                Page::Hearing => asr_badge.clone().map(|t| (t, look::ACCENT, look::BG)),
                _ => None,
            }
        };
        let mut go = None;
        let item = |ui: &mut egui::Ui, p: Page, go: &mut Option<Page>, on: bool| {
            let (_, _, label, ic) = PAGES.iter().copied().find(|x| x.0 == p).unwrap_or(PAGES[0]);
            let b = badge(p);
            if kit::rail_item(ui, ic, label, on, b.as_ref().map(|(t, bg, fg)| (t.as_str(), *bg, *fg))).clicked() {
                *go = Some(p);
            }
        };
        let cur = self.page;
        let h = ui.max_rect().height();
        egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 6, top: 16, bottom: 12 }).show(ui, |ui| {
            ui.set_min_height(h - 28.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.vertical_centered(|ui| {
                // malowana kulka; podgląd prawdziwej chmury (GPU) jest na stronie Wygląd
                let alive = self.model.connected.is_some() && assistant::mood_from(&self.model) != Mood::Dormant;
                look::orb(ui, 40.0, self.started.elapsed().as_secs_f32(), alive);
                let _ = cur;
                ui.add_space(10.0);
                for p in [Page::Assistant, Page::Hearing, Page::Personal] {
                    item(ui, p, &mut go, cur == p);
                }
                kit::rail_gap(ui);
                for p in [Page::Now, Page::Reminders, Page::Watchers, Page::Integrations] {
                    item(ui, p, &mut go, cur == p);
                }
            });
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                let st = self.updater.status.lock().map(|s| s.clone()).unwrap_or_default();
                let dot = if st.behind > 0 { look::ACCENT } else if st.checked.is_some() { look::GREEN } else { look::FAINT };
                let v: String = st.version.chars().take(7).collect();
                ui.horizontal(|ui| {
                    let g = ui.painter().layout_no_wrap(v.clone(), egui::FontId::monospace(10.0), kit::MUTED);
                    ui.add_space(((ui.available_width() - g.size().x - 11.0) / 2.0).max(0.0));
                    let (r, _) = ui.allocate_exact_size(egui::vec2(6.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.0, dot);
                    ui.label(egui::RichText::new(v).font(egui::FontId::monospace(10.0)).color(kit::MUTED))
                        .on_hover_text(if st.behind > 0 { "jest nowa wersja" } else { "wersja" });
                });
                ui.add_space(6.0);
                for p in [Page::System, Page::Look] {
                    item(ui, p, &mut go, cur == p);
                }
            });
        });
        if let Some(p) = go {
            self.page = p;
            self.sit_edit = None;
            self.search.clear();
        }
    }

    /// Nagłówek strony: tytuł, dodatki strony, z prawej szukajka.
    fn page_head(&mut self, ui: &mut egui::Ui) {
        let (_, title, _, _) = PAGES.iter().copied().find(|p| p.0 == self.page).unwrap_or(PAGES[0]);
        ui.horizontal(|ui| {
            ui.set_min_height(38.0);
            ui.spacing_mut().item_spacing.x = 12.0;
            kit::title(ui, title);
            match self.page {
                Page::Assistant => {
                    self.listen_pill(ui, false);
                    self.name_field(ui);
                }
                Page::Hearing => self.listen_pill(ui, true),
                Page::Personal => kit::note(ui, "działa od następnego pytania"),
                Page::Reminders => kit::note(ui, "przeżyją restart"),
                _ => {}
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.available_width() > 250.0 {
                    self.search_ui(ui);
                }
                match self.page {
                    Page::Look => {
                        if kit::icon_btn(ui, "reset", 36.0, "ustawienia domyślne").clicked() {
                            let addr = self.prefs.addr.clone();
                            self.prefs = Prefs { addr, ..Prefs::default() };
                            self.placed = false;
                        }
                        if kit::icon_btn(ui, "corner", 36.0, "wróć do rogu ekranu").clicked() {
                            self.prefs.pos = None;
                            self.placed = false;
                        }
                    }
                    Page::Hearing => {
                        if let Some(asr) = &self.model.asr {
                            let disk: f32 = asr.models.iter().map(|m| m.disk_gb).sum();
                            kit::info_chip(ui, "disk", &format!("{} GB", crate::asr_picker::gb(disk)), kit::LABEL, "modele mowy na dysku");
                        }
                    }
                    _ => {}
                }
            });
        });
    }

    fn listen_pill(&mut self, ui: &mut egui::Ui, clickable: bool) {
        let (text, col) = if self.model.connected.is_none() {
            ("brak połączenia", look::FAINT)
        } else if self.model.listening == Some(false) || self.model.muted {
            ("wyciszony", look::RED)
        } else if self.model.operating {
            ("steruje komputerem", look::RED)
        } else {
            ("słucha", look::GREEN)
        };
        let can = clickable && self.model.listening.is_some() && !self.listening_change;
        let r = kit::status_pill(ui, if clickable { Some("mic") } else { None }, text, col, can);
        if can && r.on_hover_text("kliknij, żeby włączyć albo wyłączyć nasłuch").clicked() {
            let on = self.model.listening.unwrap_or(true);
            self.set_listening(!on);
        }
    }

    /// Imię asystenta (na nie reaguje): małe pole z ołówkiem w nagłówku Asystenta.
    fn name_field(&mut self, ui: &mut egui::Ui) {
        let connected = self.model.connected.is_some();
        let name = self.model.name.clone();
        if !self.name_dirty {
            self.name_edit = name.clone().unwrap_or_else(|| "Wigner".into());
        }
        let r = egui::Frame::new().corner_radius(9).inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (ir, _) = ui.allocate_exact_size(egui::vec2(14.0, 26.0), egui::Sense::hover());
                kit::icon(ui.painter(), ir.center(), 14.0, "edit", kit::MUTED);
                ui.add_enabled(connected, look::bare_edit(&mut self.name_edit, egui::FontId::proportional(13.0), 110.0, "imię").char_limit(40)
                    .min_size(egui::vec2(110.0, 26.0)).align(egui::Align2::LEFT_CENTER))
            }).inner
        }).inner;
        if r.changed() {
            self.name_dirty = true;
        }
        let new = self.name_edit.trim().to_owned();
        if r.lost_focus() && self.name_dirty {
            if !new.is_empty() && name.as_deref() != Some(new.as_str()) {
                self.send(Command::SetName { name: new.clone() }, &format!("imię → {new}"));
            }
            self.name_dirty = false;
        }
        r.on_hover_text("imię asystenta — na nie reaguje (Enter zapisuje)");
    }

    fn search_ui(&mut self, ui: &mut egui::Ui) {
        let r = kit::field(ui, "search", &mut self.search, "Szukaj  ·  Ctrl K", 220.0, false);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::K)) {
            r.request_focus();
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search.clear();
        }
        let q = plain(&self.search);
        if q.is_empty() {
            return;
        }
        let hits: Vec<(&str, Page)> = SEARCH.iter().copied().filter(|(l, _)| plain(l).contains(&q)).take(8).collect();
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let pos = egui::pos2(r.rect.max.x - 260.0 + 12.0, r.rect.max.y + 10.0);
        let mut go = None;
        egui::Area::new(ui.scope_id().with("search-pop")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
            kit::card_frame().inner_margin(6).show(ui, |ui| {
                ui.set_width(248.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                if hits.is_empty() {
                    ui.add_space(6.0);
                    kit::note(ui, "  nic takiego");
                    ui.add_space(6.0);
                }
                for (label, page) in &hits {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(248.0, 34.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, 8, kit::ICON_BG);
                    }
                    let ic = PAGES.iter().find(|p| p.0 == *page).map(|p| p.3).unwrap_or("search");
                    kit::icon(ui.painter(), egui::pos2(rect.min.x + 18.0, rect.center().y), 16.0, ic, kit::LABEL);
                    ui.painter().text(egui::pos2(rect.min.x + 36.0, rect.center().y), egui::Align2::LEFT_CENTER, *label, egui::FontId::proportional(12.5), look::TEXT);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        go = Some(*page);
                    }
                }
            });
        });
        if enter {
            go = go.or(hits.first().map(|h| h.1));
        }
        if let Some(p) = go {
            self.page = p;
            self.search.clear();
        }
    }

    /// Dwie karty obok siebie (szerokie okno) albo jedna pod drugą.
    fn pair(&mut self, ui: &mut egui::Ui, left: impl FnOnce(&mut Self, &mut egui::Ui), right: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let gap = 18.0;
        if ui.available_width() >= 700.0 {
            let w = ((ui.available_width() - gap) / 2.0).floor();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(w);
                    left(self, ui)
                });
                ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(w);
                    right(self, ui)
                });
            });
        } else {
            left(self, ui);
            ui.add_space(gap - 8.0);
            right(self, ui);
        }
    }

    // ------------------------------------------------------------------ Asystent

    fn page_assistant(&mut self, ui: &mut egui::Ui) {
        self.pair(ui, |s, ui| s.brain_card(ui), |s, ui| s.voice_card(ui));
        ui.add_space(14.0);
        self.behaviour(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 16.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 3.5, Color32::from_rgb(255, 59, 78));
            kit::note(ui, "Esc albo Twój klik zawsze zatrzymuje sterowanie");
        });
    }

    fn brain_card(&mut self, ui: &mut egui::Ui) {
        let b = self.model.brain.clone();
        let mut cmd = None;
        kit::card(ui, "spark", "Mózg", None, |ui| {
            let Some(b) = b else {
                kit::note(ui, "czekam na asystenta");
                return;
            };
            let w = ((ui.available_width() - 10.0) / 2.0).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (k, name, org, ic, bg, fg) in [
                    ("claude", "Claude", "Anthropic", "brain_claude", Color32::from_rgb(217, 119, 87), Color32::from_rgb(26, 14, 8)),
                    ("codex", "Codex", "OpenAI", "code", look::TEXT, look::BG),
                ] {
                    let en = b.options.get(k).is_some_and(|o| !o.is_empty());
                    let on = b.brain == k;
                    let sub = if on { short_model(&b.model) } else { org.to_owned() };
                    if kit::pick_card(ui, w, ic, bg, fg, name, &sub, on, en).clicked() && !on {
                        cmd = Some(Command::SetBrain { brain: k.into(), model: None, effort: None, thinking: None });
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for m in b.options.get(&b.brain).cloned().unwrap_or_default() {
                    if kit::chip(ui, &short_model(&m), m == b.model).on_hover_text(&m).clicked() && m != b.model {
                        cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(m.clone()), effort: b.effort.clone(), thinking: None });
                    }
                }
            });
            let efforts = b.efforts.get(&b.brain).cloned().unwrap_or_default();
            ui.horizontal(|ui| {
                let tip = if b.thinking { "dokładniej, ale wolniej" } else { "wyłączone: szybsza odpowiedź" };
                if kit::pill_toggle(ui, "bulb", "Myślenie", b.thinking, look::VIOLET).on_hover_text(tip).clicked() {
                    cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(b.model.clone()), effort: b.effort.clone(), thinking: Some(!b.thinking) });
                }
                if b.thinking && !efforts.is_empty() {
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing.x = 1.0;
                    let sel = efforts.iter().position(|e| b.effort.as_deref() == Some(e.as_str()));
                    if let Some(i) = kit::effort_bars(ui, &efforts, sel) {
                        cmd = Some(Command::SetBrain { brain: b.brain.clone(), model: Some(b.model.clone()), effort: Some(efforts[i].clone()), thinking: None });
                    }
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(b.effort.clone().unwrap_or_default()).size(12.0).color(look::VIOLET));
                }
            });
        });
        if let Some(c) = cmd {
            let what = human(&c);
            self.send(c, &what);
        }
    }

    fn voice_card(&mut self, ui: &mut egui::Ui) {
        let v = self.model.voice.clone();
        let mut out = Vec::new();
        let right = v.as_ref().filter(|v| v.available && v.engine == "supertonic").and_then(|v| v.voice.clone())
            .map(|c| format!("{c} · {}", if c.starts_with('M') { "męski" } else { "żeński" }));
        kit::card(ui, "wave", "Głos", right.as_deref(), |ui| {
            if let Some(v) = &v {
                crate::tts_picker::show(ui, v, &mut out);
            }
            match &v {
                Some(v) if v.available && matches!(v.engine.as_str(), "supertonic" | "phonon") => {
                    if v.engine == "supertonic" {
                        let cur = v.voice.clone().unwrap_or_default();
                        ui.horizontal(|ui| {
                            let w = ui.available_width() - 52.0;
                            ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                                ui.set_width(w);
                                if let Some(pick) = kit::voice_circles(ui, w, &v.voices, &cur) {
                                    out.push(Command::SetVoice { voice: Some(pick), speed: None, steps: None, volume: None });
                                }
                            });
                            if kit::round_btn(ui, "play", 40.0, "posłuchaj", true).clicked() {
                                out.push(Command::PreviewVoice);
                            }
                        });
                    } else if kit::round_btn(ui, "play", 40.0, "posłuchaj", true).clicked() {
                        out.push(Command::PreviewVoice);
                    }
                    // Własna kopia wartości: trzymamy ją, dopóki asystent nie potwierdzi zmiany (albo 4 s),
                    // inaczej suwak w chwili puszczenia myszy wracał do starej wartości i nic nie wysyłał.
                    let id = ui.make_persistent_id(("voice_sliders", &v.engine));
                    let now = now_unix();
                    let (mut speed, mut steps, mut vol, mut at) =
                        ui.data(|d| d.get_temp::<(f32, u32, u32, f64)>(id)).unwrap_or((v.speed, v.steps, v.volume, 0.0));
                    let confirmed = (speed - v.speed).abs() < 0.001 && steps == v.steps && vol == v.volume;
                    if now - at > 4.0 || (confirmed && !ui.ctx().input(|i| i.pointer.any_down())) {
                        (speed, steps, vol) = (v.speed, v.steps, v.volume);
                    }
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let mut tv = vol as f32 / 100.0;
                    let rv = kit::icon_slider(ui, if vol == 0 { "mute" } else { "speaker" }, "głośność mowy", &mut tv, &format!("{vol}%"));
                    let mut ts = look::lin(speed, 0.7, 2.0);
                    let r1 = kit::icon_slider(ui, "gauge", "tempo", &mut ts, &format!("{speed:.2}×"));
                    if rv.dragged() || rv.clicked() {
                        vol = ((tv * 20.0).round() * 5.0) as u32;
                        at = now;
                    }
                    if r1.dragged() || r1.clicked() {
                        speed = (look::unlin(ts, 0.7, 2.0) * 20.0).round() / 20.0;
                        at = now;
                    }
                    if (rv.drag_stopped() || rv.clicked()) && vol != v.volume {
                        out.push(Command::SetVoice { voice: None, speed: None, steps: None, volume: Some(vol) });
                        at = now;
                    }
                    if (r1.drag_stopped() || r1.clicked()) && (speed - v.speed).abs() > 0.001 {
                        out.push(Command::SetVoice { voice: None, speed: Some(speed), steps: None, volume: None });
                        at = now;
                    }
                    if v.engine == "supertonic" {
                        let mut tq = look::lin(steps as f32, 5.0, 12.0);
                        let r2 = kit::icon_slider(ui, "star", "jakość (więcej = wolniej)", &mut tq, &format!("{steps}"));
                        if r2.dragged() || r2.clicked() {
                            steps = look::unlin(tq, 5.0, 12.0).round() as u32;
                            at = now;
                        }
                        if (r2.drag_stopped() || r2.clicked()) && steps != v.steps {
                            out.push(Command::SetVoice { voice: None, speed: None, steps: Some(steps), volume: None });
                            at = now;
                        }
                    }
                    ui.data_mut(|d| d.insert_temp(id, (speed, steps, vol, at)));
                }
                Some(v) if v.engine != "sapi" => {
                    if kit::round_btn(ui, "play", 40.0, "posłuchaj", true).clicked() {
                        out.push(Command::PreviewVoice);
                    }
                    let mut volume = v.volume;
                    let response = ui.add(egui::Slider::new(&mut volume, 0..=100).text("głośność mowy"));
                    if response.changed() {
                        out.push(Command::SetVoice { voice: None, speed: None, steps: None, volume: Some(volume) });
                    }
                }
                Some(_) => kit::note(ui, "Głos systemowy SAPI"),
                None => kit::note(ui, "czekam na asystenta"),
            }
            self.output_tiles(ui);
        });
        for c in out {
            let what = human(&c);
            self.send(c, &what);
        }
    }

    /// Wyjście głosowe: kafelki zamiast listy rozwijanej. Najwyżej 6 w rzędzie — reszta pod „+N”.
    fn output_tiles(&mut self, ui: &mut egui::Ui) {
        let current = self.model.current_output;
        let mut picked = current;
        let mut all: Vec<(Option<i64>, String)> = vec![(None, "Systemowe".to_owned())];
        for d in &self.model.outputs {
            if !all.iter().any(|(_, n)| n == &d.name) {
                all.push((Some(d.index), d.name.clone()));
            }
        }
        let gap = 8.0;
        let n = kit::fit(ui, 84.0, 6, gap);
        let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor();
        let mut shown: Vec<(Option<i64>, String)> = if all.len() <= n { all.clone() } else { all.iter().take(n - 1).cloned().collect() };
        if all.len() > n && !shown.iter().any(|(i, _)| *i == current) {
            if let Some(cur) = all.iter().find(|(i, _)| *i == current) {
                shown.pop();
                shown.push(cur.clone());
            }
        }
        let rest = all.len() - shown.len();
        ui.add_enabled_ui(self.model.connected.is_some(), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (idx, name) in &shown {
                    let (ic, label) = if idx.is_none() { ("monitor", "Systemowe".to_owned()) } else { (device_icon(name), short_device(name)) };
                    let tip = if idx.is_none() { "domyślne urządzenie systemowe" } else { name.as_str() };
                    if kit::icon_choice(ui, w, 62.0, ic, &label, picked == *idx).on_hover_text(tip).clicked() {
                        picked = *idx;
                    }
                }
                if rest > 0 {
                    let more = kit::icon_choice(ui, w, 62.0, "dots", &format!("+{rest}"), false).on_hover_text("pozostałe urządzenia");
                    egui::Popup::menu(&more).show(|ui| {
                        ui.set_min_width(280.0);
                        for (idx, name) in &all {
                            ui.selectable_value(&mut picked, *idx, name);
                        }
                    });
                }
            });
        });
        if picked != current {
            self.send(Command::SetOutputDevice { index: picked }, "zmień wyjście głosowe");
        }
    }

    /// Kafelki „Zachowanie”: przełączniki asystenta, szczegóły w podpowiedziach.
    fn behaviour(&mut self, ui: &mut egui::Ui) {
        #[derive(Clone, Copy)]
        enum K { Voice, Fast, Spontaneous, Interjections, MediaCorrections, Overlay, Operator, Web, Agent }
        let perms = self.model.brain_perms.clone();
        let operator = self.model.operator.clone();
        let mut tiles: Vec<(&str, &str, Option<String>, bool, &str, K)> = vec![];
        if let Some(on) = self.model.voice_replies {
            tiles.push(("chat", "Mów na głos", None, on, "Wyłączone: odpowiedzi tylko jako napisy pod chmurą. Przypomnienia i minutniki dalej mówią.", K::Voice));
        }
        if let Some(on) = self.model.fast_on {
            tiles.push(("zap", "Szybkie komendy", None, on, "Światła, muzyka, głośność i minutnik od razu, bez mózgu: ~1 s zamiast 3,5 s.", K::Fast));
        }
        if let Some(on) = self.model.spontaneous {
            tiles.push(("chat", "Zagadywanie", None, on, "Po pauzie lub w ciszy Wigner sama decyduje, czy się odezwać. Używa sesji czatu i wysyła do modelu w chmurze do 100 wiadomości, także rozmowy w pokoju. Wymaga nasłuchu i głosu.", K::Spontaneous));
        }
        if let Some(on) = self.model.interjections_on {
            tiles.push(("chat", "Wtrącanie się", None, on, "Po pauzie Wigner może coś sprostować lub podpowiedzieć. Wysyła do modelu w chmurze do 6 wypowiedzi z rozmowy obok.", K::Interjections));
            if let (true, Some(media)) = (on, self.model.media_corrections) {
                tiles.push(("mic", "Koryguj media", None, media, "Eksperyment. Wigner może sprostować błąd z TV, radia lub YouTube. Wysyła fragment transkrypcji do modelu w chmurze.", K::MediaCorrections));
            }
        }
        if let Some(on) = self.model.overlay_on {
            tiles.push(("frame", "Ramka sterowania", None, on, "Świecąca ramka na ekranie, gdy Wigner przejmuje mysz i klawiaturę.", K::Overlay));
        }
        if let Some((sep, model)) = &operator {
            tiles.push(("cursor", "Osobny operator", sep.then(|| short_model(model)), *sep, "Klikanie po programach robi osobny model: mocniejszy lepiej celuje, ale jest wolniejszy.", K::Operator));
        }
        if let Some((web, agent, dir, rules)) = &perms {
            tiles.push(("globe", "Internet", None, *web || *agent, "Czytanie stron i API: pogoda, kursy, artykuły. Tylko czytanie, bez pytania.", K::Web));
            let sub = agent.then(|| {
                let folder = dir.rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or(dir.as_str()).to_owned();
                if rules.is_empty() { folder } else { format!("{folder} · {} zgód", rules.len()) }
            });
            tiles.push(("terminal", "Pełny agent", sub, *agent, "Polecenia i edycja plików. Wybierz tryb zgód poniżej.", K::Agent));
        }
        kit::head(ui, "", "Zachowanie", None);
        ui.add_space(2.0);
        if tiles.is_empty() {
            kit::note(ui, "czekam na asystenta");
            return;
        }
        let items: Vec<(&str, &str, Option<&str>, bool, &str)> = tiles.iter().map(|t| (t.0, t.1, t.2.as_deref(), t.3, t.4)).collect();
        let mut cmd: Option<(Command, String)> = None;
        if let Some(i) = kit::toggle_grid(ui, &items, 128.0) {
            let (on, k) = (tiles[i].3, tiles[i].5);
            cmd = match k {
                K::Voice => Some((Command::SetVoiceReplies { enabled: !on }, if on { "bez głosu, same napisy" } else { "odpowiedzi głosem" }.into())),
                K::Fast => Some((Command::SetFast { enabled: !on }, if on { "szybkie komendy wył." } else { "szybkie komendy wł." }.into())),
                K::Spontaneous => Some((Command::SetSpontaneous { enabled: !on }, if on { "zagadywanie wył." } else { "zagadywanie wł." }.into())),
                K::Interjections => Some((Command::SetInterjections { enabled: !on }, if on { "wtrącanie wył." } else { "wtrącanie wł." }.into())),
                K::MediaCorrections => Some((Command::SetMediaCorrections { enabled: !on }, if on { "korekty mediów wył." } else { "korekty mediów wł." }.into())),
                K::Overlay => Some((Command::SetOverlay { enabled: !on }, if on { "ramka sterowania wył." } else { "ramka sterowania wł." }.into())),
                K::Operator => Some((Command::SetOperator { separate: Some(!on), model: None }, if on { "operator na modelu rozmowy" } else { "osobny model operatora" }.into())),
                K::Web => match &perms {
                    Some((web, false, ..)) => Some((Command::SetBrainPerms { mode: None, boss: None, web: Some(!web), agent: None, dir: None }, if *web { "internet wył." } else { "internet wł." }.into())),
                    _ => None,
                },
                K::Agent => Some((Command::SetBrainPerms { mode: None, boss: None, web: None, agent: Some(!on), dir: None }, if on { "agent wył." } else { "agent wł." }.into())),
            };
        }
        // czułość dotyczy obu trybów odzywania się bez wywołania
        if let (Some(level), true) = (self.model.interjection_level,
                self.model.spontaneous == Some(true) || self.model.interjections_on == Some(true)) {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                kit::icon(ui.painter(), r.center(), 16.0, "chat", kit::LABEL);
                resp.on_hover_text("jak często Wigner odzywa się bez wywołania");
                for (i, name, hint) in [
                    (0u8, "Rzadko", "Tylko rażące błędy. Po wtrąceniu 10 minut przerwy."),
                    (1, "Normalnie", "Istotne błędy i pytania bez odpowiedzi. Po wtrąceniu 5 minut przerwy."),
                    (2, "Często", "Także mniejsze błędy i podpowiedzi. Zagaduje po 7 s pauzy, przerwa 2 minuty."),
                    (3, "Non stop", "Każda okazja. Zagaduje po 4 s pauzy, przerwa 45 s. Dużo więcej zapytań do modelu w chmurze."),
                ] {
                    if kit::chip(ui, name, level == i).on_hover_text(hint).clicked() && level != i {
                        cmd = Some((Command::SetInterjectionLevel { level: i }, format!("Czułość wtrąceń • {name}")));
                    }
                }
            });
            ui.add_space(4.0);
        }
        // szczegóły włączonych: model operatora, folder i zgody agenta
        if let Some((true, model)) = &operator {
            let brain_kind = self.model.brain.as_ref().map(|b| b.brain.clone()).unwrap_or_default();
            let opts = self.model.brain.as_ref().and_then(|b| b.options.get(&brain_kind).cloned()).unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                kit::icon(ui.painter(), r.center(), 16.0, "cursor", kit::LABEL);
                resp.on_hover_text("model operatora pulpitu");
                for m in &opts {
                    if kit::chip(ui, &short_model(m), m == model).on_hover_text(m.as_str()).clicked() && m != model {
                        cmd = Some((Command::SetOperator { separate: None, model: Some(m.clone()) }, "model operatora zmieniony".into()));
                    }
                }
            });
            ui.add_space(4.0);
        }
        if let Some((_, true, dir, rules)) = &perms {
            if !self.agent_dir_dirty {
                self.agent_dir_edit = dir.clone();
            }
            kit::card_frame().inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mode = self.model.agent_mode.as_str();
                if !mode.is_empty() {
                    let change = |mode, boss| Command::SetBrainPerms {
                        web: None, agent: None, dir: None, mode, boss,
                    };
                    ui.horizontal_wrapped(|ui| {
                        for (id, name) in [("ask", "Pytaj"), ("auto", "Auto"), ("full", "Full access")] {
                            if kit::chip(ui, name, mode == id).clicked() && mode != id {
                                cmd = Some((change(Some(id.into()), None), format!("Tryb agenta • {name}")));
                            }
                        }
                    });
                    kit::note(ui, match mode {
                        "full" => "Bez okienek zgody. Dostęp także poza folderem. Ochrona w prompcie.",
                        "auto" => "Claude ocenia ryzyko. Codex zapisuje w folderze bez pytania.",
                        _ => "Claude pyta o zgodę. Własna powłoka Codexa tylko do odczytu.",
                    });
                    ui.horizontal_wrapped(|ui| {
                        let voice = &self.model.last_voice;
                        let boss = &self.model.boss;
                        if !voice.is_empty() && voice != boss {
                            let label = format!("Ustaw jako szefa • {}", self.model.voice_label);
                            if kit::chip(ui, &label, false).clicked() {
                                cmd = Some((change(None, Some(voice.clone())), "przypisano głos szefa".into()));
                            }
                        }
                        if !boss.is_empty() && kit::chip(ui, "Odłącz głos szefa", true).clicked() {
                            cmd = Some((change(None, Some(String::new())), "odłączono głos szefa".into()));
                        }
                    });
                    kit::note(ui, if self.model.boss.is_empty() {
                        "Powiedz coś sam i przypisz swój głos. Bez niego kasowanie zlecaj na czacie."
                    } else {
                        "Przypisano głos szefa. Rozpoznawanie może się pomylić."
                    });
                }
                ui.horizontal(|ui| {
                    let w = ui.available_width().min(420.0);
                    let r = kit::field(ui, "folder", &mut self.agent_dir_edit, "folder roboczy agenta, np. F:\\Projects", w, true);
                    if r.changed() {
                        self.agent_dir_dirty = true;
                    }
                    if self.agent_dir_dirty && (r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        let d = self.agent_dir_edit.trim().to_owned();
                        if !d.is_empty() && &d != dir {
                            cmd = Some((Command::SetBrainPerms { mode: None, boss: None, web: None, agent: None, dir: Some(d.clone()) }, format!("folder agenta: {d}")));
                        }
                        self.agent_dir_dirty = false;
                    }
                });
                if rules.is_empty() {
                    kit::note(ui, "Zapamiętanych zgód brak. „Zawsze” w okienku zgody doda tu wąską regułę.");
                }
                for (i, rule) in rules.iter().enumerate() {
                    if look::reminder_row(ui, "zawsze", rule, look::ACCENT) {
                        cmd = Some((Command::RemovePermRule { index: i }, "usunięta zgoda".into()));
                    }
                }
            });
        }
        if let Some((c, what)) = cmd {
            self.send(c, &what);
        }
    }

    // ------------------------------------------------------------------ Słuch

    fn page_hearing(&mut self, ui: &mut egui::Ui) {
        if let Some(asr) = &self.model.asr {
            if let Some(sw) = &asr.switching {
                let name = asr.models.iter().find(|m| &m.id == sw).map(|m| m.name.as_str()).unwrap_or(sw);
                let text = match asr.warming {
                    Some([done, total]) => format!("rozgrzewam {name} {done}/{total}"),
                    None => format!("ładuję {name}…"),
                };
                kit::status_pill(ui, None, &text, look::VIOLET, false);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            } else if let Some([done, total]) = asr.warming {
                kit::status_pill(ui, None, &format!("rozgrzewam {done}/{total}"), look::AMBER, false);
            }
        }
        self.pair(ui, |s, ui| s.asr_card(ui), |s, ui| s.mic_card(ui));
        ui.add_space(10.0);
        self.privacy_card(ui);
    }

    fn asr_card(&mut self, ui: &mut egui::Ui) {
        use crate::asr_picker::{self, Action, Mode, Row};
        let Some(asr) = self.model.asr.clone() else {
            // starszy asystent nie wysłał listy sam — poproś (najwyżej co 3 s)
            let id = ui.scope_id().with("asr-asked");
            let now = now_unix();
            if ui.ctx().data(|d| d.get_temp::<f64>(id)).is_none_or(|t| now - t > 3.0) {
                ui.ctx().data_mut(|d| d.insert_temp(id, now));
                self.send(Command::AsrList, "lista modeli mowy");
            }
            kit::card(ui, "wave", "Model mowy", None, |ui| kit::note(ui, "…"));
            return;
        };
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
        let mut act = None;
        let mut clean = false;
        kit::card(ui, "wave", "Model mowy", None, |ui| {
            act = asr_picker::list(ui, &rows, Mode::Manage, &[]);
            let cohere = rows.iter().any(|r| r.active && r.engine == "cohere");
            clean = kit::pill_toggle(ui, "x", "Bez „yyy”", asr.clean, look::ACCENT)
                .on_hover_text(if cohere { "bez yyy, eee i powtórzeń" } else { "bez yyy, eee i powtórzeń — tylko z Cohere" })
                .clicked();
        });
        if clean {
            self.send(Command::AsrClean { enabled: !asr.clean }, "tryb bez yyy");
        }
        match act {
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
    }

    fn mic_card(&mut self, ui: &mut egui::Ui) {
        kit::card(ui, "mic", "Mikrofon", None, |ui| {
            self.mic_picker(ui);
            let Some(current) = self.model.mic_processing.filter(|_| self.model.devices_switchable && self.model.connected.is_some()) else {
                return;
            };
            if self.mic_draft.is_some_and(|(value, sent)| value == current || sent.elapsed().as_secs() >= 2) {
                self.mic_draft = None;
            }
            let previous = self.mic_draft.map_or(current, |(value, _)| value);
            let mut draft = previous;
            if let Some(i) = kit::segments(ui, "mic-channel", &[("", "Miks 1+2"), ("", "Wejście 1"), ("", "Wejście 2")], draft.channel.into(), &[]) {
                draft.channel = i as u8;
            }
            let listening = self.model.listening.unwrap_or(true);
            let device = self.model.current_device;
            if self.studio.as_ref().and_then(|s| s.as_ref().ok()).is_some_and(|s| s.device != device) {
                self.studio = None;
            }
            if !listening || self.listening_change {
                self.studio = None;
            } else if self.model.muted {
                self.studio = None;
                kit::note(ui, "Mikrofon wyciszony");
            } else if self.model.connected.is_some_and(|addr| addr.ip().is_loopback()) {
                let studio = self.studio.get_or_insert_with(|| crate::mic_studio::Studio::open(device, &self.model.devices));
                match studio {
                    Ok(studio) => studio.ui(ui, draft),
                    Err(msg) => { ui.colored_label(look::RED, msg.as_str()); }
                }
            }
            let w = ((ui.available_width() - 24.0) / 4.0).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (k, label, tip) in [
                    (0, "Wzmocn. dB", "Wzmocnienie sygnału, od −12 do +30 dB"),
                    (1, "Próg", "Próg kompresora w dBFS: poniżej niego nic się nie zmienia"),
                    (2, "Kompresja", "Jak mocno ściszać głośne fragmenty powyżej progu"),
                    (3, "Limit", "Sufit szczytów w dBFS, żeby nic nie przesterowało"),
                ] {
                    let (t0, value) = match k {
                        0 => (look::lin(draft.gain_db, -12.0, 30.0), format!("{:+.1}", draft.gain_db)),
                        1 => (look::lin(draft.threshold_db, -48.0, 0.0), format!("{:.1}", draft.threshold_db)),
                        2 => (look::logn(draft.ratio, 1.0, 20.0), format!("{:.1}:1", draft.ratio)),
                        _ => (look::lin(draft.ceiling_db, -12.0, 0.0), format!("{:.1}", draft.ceiling_db)),
                    };
                    let mut t = t0;
                    kit::knob(ui, w, label, &mut t, &value, tip);
                    if t != t0 {
                        match k {
                            0 => draft.gain_db = (look::unlin(t, -12.0, 30.0) * 2.0).round() / 2.0,
                            1 => draft.threshold_db = (look::unlin(t, -48.0, 0.0) * 2.0).round() / 2.0,
                            2 => draft.ratio = (look::unlog(t, 1.0, 20.0) * 10.0).round() / 10.0,
                            _ => draft.ceiling_db = (look::unlin(t, -12.0, 0.0) * 2.0).round() / 2.0,
                        }
                    }
                }
            });
            if draft != previous {
                match self.commander.send(&Command::SetMicProcessing { processing: draft }) {
                    Ok(()) => self.mic_draft = Some((draft, Instant::now())),
                    Err(msg) => { self.cmd_status = Some((now_unix(), Err(msg))); }
                }
            }
        });
    }

    /// Wybór mikrofonu: przycisk z nazwą → lista urządzeń.
    fn mic_picker(&mut self, ui: &mut egui::Ui) {
        let devices = self.model.devices.clone();
        let current = self.model.current_device;
        let name = match current {
            None => "domyślny mikrofon".to_owned(),
            Some(i) => devices.iter().find(|d| d.index == i).map(|d| short_device(&d.name)).unwrap_or(format!("[{i}]")),
        };
        let btn = ui.add_enabled_ui(self.model.connected.is_some(), |ui| kit::button(ui, Some("chevron"), &name, false, true)).inner;
        let mut picked = current;
        let mut refresh = false;
        egui::Popup::menu(&btn).show(|ui| {
            ui.set_min_width(300.0);
            ui.selectable_value(&mut picked, None, "domyślny systemowy");
            for d in &devices {
                ui.selectable_value(&mut picked, Some(d.index), format!("{} {}{}", d.name, d.host, if d.default { "  ★" } else { "" }));
            }
            ui.separator();
            if ui.button("odśwież listę").clicked() {
                refresh = true;
            }
        });
        if refresh {
            self.send(Command::ListDevices, "odśwież urządzenia");
        }
        if picked != current && self.model.devices_switchable {
            self.send(Command::SetDevice { index: picked }, &format!("mikrofon → {}", short_device(&match picked {
                None => "domyślny".to_owned(),
                Some(i) => devices.iter().find(|d| d.index == i).map(|d| d.name.clone()).unwrap_or_default(),
            })));
        }
    }

    fn privacy_card(&mut self, ui: &mut egui::Ui) {
        let Some(current) = self.model.transcript_privacy.clone() else { return };
        let mut draft = self.privacy_draft.take().unwrap_or_else(|| current.clone());
        let mut save = false;
        let mut test = false;
        kit::card_frame().inner_margin(egui::Margin::symmetric(18, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(12.0, 10.0);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
                ui.painter().rect_filled(r, 12, kit::a(if draft.0 { look::GREEN } else { kit::LABEL }, 0.1));
                kit::icon(ui.painter(), r.center(), 18.0, "shield", if draft.0 { look::GREEN } else { kit::LABEL });
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("włącz albo wyłącz").clicked() {
                    draft.0 = !draft.0;
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(egui::RichText::new("Hasło kasujące").size(14.0).color(look::TEXT))
                        .on_hover_text("Powiedz hasło, a Wigner skasuje z transkrypcji ostatnie sekundy. Hasło mów przed kolejnym poleceniem.");
                    let (t, c) = if current.0 { (format!("aktywne · {} s", current.2), look::GREEN) } else { ("wyłączone".to_owned(), kit::MUTED) };
                    ui.label(egui::RichText::new(t).size(11.5).color(c));
                });
                let w = if ui.available_width() > 700.0 { 220.0 } else { ui.available_width().min(300.0) };
                kit::field(ui, "chat", &mut draft.1, "słowo albo całe zdanie", w, false);
                for s in [15u32, 30, 60, 120] {
                    if kit::chip(ui, &if s < 120 { format!("{s} s") } else { "2 min".into() }, draft.2 == s).on_hover_text("kasuj ostatnie").clicked() {
                        draft.2 = s;
                    }
                }
                let has_phrase = !draft.1.trim().is_empty();
                if draft != current {
                    save = kit::button(ui, Some("check"), "Zapisz", true, !draft.0 || has_phrase).clicked();
                }
                test = kit::button(ui, Some("flask"), "Test", false, has_phrase && self.model.listening != Some(false) && !self.model.muted).clicked();
            });
            if let Some(result) = self.model.privacy_test.as_deref() {
                let (message, color) = match result {
                    "listening" => ("Próba trwa. Powiedz całe hasło.", look::ACCENT),
                    "matched" => ("Próba zaliczona. Historia zachowana.", look::GREEN),
                    "timeout" => ("Próba zakończona bez dopasowania.", look::AMBER),
                    _ => ("", look::DIM),
                };
                ui.add_space(6.0);
                ui.colored_label(color, message);
                if let Some((text, partial)) = &self.model.privacy_test_preview {
                    if text.is_empty() {
                        kit::note(ui, "Whisper nie rozpoznał tekstu w ostatniej wypowiedzi.");
                    } else {
                        kit::note(ui, if *partial { "wynik wstępny" } else { "ostatnia wypowiedź" });
                        ui.label(text);
                    }
                } else if result == "listening" {
                    kit::note(ui, if self.model.vad { "Słyszę mowę…" } else { "Czekam na rozpoznany tekst…" });
                }
            }
            if let Some((at, outcome)) = self.model.last_transcript_erase {
                let (title, color) = transcript_feedback(outcome);
                let at = chrono::DateTime::from_timestamp(at as i64, 0)
                    .map(|date| date.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
                    .unwrap_or_default();
                let extra = match outcome {
                    TranscriptEraseOutcome::Done { seconds, deleted } => format!(" · ostatnie {seconds} s · usunięte wpisy: {deleted}"),
                    _ => String::new(),
                };
                ui.colored_label(color, format!("{title} · {at}{extra}"));
            }
        });
        if test {
            if let Err(msg) = self.commander.send(&Command::TestTranscriptPrivacy { word: draft.1.trim().into() }) {
                self.cmd_status = Some((now_unix(), Err(msg)));
            }
        }
        if save {
            if let Err(msg) = self.commander.send(&Command::SetTranscriptPrivacy { enabled: draft.0, word: draft.1.trim().into(), seconds: draft.2 }) {
                self.cmd_status = Some((now_unix(), Err(msg)));
            }
        }
        if draft != current {
            self.privacy_draft = Some(draft);
        }
    }

    // ------------------------------------------------------------------ Ty

    fn page_personal(&mut self, ui: &mut egui::Ui) {
        let Some(saved) = self.model.profile.clone() else {
            kit::note(ui, "czekam na asystenta");
            return;
        };
        if !self.prof_dirty {
            self.prof = saved.clone();
        }
        let mut pick: Option<(Profile, String)> = None;
        let mut name_changed = false;
        self.pair(ui, |s, ui| {
            kit::card(ui, "chat", "Styl rozmowy", None, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                for ((key, label, opts), ic) in QUICK.iter().zip(["spark", "zap", "tasks", "person"]) {
                    icon_row(ui, ic, label, |ui| {
                        let cur = quick_get(&saved, key);
                        let sel = opts.iter().position(|o| o.0 == cur).or_else(|| opts.iter().position(|o| o.0.is_empty())).unwrap_or(0);
                        // krótsze napisy niż w QUICK (te idą też do komunikatu „ton: ciepły”)
                        let short = |v: &str, l: &'static str| if *key == "tone" && v == "blunt" { "Wprost" } else { l };
                        let items: Vec<(&str, &str)> = opts.iter().map(|o| ("", short(o.0, o.1))).collect();
                        if let Some(j) = kit::segments(ui, key, &items, sel, &[]) {
                            let mut p = saved.clone();
                            quick_set(&mut p, key, opts[j].0);
                            pick = Some((p, format!("{}: {}", label.to_lowercase(), opts[j].1.to_lowercase())));
                        }
                    });
                }
                icon_row(ui, "edit", "Twoje imię", |ui| {
                    let w = ui.available_width();
                    name_changed = kit::field(ui, "", &mut s.prof.name, "jak Wigner ma się do Ciebie zwracać", w, false).changed();
                });
            });
        }, |s, ui| {
            let ex = example(&s.prof_preview(&saved));
            egui::Frame::new().fill(kit::DEEP).stroke(egui::Stroke::new(1.0, kit::CARD_LINE)).corner_radius(18).inner_margin(20).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(250.0);
                ui.spacing_mut().item_spacing.y = 14.0;
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    egui::Frame::new().fill(Color32::from_rgb(22, 26, 39)).corner_radius(egui::CornerRadius { nw: 16, ne: 16, sw: 16, se: 4 })
                        .inner_margin(egui::Margin::symmetric(14, 9))
                        .show(ui, |ui| ui.label(egui::RichText::new("Jaka jutro pogoda?").size(13.5).color(look::TEXT2)));
                });
                ui.horizontal_top(|ui| {
                    look::orb(ui, 30.0, 0.0, true);
                    ui.add_space(4.0);
                    egui::Frame::new().fill(kit::a(look::ACCENT, 0.1)).stroke(egui::Stroke::new(1.0, kit::a(look::ACCENT, 0.25)))
                        .corner_radius(egui::CornerRadius { nw: 16, ne: 16, sw: 4, se: 16 }).inner_margin(egui::Margin::symmetric(16, 12))
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width() - 20.0);
                            ui.add(egui::Label::new(egui::RichText::new(ex).size(14.0).color(look::TEXT)).wrap());
                        });
                });
                ui.horizontal(|ui| {
                    ui.add_space(38.0);
                    let (r, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                    kit::icon(ui.painter(), r.center(), 13.0, "eye", kit::MUTED);
                    kit::note(ui, "podgląd na żywo");
                });
            });
        });
        if let Some((p, what)) = pick {
            self.send(Command::SetProfile(p), &what);
        }
        ui.add_space(10.0);
        let (mut c1, mut c2) = (name_changed, false);
        self.pair(ui, |s, ui| {
            let n = s.prof.about.chars().count();
            kit::card(ui, "home", "Ty i Twój dom", Some(&format!("{n} / 2000")), |ui| {
                c1 |= kit::area(ui, &mut s.prof.about, "Kim jesteś, gdzie mieszkasz, kto jeszcze jest w domu…", 5).changed();
            });
        }, |s, ui| {
            let n = s.prof.style.chars().count();
            kit::card(ui, "tasks", "Własne zasady", Some(&format!("{n} / 2000")), |ui| {
                c2 |= kit::area(ui, &mut s.prof.style, "np. temperatury bez „około”, przy pracy bez żartów", 5).changed();
            });
        });
        if c1 || c2 {
            self.prof_dirty = true;
        }
        if self.prof_dirty {
            let over = self.prof.about.chars().count() > 2000 || self.prof.style.chars().count() > 2000;
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 16.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 3.0, if over { look::RED } else { look::AMBER });
                ui.label(egui::RichText::new(if over { "za długie — najwyżej 2000 znaków" } else { "niezapisane" }).size(12.0)
                    .color(if over { look::RED } else { look::AMBER }));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if kit::button(ui, None, "Zapisz", true, !over).clicked() {
                        let mut p = saved.clone();
                        p.name = self.prof.name.trim().to_owned();
                        p.about = self.prof.about.clone();
                        p.style = self.prof.style.clone();
                        self.send(Command::SetProfile(p), "profil zapisany — nowa sesja mózgu za 2 s");
                        self.prof_dirty = false;
                    }
                    if kit::button(ui, None, "Cofnij", false, true).clicked() {
                        self.prof_dirty = false; // następna klatka wczyta z asystenta
                    }
                });
            });
        }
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
        kit::card_frame().inner_margin(egui::Margin { left: 16, right: 8, top: 6, bottom: 6 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 40.0), egui::Sense::hover());
                kit::icon(ui.painter(), r.center(), 18.0, "spark", look::VIOLET);
                let w = (ui.available_width() - 120.0).max(80.0);
                let te = ui.add(look::bare_edit(&mut self.ask_text, egui::FontId::proportional(14.0), w, "Co teraz robisz? np. oglądam zdjęcia")
                    .min_size(egui::vec2(w, 40.0)).align(egui::Align2::LEFT_CENTER));
                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if asking.is_some() {
                        ui.label(egui::RichText::new("dobieram akcje…").size(12.5).color(Color32::from_rgb(185, 168, 255)));
                    } else if kit::button(ui, None, "Ustaw", true, !self.ask_text.trim().is_empty()).clicked() {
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
        ui.add_space(10.0);
        match self.model.situation.clone().filter(|s| s.1 > now) {
            Some((text, until, actions)) => self.now_card(ui, &text, until, &actions),
            None => self.now_empty(ui),
        }
        ui.add_space(12.0);
        kit::head(ui, "", "Szybki start", None);
        let mut pick = None;
        let w = ((ui.available_width() - 20.0) / 3.0).floor();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (i, ((name, ..), ic)) in templates().into_iter().zip(["monitor", "film", "cook"]).enumerate() {
                let keys = ["→ ← B · 60 min", "spacja → ← · 2 h", "PgDn PgUp · 60 min"][i];
                if kit::pick_card(ui, w, ic, kit::a(look::VIOLET, 0.14), Color32::from_rgb(201, 184, 255), name, keys, false, true).clicked() {
                    pick = Some(i);
                }
            }
        });
        if let Some(i) = pick {
            let (name, _, text, minutes, actions) = templates().swap_remove(i);
            self.send(Command::SetSituation { text: text.into(), minutes, actions }, &format!("sytuacja: {}", name.to_lowercase()));
        }
    }

    fn now_card(&mut self, ui: &mut egui::Ui, text: &str, until: f64, actions: &[SituationAction]) {
        let now = now_unix();
        let left_min = ((until - now) / 60.0).ceil().max(1.0);
        let since = self.model.situation_since;
        let total = if since > 0.0 { ((until - since) / 60.0).max(left_min) } else { left_min.max(60.0) };
        let mut cmd: Option<(Command, String)> = None;
        egui::Frame::new().fill(kit::CARD).stroke(egui::Stroke::new(1.0, kit::a(look::VIOLET, 0.3))).corner_radius(18)
            .inner_margin(egui::Margin::symmetric(22, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    let (r, _) = ui.allocate_exact_size(egui::vec2(96.0, 96.0), egui::Sense::hover());
                    let c = r.center();
                    let p = ui.painter();
                    p.circle_stroke(c, 42.0, egui::Stroke::new(6.0, Color32::from_rgb(28, 26, 46)));
                    let frac = (left_min / total).clamp(0.0, 1.0) as f32;
                    let n = 60;
                    let pts: Vec<egui::Pos2> = (0..=n).map(|i| {
                        let a = (-90.0 + 360.0 * frac * i as f32 / n as f32).to_radians();
                        c + egui::vec2(a.cos(), a.sin()) * 42.0
                    }).collect();
                    p.add(egui::Shape::line(pts, egui::Stroke::new(6.0, look::VIOLET)));
                    p.text(c - egui::vec2(0.0, 5.0), egui::Align2::CENTER_CENTER, format!("{}", left_min as u64), look::light(28.0), look::TEXT);
                    p.text(c + egui::vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, "min", egui::FontId::proportional(11.0), kit::LABEL);
                    let w = (ui.available_width() - 150.0).max(120.0);
                    ui.allocate_ui_with_layout(egui::vec2(w, 96.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.add_space(16.0);
                        let how = if since > 0.0 { format!("trwa od {} min", ((now - since) / 60.0).floor().max(0.0) as u64) } else { "trwa".to_owned() };
                        ui.label(egui::RichText::new(how).size(11.5).color(Color32::from_rgb(185, 168, 255)));
                        ui.add(egui::Label::new(egui::RichText::new(text).size(15.0).color(look::TEXT)).wrap());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if kit::icon_btn(ui, "stop", 38.0, "zakończ teraz").clicked() {
                            cmd = Some((Command::ClearSituation, "sytuacja zakończona".into()));
                        }
                        if kit::button(ui, None, "+15 min", false, true).clicked() {
                            cmd = Some((Command::SetSituation { text: text.into(), minutes: (left_min + 15.0) as f32, actions: actions.to_vec() }, "+15 min".into()));
                        }
                    });
                });
            });
        ui.add_space(10.0);
        let n = actions.len();
        let editing_new = self.sit_edit == Some(n);
        kit::card(ui, "zap", "Szybkie akcje", Some("fraza → klawisz, bez mózgu"), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if n == 0 && !editing_new {
                kit::note(ui, "Wigner uznał, że tu nie są potrzebne. Możesz dodać własną.");
            }
            for i in 0..n + usize::from(editing_new) {
                if i > 0 {
                    let r = ui.available_rect_before_wrap();
                    ui.painter().line_segment([egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.min.y)], egui::Stroke::new(1.0, Color32::from_rgb(19, 22, 34)));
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
            if self.sit_edit.is_none() {
                ui.add_space(10.0);
                if kit::button(ui, Some("plus"), "Dodaj", false, true).clicked() {
                    self.sit_edit = Some(n);
                    self.sit_draft_phr.clear();
                    self.sit_draft_key = "right".into();
                }
            }
        });
        if let Some((c, what)) = cmd {
            self.sit_edit = None;
            self.send(c, &what);
        }
    }

    /// Edycja jednej akcji w wierszu. Zwraca gotową akcję po „Zapisz akcję”.
    fn action_editor(&mut self, ui: &mut egui::Ui) -> Option<SituationAction> {
        let mut out = None;
        egui::Frame::new().fill(kit::WELL).corner_radius(14).inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            let w = ui.available_width();
            kit::field(ui, "chat", &mut self.sit_draft_phr, "frazy po przecinku, np. dalej, następny slajd", w, false);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let cur = safe_action(&self.sit_draft_key).unwrap_or_default();
                for (k, label) in ACTION_OPTS {
                    if look::keycap(ui, label, cur == k, true).on_hover_text(k).clicked() {
                        self.sit_draft_key = k.to_owned();
                    }
                }
                kit::field(ui, "", &mut self.sit_draft_key, "inny, np. shift+f5, głośność:30", 200.0, true);
            });
            let ok = safe_action(&self.sit_draft_key);
            let (hint, col) = match &ok {
                Some(k) if !k.contains(':') => (format!("Wciśnie: {}", key_label(k)), look::FAINT),
                Some(k) => (format!("Zrobi: {}", action_label(k)), look::FAINT),
                None => ("Tego nie można przypiąć. Klawisze: strzałki, PgUp/PgDn, spacja, Enter, Esc, F1–F12, +/−, pojedyncze litery. \
                          Albo muzyka:pauza / głośność:-10 / światło:przyciemnij.".to_owned(), look::RED),
            };
            ui.add(egui::Label::new(egui::RichText::new(hint).size(12.0).color(col)).wrap());
            let phrases: Vec<String> = self.sit_draft_phr.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
            ui.horizontal(|ui| {
                if kit::button(ui, Some("check"), "Zapisz", true, ok.is_some() && !phrases.is_empty()).clicked() {
                    out = ok.clone().map(|keys| SituationAction { phrases: phrases.clone(), keys });
                }
                if kit::button(ui, None, "Anuluj", false, true).clicked() {
                    self.sit_edit = None;
                }
            });
        });
        out
    }

    fn now_empty(&mut self, ui: &mut egui::Ui) {
        kit::card_frame().inner_margin(egui::Margin::symmetric(22, 22)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
                let p = ui.painter();
                p.circle_stroke(r.center(), 31.0, egui::Stroke::new(1.0, Color32::from_rgb(30, 36, 54)));
                p.circle_filled(r.center(), 22.0, kit::a(look::VIOLET, 0.1));
                kit::icon(p, r.center(), 22.0, "clock", look::VIOLET);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("Nic się teraz nie dzieje").font(look::light(20.0)).color(look::TEXT));
                    kit::note(ui, "Wigner sam ustawi kontekst, gdy zaczniesz prezentację albo film.");
                });
            });
        });
    }

    // ------------------------------------------------------------------ Zadania

    fn page_watchers(&mut self, ui: &mut egui::Ui) {
        if self.model.connected.is_none() {
            kit::note(ui, "Brak połączenia z Wignerem.");
            return;
        }
        let Some(items) = self.model.watchers.clone() else {
            kit::note(ui, "Czekam na listę zadań.");
            return;
        };
        let mut action = None;
        kit::head(ui, "eye", "Gdy usłyszy…", Some("zapis zdarzeń z rozmów do pliku"));
        ui.add_space(2.0);
        if items.is_empty() {
            kit::note(ui, "Brak reguł. Powiedz np. „zapisuj, kiedy piję kawę”.");
        }
        let gap = 12.0;
        let n = kit::fit(ui, 300.0, 2, gap);
        let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor();
        for chunk in items.chunks(n) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for wt in chunk {
                    ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(w);
                        let row = TaskRow { kind: TaskKind::Watcher, id: &wt.id, name: &wt.name, rule: &wt.pattern,
                            file: &wt.file, columns: Some(&wt.columns), enabled: wt.enabled, notify: None, every_min: None,
                            options: OrderOptions::default() };
                        action = row.show(ui, &mut self.task_form).or(action.take());
                    });
                }
            });
            ui.add_space(gap - 8.0);
        }
        ui.add_space(10.0);
        kit::head(ui, "refresh", "Co jakiś czas", Some("stałe zlecenia dla mózgu"));
        ui.add_space(2.0);
        let orders = self.model.standing_orders.clone();
        if orders.is_empty() {
            kit::note(ui, "Brak zadań cyklicznych.");
        }
        for o in &orders {
            let row = TaskRow { kind: TaskKind::Order, id: &o.id, name: &o.name, rule: &o.task,
                file: &o.file, columns: None, enabled: o.enabled, notify: Some(o.notify), every_min: Some(o.every_min),
                options: o.options };
            action = row.show(ui, &mut self.task_form).or(action.take());
            ui.add_space(2.0);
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

    // ------------------------------------------------------------------ Przypomnienia

    fn page_reminders(&mut self, ui: &mut egui::Ui) {
        let now = now_unix();
        let reps = [("none", "1×", "raz"), ("daily", "D", "codziennie"), ("weekdays", "P–P", "dni robocze"), ("weekly", "T", "co tydzień")];
        let mut add = false;
        kit::card_frame().inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let tr = kit::field(ui, "clock", &mut self.rem_time, "18:00", 110.0, true);
                tr.on_hover_text("godzina (GG:MM)");
                let w = (ui.available_width() - 4.0 * 46.0 - 44.0 - 30.0).max(120.0);
                let te = kit::field(ui, "", &mut self.rem_text, "o czym przypomnieć?", w, false);
                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    add = true;
                }
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, (_, short, long)) in reps.iter().enumerate() {
                    if kit::chip(ui, short, self.rem_repeat == i).on_hover_text(*long).clicked() {
                        self.rem_repeat = i;
                    }
                }
                ui.add_space(6.0);
                if kit::round_btn(ui, "plus", 40.0, "dodaj", true).clicked() {
                    add = true;
                }
            });
        });
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
            kit::icon(ui.painter(), r.center(), 14.0, "mic", kit::MUTED);
            kit::note(ui, "albo powiedz: „przypomnij mi jutro o dziewiątej…”");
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
        ui.add_space(10.0);
        let all = self.model.reminders.clone().unwrap_or_default();
        let (timers, plans): (Vec<_>, Vec<_>) = all.into_iter().partition(|r| r.kind == "minutnik");
        let (mut remove, mut remove2) = (None, None);
        self.pair(ui, |_, ui| {
            kit::card(ui, "timer", "Minutniki", None, |ui| {
                if timers.is_empty() {
                    kit::note(ui, "Żaden nie tyka. Powiedz: „minutnik 10 minut”.");
                }
                for r in &timers {
                    let left = (r.due - now).max(0.0);
                    egui::Frame::new().fill(kit::a(look::AMBER, 0.07)).stroke(egui::Stroke::new(1.0, kit::a(look::AMBER, 0.3))).corner_radius(14)
                        .inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("{:02}:{:02}", (left / 60.0) as u64, (left % 60.0) as u64)).font(look::light(30.0)).color(look::AMBER));
                                ui.add_space(8.0);
                                ui.label(egui::RichText::new(&r.text).size(13.5).color(look::TEXT2));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if kit::ghost_icon(ui, "x", "usuń", true).clicked() {
                                        remove = Some(r.id.clone());
                                    }
                                });
                            });
                        });
                }
            });
        }, |_, ui| {
            kit::card(ui, "bell", "Zaplanowane", None, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if plans.is_empty() {
                    kit::note(ui, "Nic nie czeka.");
                }
                for (i, r) in plans.iter().enumerate() {
                    if i > 0 {
                        let rr = ui.available_rect_before_wrap();
                        ui.painter().line_segment([egui::pos2(rr.min.x, rr.min.y), egui::pos2(rr.max.x, rr.min.y)], egui::Stroke::new(1.0, Color32::from_rgb(19, 22, 34)));
                    }
                    let rep = r.repeat != "none" && !r.repeat.is_empty();
                    let head = r.label.strip_suffix(&format!(": {}", r.text)).unwrap_or(&r.label).to_owned();
                    let (time, rep_txt) = head.split_once(", ").map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or((head.clone(), String::new()));
                    let left = r.due - now;
                    let when = if (0.0..600.0).contains(&left) { format!("{}:{:02}", (left / 60.0) as u64, (left % 60.0) as u64) } else { time };
                    ui.horizontal(|ui| {
                        ui.set_min_height(44.0);
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.label(egui::RichText::new(when).size(14.5).color(if rep { look::ACCENT } else { look::TEXT }));
                        ui.label(egui::RichText::new(&r.text).size(13.5).color(look::TEXT2));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if kit::ghost_icon(ui, "x", "usuń przypomnienie", true).clicked() {
                                remove2 = Some(r.id.clone());
                            }
                            if rep {
                                kit::info_chip(ui, "repeat", &rep_txt, look::ACCENT, "powtarza się");
                            }
                        });
                    });
                }
            });
        });
        if let Some(id) = remove.or(remove2) {
            self.send(Command::RemoveReminder { id }, "usuń przypomnienie");
        }
    }

    // ------------------------------------------------------------------ Wygląd

    fn page_look(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width() >= 720.0;
        let left_w = if wide { 340.0f32.min(ui.available_width() * 0.42) } else { ui.available_width() };
        let preview = |s: &mut Self, ui: &mut egui::Ui| {
            kit::card_frame().inner_margin(14).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 12.0;
                let side = ui.available_width();
                egui::Frame::new().fill(Color32::from_rgb(3, 4, 7)).stroke(egui::Stroke::new(1.0, Color32::from_rgb(17, 20, 30))).corner_radius(14).show(ui, |ui| {
                    ui.set_width(side);
                    ui.vertical_centered(|ui| s.hero_ui(ui, side.min(300.0), false));
                });
                s.preview_switch(ui);
                let n = wigner_cloud::STYLES.len();
                let gap = 6.0;
                let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (i, name) in wigner_cloud::STYLES.iter().enumerate() {
                        if kit::style_tile(ui, w, i, s.prefs.style == i as u32).on_hover_text(*name).clicked() {
                            s.prefs.style = i as u32;
                        }
                    }
                });
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(wigner_cloud::STYLES.get(s.prefs.style as usize).copied().unwrap_or("")).size(13.0).color(look::TEXT));
                });
            });
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                ui.allocate_ui_with_layout(egui::vec2(left_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(left_w);
                    preview(self, ui);
                });
                let rw = ui.available_width();
                ui.allocate_ui_with_layout(egui::vec2(rw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(rw);
                    self.look_controls(ui);
                });
            });
        } else {
            preview(self, ui);
            ui.add_space(10.0);
            self.look_controls(ui);
        }
    }

    fn look_controls(&mut self, ui: &mut egui::Ui) {
        kit::card(ui, "sliders", "Chmura", None, |ui| {
            let p = &mut self.prefs;
            let mut t_size = look::lin(p.size, 120.0, 900.0);
            let mut t_part = look::logn(p.particles as f32, 4096.0, 262_144.0);
            let mut t_bri = look::logn(p.brightness, 0.05, 2.0);
            let mut t_trail = look::lin(p.trail, 0.0, 0.95);
            let mut t_pt = look::logn(p.point_size, 0.004, 0.04);
            let mut t_spin = look::lin(p.spin, -1.0, 1.0);
            let (size, parts, bri, trail, pt, spin) = (p.size, p.particles, p.brightness, p.trail, p.point_size, p.spin);
            let two = ui.available_width() >= 420.0;
            let rows: [[(&str, &str, &mut f32, String); 2]; 3] = [
                [("maximize", "wielkość na pulpicie", &mut t_size, format!("{size:.0} px")), ("dots", "cząstki", &mut t_part, format!("{}k", parts / 1024))],
                [("sun", "jasność", &mut t_bri, format!("{bri:.2}")), ("trail", "smuga", &mut t_trail, format!("{trail:.2}"))],
                [("spark", "iskry", &mut t_pt, format!("{:.1}", pt * 100.0)), ("rotate", "obrót", &mut t_spin, format!("{spin:+.2}"))],
            ];
            for row in rows {
                if two {
                    let [a, b] = row;
                    kit::cols(ui, 2, 22.0, |ui, i| {
                        let (ic, tip, t, v) = if i == 0 { (a.0, a.1, &mut *a.2, &a.3) } else { (b.0, b.1, &mut *b.2, &b.3) };
                        kit::icon_slider(ui, ic, tip, t, v);
                    });
                } else {
                    for (ic, tip, t, v) in row {
                        kit::icon_slider(ui, ic, tip, t, &v);
                    }
                }
            }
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
        });
        ui.add_space(10.0);
        kit::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            kit::head(ui, "layers", "Na wierzchu", None);
            let cur = match self.prefs.layer {
                Layer::Desktop | Layer::Normal => 0,
                Layer::Active if !self.prefs.show_on_speech => 1,
                Layer::Active => 2,
                Layer::Top => 3,
            };
            if let Some(i) = kit::segments(ui, "layer", &[("layers", "nigdy"), ("bulb", "gdy myśli"), ("wave", "gdy do niego"), ("pin", "zawsze")], cur,
                &["chmura zawsze pod oknami", "od chwili, gdy zaczyna myśleć, do końca odpowiedzi", "gdy Wigner rozpozna, że mówisz do niego, także bez imienia", "zawsze nad oknami"])
            {
                match i {
                    0 => self.prefs.layer = Layer::Desktop,
                    1 => { self.prefs.layer = Layer::Active; self.prefs.show_on_speech = false; }
                    2 => { self.prefs.layer = Layer::Active; self.prefs.show_on_speech = true; }
                    _ => self.prefs.layer = Layer::Top,
                }
            }
            ui.add_space(6.0);
            kit::head(ui, "gauge", "Płynność · fps", None).on_hover_text("klatki na sekundę chmury: więcej = gładziej, ale więcej CPU");
            let opts = [30u32, 60, 120, 240];
            let cur = opts.iter().position(|&f| f >= self.prefs.fps).unwrap_or(3);
            if let Some(i) = kit::segments(ui, "fps", &[("", "30"), ("", "60"), ("", "120"), ("", "240")], cur, &[]) {
                self.prefs.fps = opts[i];
            }
        });
        ui.add_space(12.0);
        kit::head(ui, "monitor", "Chmura na pulpicie", None);
        ui.add_space(2.0);
        let p = &self.prefs;
        let items = [
            ("eye", "Widoczna", None, p.visible, "Wyłączona: Wigner dalej słucha, tylko go nie widać."),
            ("captions", "Napisy", None, p.subtitles, "To, co Wigner mówi, pojawia się pod chmurą."),
            ("lock", "Przypięta", None, p.locked, "Klik przelatuje przez chmurę do pulpitu, nie da się jej przesunąć."),
        ];
        match kit::toggle_grid(ui, &items, 120.0) {
            Some(0) => self.prefs.visible = !self.prefs.visible,
            Some(1) => self.prefs.subtitles = !self.prefs.subtitles,
            Some(2) => self.prefs.locked = !self.prefs.locked,
            _ => {}
        }
    }

    // ------------------------------------------------------------------ System

    fn audio_hosts(&mut self, ui: &mut egui::Ui) {
        let Some(audio) = self.model.audio.clone() else { return };
        let connected = self.model.connected.is_some();
        let mut hosts = audio.hosts.clone();
        if let Some(remote) = &self.model.remote {
            for h in &remote.hosts {
                if h.windows && !hosts.iter().any(|name| name.eq_ignore_ascii_case(&h.host)) {
                    hosts.push(h.host.clone());
                }
            }
        }
        let mut change = None;
        kit::card_frame().inner_margin(egui::Margin::symmetric(22, 16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Diaryzacja i synteza mowy").size(17.0).color(look::TEXT));
            kit::note(ui, "Po utracie połączenia ten komputer przejmuje pracę. Po powrocie wybranego komputera Wigner automatycznie wraca na niego.");
            for (key, title, route) in [
                ("diar", "Diaryzacja · kto mówi", &audio.diar),
                ("phonon", "Phonon · głos", &audio.phonon),
            ] {
                ui.add_space(10.0);
                ui.push_id(key, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(title).size(15.0).color(look::TEXT));
                        let host = if route.active.is_empty() { "Ten komputer" } else { &route.active };
                        let now = format!("Teraz · {host} · {}", route.device.to_uppercase());
                        let (status, col) = match route.state.as_str() {
                            _ if !connected => ("Brak połączenia z Wignerem".into(), kit::MUTED),
                            "inactive" => ("Phonon nieaktywny".into(), kit::MUTED),
                            "offline" => ("Usługa nie odpowiada".into(), look::AMBER),
                            "unsupported" => ("Ten tryb działa tylko lokalnie".into(), kit::MUTED),
                            "fallback" => (format!("{now} · rezerwa"), look::AMBER),
                            "switching" => (format!("{now} · przełączanie"), look::AMBER),
                            _ => (now, look::GREEN),
                        };
                        ui.label(egui::RichText::new(status).size(12.5).color(col));
                    });
                    ui.add_enabled_ui(connected && route.state != "unsupported", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if kit::chip(ui, "Ten komputer", route.selected.is_empty()).clicked() {
                                change = Some((key, String::new()));
                            }
                            for name in &hosts {
                                if kit::chip(ui, name, &route.selected == name).clicked() {
                                    change = Some((key, name.clone()));
                                }
                            }
                        });
                    });
                });
            }
            ui.add_space(8.0);
            ui.collapsing("Komputery audio · Windows", |ui| {
                kit::note(ui, "Wymagany jest skonfigurowany pracownik audio przez SSH. Diaryzacja przesyła nagranie i pamięć głosów, Phonon przesyła tekst. Dodanie aliasu tutaj nie uruchamia Basala.");
                for name in &audio.hosts {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        if &audio.diar.selected != name && &audio.phonon.selected != name
                            && kit::icon_btn(ui, "trash", 28.0, "Usuń z listy audio").clicked() {
                            change = Some(("remove", name.clone()));
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.audio_draft).hint_text("Alias SSH").desired_width(160.0).char_limit(128));
                    let name = self.audio_draft.trim();
                    let valid = connected && name.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                        && !hosts.iter().any(|h| h.eq_ignore_ascii_case(name));
                    if kit::button(ui, None, "Dodaj", true, valid).clicked() && valid {
                        change = Some(("add", name.to_owned()));
                        self.audio_draft.clear();
                    }
                });
            });
        });
        if let Some((action, host)) = change {
            self.send(Command::SetAudioHost { action: action.into(), host }, "Komputer audio");
        }
        ui.add_space(10.0);
    }

    fn page_system(&mut self, ui: &mut egui::Ui) {
        if let Some(mut config) = self.model.remote.clone() {
            let mut changed = false;
            kit::card_frame().inner_margin(egui::Margin::symmetric(22, 16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let active = config.hosts.iter().position(|h| h.ready);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Zdalna bramka Basal").size(17.0).color(look::TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if kit::switch(ui, config.enabled).on_hover_text("Przesyłaj kontekst rozmowy przez SSH").clicked() {
                            config.enabled = !config.enabled;
                            changed = true;
                        }
                        let (text, color) = if self.model.connected.is_none() {
                            ("Brak połączenia", look::FAINT)
                        } else if !config.enabled || config.hosts.is_empty() {
                            ("Lokalnie", kit::MUTED)
                        } else if self.model.listening == Some(false) {
                            ("Nasłuch wyłączony", kit::MUTED)
                        } else if active.is_some() {
                            ("Zdalnie · SSH", look::GREEN)
                        } else {
                            ("Lokalnie · szukam połączenia", look::AMBER)
                        };
                        ui.label(egui::RichText::new(text).size(12.5).color(color));
                    });
                });
                ui.add_space(6.0);
                kit::note(ui, "Basal korzysta z pierwszego gotowego komputera. Pozostałe ładują model na zapas. Bez połączenia działa lokalnie.");
                ui.add_space(8.0);
                let mut remove = None;
                let mut promote = None;
                for (i, h) in config.hosts.iter().enumerate() {
                    ui.push_id(i, |ui| ui.horizontal(|ui| {
                        kit::note(ui, &format!("{}.", i + 1));
                        ui.add(egui::Label::new(egui::RichText::new(&h.host).color(look::TEXT)).truncate())
                            .on_hover_text(&h.host);
                        kit::note(ui, if h.windows { "Windows" } else { "macOS / Linux" });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if kit::icon_btn(ui, "trash", 30.0, "Usuń z listy").clicked() {
                                remove = Some(i);
                            }
                            if i > 0 && kit::chip(ui, "Wyżej", false).clicked() {
                                promote = Some(i);
                            }
                            let (label, col) = if !config.enabled || self.model.listening == Some(false) {
                                ("Pauza", kit::MUTED)
                            } else if active == Some(i) {
                                ("Aktywny", look::GREEN)
                            } else if h.ready {
                                ("Rezerwa", kit::LABEL)
                            } else {
                                ("Czekam", look::AMBER)
                            };
                            ui.label(egui::RichText::new(label).size(12.5).color(col));
                        });
                    }));
                }
                if let Some(i) = remove {
                    if config.hosts.remove(i).host == config.whisper {
                        config.whisper.clear();
                    }
                    changed = true;
                } else if let Some(i) = promote {
                    config.hosts.swap(i, i - 1);
                    changed = true;
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let (name, windows) = &mut self.remote_draft;
                    ui.add(egui::TextEdit::singleline(name).hint_text("Alias SSH").desired_width(160.0).char_limit(128));
                    if kit::chip(ui, "Windows", *windows).clicked() { *windows = true; }
                    if kit::chip(ui, "macOS / Linux", !*windows).clicked() { *windows = false; }
                    let host = name.trim();
                    let valid = host.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && host.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                        && !config.hosts.iter().any(|h| h.host.eq_ignore_ascii_case(host));
                    if kit::button(ui, None, "Dodaj", true, valid)
                        .on_hover_text("Komputer musi mieć skonfigurowany SSH i skrypt wybranego silnika").clicked() && valid {
                        config.hosts.push(wigner_proto::event::RemoteHost {
                            host: host.into(), windows: *windows, ready: false,
                        });
                        name.clear();
                        changed = true;
                    }
                });
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("Rozpoznawanie mowy").size(16.0).color(look::TEXT));
                    let (status, color) = if self.model.connected.is_none() {
                        ("Brak połączenia", kit::MUTED)
                    } else if config.whisper.is_empty() {
                        ("Lokalnie", kit::MUTED)
                    } else if self.model.listening == Some(false) {
                        ("Nasłuch wyłączony", kit::MUTED)
                    } else if !config.whisper_active {
                        ("Wybierz lokalnie Whisper large-v3-turbo", kit::MUTED)
                    } else if config.whisper_ready {
                        ("Zdalnie · SSH", look::GREEN)
                    } else {
                        ("Lokalnie · czekam na połączenie", look::AMBER)
                    };
                    ui.label(egui::RichText::new(status).size(12.5).color(color));
                });
                kit::note(ui, "Audio trafia przez SSH tylko na wybrany komputer. W razie awarii ten sam fragment rozpozna lokalny Whisper.");
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if kit::chip(ui, "Ten komputer", config.whisper.is_empty()).clicked() {
                        config.whisper.clear();
                        changed = true;
                    }
                    for h in &config.hosts {
                        if kit::chip(ui, &h.host, config.whisper == h.host).clicked() {
                            config.whisper = h.host.clone();
                            changed = true;
                        }
                    }
                });
                if !config.whisper.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Model zdalny");
                        for (model, label) in [
                            ("whisper-large-v3-turbo", "Whisper Turbo"),
                            ("cohere-transcribe-2-nano", "Cohere 2.0 nano"),
                            ("cohere-transcribe-2", "Cohere 2.0"),
                        ] {
                            if kit::chip(ui, label, config.remote_asr_model == model).clicked() {
                                config.remote_asr_model = model.into();
                                changed = true;
                            }
                        }
                    });
                    if config.remote_asr_model.starts_with("cohere-") {
                        kit::note(ui, "Cohere nie używa kontekstu rozmowy i nie zwraca czasów słów.");
                    } else {
                        kit::note(ui, "Whisper może otrzymać również kontekst rozmowy.");
                    }
                }
            });
            if changed {
                self.send(Command::SetRemote { enabled: config.enabled, hosts: config.hosts, whisper: config.whisper, remote_asr_model: config.remote_asr_model }, "Obliczenia przez SSH");
            }
            ui.add_space(10.0);
        }
        self.audio_hosts(ui);
        let st = self.updater.status.lock().map(|s| s.clone()).unwrap_or_default();
        let (ic, col, title) = if st.updating {
            ("download", look::ACCENT, "Aktualizuję — za chwilę wstanę od nowa".to_owned())
        } else if st.checking {
            ("refresh", look::AMBER, "Sprawdzam…".to_owned())
        } else if let Some(e) = &st.error {
            ("x", look::RED, e.clone())
        } else if st.behind > 0 {
            ("download", look::ACCENT, format!("Jest nowa wersja · {} {}", st.behind, if st.behind == 1 { "zmiana" } else { "zmian" }))
        } else if st.checked.is_some() {
            ("check", look::GREEN, "Aktualna wersja".to_owned())
        } else {
            ("clock", look::FAINT, "Sprawdzę za chwilę".to_owned())
        };
        kit::card_frame().inner_margin(egui::Margin::symmetric(22, 18)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 15, kit::a(col, 0.1));
                kit::icon(ui.painter(), r.center(), 24.0, ic, col);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(title).size(17.0).color(look::TEXT));
                    let last = st.last.as_deref().map(|l| format!(" · ostatnio {l}")).unwrap_or_default();
                    ui.label(egui::RichText::new(format!("{}{last}", st.version)).font(egui::FontId::monospace(11.5)).color(kit::MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if kit::switch(ui, self.prefs.auto_update).on_hover_text("nowe wersje z GitHuba instalują się same, gdy nic nie mówisz").clicked() {
                        self.prefs.auto_update = !self.prefs.auto_update;
                    }
                    ui.label(egui::RichText::new("Automatycznie").size(13.0).color(look::TEXT2));
                    if st.behind > 0 && !st.updating && kit::button(ui, Some("download"), "Aktualizuj", true, true).clicked() {
                        let _ = self.prefs.save();
                        self.updater.spawn_update(true);
                    }
                    if kit::icon_btn(ui, "refresh", 38.0, "sprawdź teraz").clicked() {
                        self.updater.check_now();
                    }
                });
            });
        });
        ui.add_space(10.0);
        kit::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 20.0), egui::Sense::hover());
                kit::icon(ui.painter(), r.center(), 18.0, "chart", kit::LABEL);
                ui.label(egui::RichText::new("Czasy etapów").size(13.0).color(kit::LABEL));
                kit::note(ui, "· ostatnie odpowiedzi");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if kit::switch(ui, self.prefs.debug_timing).on_hover_text("rozkład też w linijce pod chmurą").clicked() {
                        self.prefs.debug_timing = !self.prefs.debug_timing;
                    }
                });
            });
            if self.prefs.debug_timing {
                ui.add_space(12.0);
                latency_panel(ui, &self.model);
            }
        });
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
