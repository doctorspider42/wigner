"""Sytuacja: kontekst, który mózg ustawia sobie sam („prowadzi prezentację”), na jakiś czas.

Po co: bramka (basal) przy każdej wypowiedzi widzi tylko ostatnie 90 s transkrypcji. Przy prezentacji
człowiek przez dwie minuty mówi do sali, a potem rzuca „dalej” — okno rozmowy dawno zamknięte,
`addressee` krzyczy „osoba”. Z opisem sytuacji basal wie, że krótkie polecenia slajdów są do asystenta,
a „na następnym slajdzie zobaczymy…” to dalej gadka do sali.

Do tego szybkie akcje, które mózg przygotowuje razem z sytuacją: fraza → klawisze. „Dalej” wciska
strzałkę w prawo od razu, bez bramki i bez mózgu, i niczego nie mówi (głośniki na prezentacji).

Tag mózgu (osobna linia na końcu odpowiedzi, nie jest czytany na głos):
    [SYTUACJA <minuty> | <opis> | <fraza>, <fraza> = <klawisze>; <fraza> = <klawisze>]
    [SYTUACJA koniec]

    python situation.py "[SYTUACJA 45 | prowadzi prezentację | dalej, następny slajd = right; wstecz = left]" "dalej"
"""
from __future__ import annotations

import difflib
import json
import re
import sys
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path

import fast

MAX_MINUTES = 8 * 60       # dłużej niż dzień pracy nie ma sensu — i tak wygaśnie
DEFAULT_MINUTES = 60
MAX_ACTIONS = 12
MAX_KEYS = 4               # w jednej akcji najwyżej tyle naciśnięć („right right”)

# Klawisze, które wolno przypiąć do frazy. Nawigacja i to, czego używają prezentacje / odtwarzacze
# (b/w = czarny/biały ekran w PowerPoincie, f5 = start pokazu, esc = koniec). Bez win, alt, delete,
# backspace i ctrl+litera (zamknięcie okna, zapis, druk) — szybka akcja leci bez potwierdzenia
# do okna, które akurat ma fokus, więc nic, co da się zepsuć.
SAFE_KEYS = {"left", "right", "up", "down", "pageup", "pagedown", "home", "end", "space", "enter", "esc", "escape",
             "tab", "plus", "minus", *(f"f{i}" for i in range(1, 13))}   # plus/minus: zoom (ctrl+plus)
MODIFIERS = {"shift", "ctrl"}


def safe_keys(keys: str) -> str | None:
    """'right', 'shift+f5', 'right right' → znormalizowane; coś spoza listy → None."""
    combos = keys.lower().split()
    if not 0 < len(combos) <= MAX_KEYS:
        return None
    for combo in combos:
        parts = combo.split("+")
        *mods, k = parts
        if any(m not in MODIFIERS for m in mods) or len(set(mods)) != len(mods):
            return None
        if k in SAFE_KEYS:
            continue
        if len(k) == 1 and k.isalnum() and "ctrl" not in mods:   # „b” czarny ekran, „1”+enter skok do slajdu
            continue
        return None
    return " ".join(combos)


# ---------------------------------------------------------------- typy akcji
# Akcja to „<typ>:<argument>” albo same klawisze (stary zapis): „right”, „muzyka:pauza”, „głośność:-10”,
# „światło:przyciemnij@salon”. Wszystkie tu są bezpieczne: nic nie da się nimi zepsuć ani wysłać, więc może
# je ustawiać mózg. Kliki i skrypty (gdy będą) zakłada tylko człowiek.
MEDIA = {"pauza": "pauza", "play": "pauza", "wznow": "pauza", "stop": "pauza",
         "nastepny": "następny", "nastepna": "następny", "dalej": "następny",
         "poprzedni": "poprzedni", "poprzednia": "poprzedni", "wstecz": "poprzedni"}
LIGHT = {"zgas": "zgaś", "wylacz": "zgaś", "zapal": "zapal", "wlacz": "zapal",
         "przyciemnij": "przyciemnij", "sciemnij": "przyciemnij", "rozjasnij": "rozjaśnij"}
KINDS = {"klawisz": "klawisz", "klawisze": "klawisz", "muzyka": "muzyka", "media": "muzyka",
         "glosnosc": "głośność", "swiatlo": "światło", "swiatla": "światło"}


def _plain(s: str) -> str:
    return " ".join(fast.norm_words(s))


def safe_action(spec: str) -> str | None:
    """Akcja z tagu albo okna → postać kanoniczna; coś spoza bezpiecznych typów → None."""
    spec = " ".join(str(spec).split())
    kind, sep, arg = spec.partition(":")
    if not sep:
        return safe_keys(spec)
    k = KINDS.get(_plain(kind))
    arg = arg.strip()
    if k == "klawisz":
        return safe_keys(arg)
    if k == "muzyka":
        v = MEDIA.get(_plain(arg))
        return f"muzyka:{v}" if v else None
    if k == "głośność":
        a = arg.replace(" ", "").replace("%", "").lower()
        if _plain(a) in ("wycisz", "mute"):
            return "głośność:wycisz"
        if _plain(a) in ("odcisz", "unmute"):
            return "głośność:odcisz"
        if re.fullmatch(r"[+-]\d{1,2}", a) and 0 < abs(int(a)) <= 50:
            return f"głośność:{int(a):+d}"
        if re.fullmatch(r"\d{1,3}", a) and 0 <= int(a) <= 100:
            return f"głośność:{int(a)}"
        return None
    if k == "światło":
        cmd, _, room = arg.partition("@")
        c = _plain(cmd)
        if m := re.fullmatch(r"jasnosc (\d{1,3})", c):
            if not 1 <= int(m.group(1)) <= 100:
                return None
            c = f"jasność {int(m.group(1))}"
        else:
            c = LIGHT.get(c)
            if not c:
                return None
        room = " ".join(room.split())
        if room and not re.fullmatch(r"[\w ąćęłńóśźżĄĆĘŁŃÓŚŹŻ-]{1,30}", room):
            return None
        return f"światło:{c}" + (f"@{room}" if room else "")
    return None


def split_action(spec: str) -> tuple[str, str]:
    """Kanoniczna akcja → (typ, argument); same klawisze → („klawisz”, klawisze)."""
    kind, sep, arg = spec.partition(":")
    return (kind, arg) if sep and kind in ("muzyka", "głośność", "światło", "klawisz") else ("klawisz", spec)


@dataclass
class Action:
    phrases: list[str]        # tak jak napisał mózg („następny slajd”)
    keys: str                 # akcja w postaci kanonicznej (nazwa pola z czasów, gdy były tylko klawisze)

    def words(self) -> list[list[str]]:
        return [w for p in self.phrases if (w := fast.norm_words(p))]


@dataclass
class Situation:
    text: str
    until: float
    actions: list[Action] = field(default_factory=list)
    since: float = 0.0

    def left_s(self, now: float | None = None) -> float:
        return self.until - (now or time.time())

    def describe(self) -> str:
        """Jedna linia dla mózgu: co ustawił i ile jeszcze."""
        mins = max(1, round(self.left_s() / 60))
        acts = "; ".join(f"{', '.join(a.phrases)} = {a.keys}" for a in self.actions)
        return f"{self.text} (wygasa za {mins} min" + (f"; szybkie akcje: {acts}" if acts else "") + ")"

    def match(self, text: str, name: str) -> Action | None:
        """Całe zdanie albo jego OSTATNI człon to jedna z fraz (poza imieniem i wypełniaczami).

        Ostatni człon, bo na prezentacji polecenie leci na końcu gadki do sali: „…ale tam przejdziemy
        za chwilę. Dobrze, komputer, następny slajd proszę.” Bez tego szło przez bramkę i mózg (4–16 s).
        Człon = tekst po ostatniej kropce / przecinku / wykrzykniku; dalej musi być SAMĄ frazą, więc
        „na następnym slajdzie zobaczymy…” czy „i tak dalej” nic nie odpalą. Przeczenie albo pytanie
        w członie to nie polecenie."""
        if text.rstrip().endswith("?"):
            return None
        for part in (text, re.split(r"[.,!;:…]+", text.strip().rstrip(".,!;:… ").strip())[-1]):
            if a := self._match_words(fast.norm_words(part), name):
                return a
        return None

    def _match_words(self, words: list[str], name: str) -> Action | None:
        if not words or "nie" in words or "czy" in words:
            return None
        nm = fast.norm_words(name)[:1]
        if nm:
            words = [w for j, w in enumerate(words) if not (j < 2 and len(w) >= 4
                     and difflib.SequenceMatcher(None, w, nm[0]).ratio() >= (0.5 if j == 0 else 0.66))]
        words = [w for w in words if w not in FILLERS]
        if not words:
            return None
        for a in self.actions:
            for p in a.words():
                p = [w for w in p if w not in FILLERS] or p
                if len(p) == len(words) and all(fast._like(w, [q], 0.8) for w, q in zip(words, p)):
                    return a
        return None


# Wypełniacze jak w fast.py, ale bez „dalej”/„to”/„na”, które same bywają poleceniem albo jego częścią.
FILLERS = {"prosze", "hej", "ej", "ok", "okej", "dobra", "dobrze", "no", "teraz", "juz", "mozesz", "jeszcze", "szybko",
           "ale", "a", "i", "oj", "komputer", "komputerze", "asystent", "asystencie",
           # „a ja poproszę następny” — z prawdziwej prezentacji, szło przez mózg (3,6–3,8 s)
           "ja", "poprosze", "poprosimy", "prosimy", "prosilbym", "prosilabym", "daj", "dawaj", "to", "tak", "okay"}

TAG = re.compile(r"\[\s*SYTUACJA\s+(.*)\]\s*$", re.I | re.S)


def parse_tag(tag: str, now: float | None = None) -> Situation | None | str:
    """Tag → Situation; „koniec” → None; śmieci → str z powodem (do logu)."""
    m = TAG.fullmatch(tag.strip())
    if not m:
        return "to nie tag SYTUACJA"
    body = m.group(1).strip()
    if fast.norm_words(body)[:1] in (["koniec"], ["stop"], ["wyczysc"], ["brak"]):
        return None
    parts = [p.strip() for p in body.split("|")]
    mins = DEFAULT_MINUTES
    if parts and re.fullmatch(r"\d+(?:[.,]\d+)?", parts[0]):
        mins = float(parts.pop(0).replace(",", "."))
    mins = max(1.0, min(mins, MAX_MINUTES))
    if not parts or not parts[0]:
        return "brak opisu sytuacji"
    text = parts[0][:400]
    actions: list[Action] = []
    for chunk in "|".join(parts[1:]).split(";"):
        if "=" not in chunk:
            continue
        phrases, keys = chunk.rsplit("=", 1)
        k = safe_action(keys.strip())
        ph = [p.strip() for p in phrases.split(",") if fast.norm_words(p)]
        if k and ph:
            actions.append(Action(ph[:6], k))
    now = time.time() if now is None else now
    return Situation(text, now + mins * 60, actions[:MAX_ACTIONS], since=now)


def from_ui(text: str, minutes: float, actions: list, now: float | None = None, since: float | None = None) -> Situation:
    """Sytuacja z okna „Teraz” (edycja / ręczne ustawienie). Te same bezpieczniki co z tagu,
    ale głośno: zły klawisz albo pusta fraza to błąd z opisem, nie ciche pominięcie."""
    text = (text or "").strip()[:400]
    if not text:
        raise ValueError("opis sytuacji nie może być pusty")
    if not 0 < minutes <= MAX_MINUTES:
        raise ValueError(f"czas od 1 min do {MAX_MINUTES // 60} h")
    out: list[Action] = []
    for i, a in enumerate(actions[:MAX_ACTIONS], 1):
        ph = [p.strip() for p in (a.get("phrases") or []) if fast.norm_words(str(p))]
        k = safe_action(str(a.get("keys") or ""))
        if not ph:
            raise ValueError(f"akcja {i}: brak frazy")
        if not k:
            raise ValueError(f"akcja {i}: „{a.get('keys')}” to ani bezpieczny klawisz, ani muzyka / głośność / światło")
        out.append(Action(ph[:6], k))
    now = time.time() if now is None else now
    return Situation(text, now + minutes * 60, out, since=since or now)


class Store:
    """Bieżąca sytuacja, z plikiem — przeżyje restart asystenta (TTL i tak pilnuje końca)."""

    def __init__(self, path: Path):
        self.path = path
        self.cur: Situation | None = None
        try:
            d = json.loads(path.read_text(encoding="utf-8"))
            s = Situation(d["text"], d["until"], [Action(**a) for a in d.get("actions", [])], d.get("since", 0.0))
            if s.left_s() > 0:
                self.cur = s
        except (OSError, ValueError, KeyError, TypeError):
            pass

    def get(self) -> Situation | None:
        if self.cur and self.cur.left_s() <= 0:
            self.set(None)
        return self.cur

    def set(self, s: Situation | None):
        self.cur = s
        try:
            if s is None:
                self.path.unlink(missing_ok=True)
            else:
                self.path.write_text(json.dumps(asdict(s), ensure_ascii=False, indent=2), encoding="utf-8")
        except OSError:
            pass

    def event(self) -> dict:
        """Pola zdarzenia „situation” dla widgetu (puste `text` = brak sytuacji)."""
        s = self.get()
        if s is None:
            return {"text": "", "until": 0.0, "since": 0.0, "actions": []}
        return {"text": s.text, "until": s.until, "since": s.since,
                "actions": [{"phrases": a.phrases, "keys": a.keys} for a in s.actions]}


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    s = parse_tag(sys.argv[1])
    print(s)
    if isinstance(s, Situation):
        for t in sys.argv[2:]:
            print(t, "→", s.match(t, "Wigner"))
