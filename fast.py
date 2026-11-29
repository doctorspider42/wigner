"""Szybkie komendy: proste polecenia wykonywane od razu, bez czekania na mózg.

„Zgaś światło” przez Claude'a to ~3-4 s (pierwsze słowo + tag + Hue), lokalnie ~1 s: akcja leci
od razu, a asystent w tym samym czasie mówi „Już gaszę.”. Opcja (domyślnie wyłączona) — i ostrożna:

- dotyczy tylko zdań, które i tak poszłyby do mózgu (po imieniu / przez bramkę / w rozmowie),
- całe zdanie musi być samą komendą: poza imieniem i wypełniaczami („proszę”, „teraz”) nie może
  zostać ani jedno słowo, inaczej decyduje mózg („zgaś światło jak wyjdziesz” → mózg),
- „nie” w zdaniu = nic nie robimy („nie gaś światła”).

Obsługuje: światła Hue (włącz / wyłącz / przyciemnij / rozjaśnij, cały dom albo pokój), muzykę
(pauza, wznów, następny, poprzedni), głośność (głośniej / ciszej / wycisz / na N procent) i minutnik.

    python fast.py "Wigner, zgaś światło w salonie"     # co by zrobił (bez wykonywania)
"""
from __future__ import annotations

import difflib
import random
import re
import sys
import unicodedata
from dataclasses import dataclass, field


@dataclass
class Fast:
    kind: str                 # "hue" | "media" | "volume" | "timer"
    args: dict = field(default_factory=dict)
    say: str = ""
    what: str = ""            # opis do logu / trybu debug


def norm_words(text: str) -> list[str]:
    t = unicodedata.normalize("NFKD", text.lower().replace("ł", "l"))
    t = "".join(c for c in t if not unicodedata.combining(c))
    return re.findall(r"[a-z0-9]+", t)


def _like(w: str, options, cutoff: float = 0.75) -> bool:
    """Słowo jak któreś z listy (Whisper przekręca: „zgać” = „zgaś”). Początek musi się zgadzać,
    a różnica długości być mała — „zgasiłeś” to już nie „zgasisz”."""
    if w in options:
        return True
    if len(w) < 4:
        return False
    return any(o[:2] == w[:2] and abs(len(o) - len(w)) <= 1 and difflib.SequenceMatcher(None, w, o).ratio() >= cutoff
               for o in options)


# słowa, które mogą stać obok komendy i niczego nie zmieniają
FILLERS = {"prosze", "prosilbym", "prosilabym", "hej", "ej", "ok", "okej", "dobra", "no", "to", "a", "teraz", "juz",
           "mi", "nam", "tu", "tutaj", "moze", "mozesz", "mozna", "wszystkie", "wszystko", "cale", "caly",
           "calym", "wszedzie", "w", "we", "na", "z", "ze", "domu", "dom", "mieszkaniu", "mieszkanie", "sie", "jeszcze",
           "szybko", "jakbys", "mogl", "mogla", "badz", "laskaw", "sobie", "tam", "ten", "ta", "te"}

# ------------------------------------------------------------------------------------------ światła
LIGHT_OFF = ["zgas", "zgasisz", "zgascie", "wylacz", "wylaczysz", "wygas", "wylaczcie"]
LIGHT_ON = ["zapal", "zapalisz", "wlacz", "wlaczysz", "zaswiec", "zaswiecisz", "zapalcie"]
LIGHT_DIM = ["przyciemnij", "sciemnij", "przygas", "przyciemnisz"]
LIGHT_BRIGHT = ["rozjasnij", "rozjasnisz", "pojasnij"]
LIGHT_OBJ = ["swiatlo", "swiatla", "swiatel", "lampe", "lampy", "lampke", "lampki", "lampa", "oswietlenie"]
# pokój: słowo (też w miejscowniku) -> (nazwa dla hue.resolve, jak to powiedzieć)
ROOMS = {
    "salon": ("salon", "w salonie"), "salonie": ("salon", "w salonie"),
    "sypialnia": ("sypialnia", "w sypialni"), "sypialni": ("sypialnia", "w sypialni"),
    "korytarz": ("korytarz", "na korytarzu"), "korytarzu": ("korytarz", "na korytarzu"),
    "przedpokoj": ("przedpokoj", "w przedpokoju"), "przedpokoju": ("przedpokoj", "w przedpokoju"),
    "kuchnia": ("kuchnia", "w kuchni"), "kuchni": ("kuchnia", "w kuchni"),
    "lazienka": ("lazienka", "w łazience"), "lazience": ("lazienka", "w łazience"),
    "biuro": ("biuro", "w biurze"), "biurze": ("biuro", "w biurze"),
    "gabinet": ("gabinet", "w gabinecie"), "gabinecie": ("gabinet", "w gabinecie"),
}


def _lights(words: list[str]) -> Fast | None:
    verb = None
    for w in words:
        if _like(w, LIGHT_OFF):
            verb = "off"
        elif _like(w, LIGHT_ON):
            verb = "on"
        elif _like(w, LIGHT_DIM):
            verb = "dim"
        elif _like(w, LIGHT_BRIGHT):
            verb = "bright"
        else:
            continue
        break
    if verb is None:
        return None
    has_obj = any(_like(w, LIGHT_OBJ) for w in words)
    # „włącz” bez „światła” to może być muzyka, telewizor… — to już mózg
    if not has_obj and verb in ("on", "off"):
        return None
    room = next((ROOMS[w] for w in words if w in ROOMS), None)
    rest = [w for w in words if not (_like(w, LIGHT_OFF + LIGHT_ON + LIGHT_DIM + LIGHT_BRIGHT) or _like(w, LIGHT_OBJ)
                                     or w in ROOMS or w in FILLERS)]
    if rest:
        return None
    target, where = room if room else ("wszystkie", "")
    command = {"off": "wyłącz", "on": "włącz", "dim": "jasność 30", "bright": "jasność 100"}[verb]
    say = {
        "off": ["Już gaszę.", "Gaszę.", "Robi się, gaszę."],
        "on": ["Już zapalam.", "Zapalam.", "Robi się, zapalam."],
        "dim": ["Przyciemniam."],
        "bright": ["Rozjaśniam."],
    }[verb]
    text = random.choice(say)
    if where:
        text = text.rstrip(".") + f" {where}."
    return Fast("hue", {"target": target, "command": command}, text, f"światło {target}: {command}")


# ------------------------------------------------------------------------------------------ muzyka i głośność
MEDIA = [
    (("pauza",), "play_pause", "Pauza."),
    (("zapauzuj",), "play_pause", "Pauza."),
    (("pauzuj",), "play_pause", "Pauza."),
    (("zrob", "pauze"), "play_pause", "Pauza."),
    (("wstrzymaj",), "play_pause", "Wstrzymuję."),
    (("zatrzymaj", "muzyke"), "play_pause", "Zatrzymuję."),
    (("wznow",), "play_pause", "Lecimy dalej."),
    (("graj", "dalej"), "play_pause", "Lecimy dalej."),
    (("pusc", "dalej"), "play_pause", "Lecimy dalej."),
    (("nastepny", "utwor"), "next", "Następny."),
    (("nastepna", "piosenka"), "next", "Następna."),
    (("nastepny", "kawalek"), "next", "Następny."),
    (("nastepna",), "next", "Następna."),
    (("nastepny",), "next", "Następny."),
    (("przewin",), "next", "Następny."),
    (("poprzedni", "utwor"), "previous", "Poprzedni."),
    (("poprzednia", "piosenka"), "previous", "Poprzednia."),
    (("poprzedni",), "previous", "Poprzedni."),
    (("poprzednia",), "previous", "Poprzednia."),
]
MEDIA_EXTRA = {"utwor", "piosenka", "piosenke", "kawalek", "muzyke", "muzyka", "muzyki", "dalej", "to"}


def _media(words: list[str]) -> Fast | None:
    ws = set(words)
    for keys, action, say in MEDIA:
        if all(_like(k, [w for w in words], 0.85) if len(k) >= 4 else k in ws for k in keys):
            rest = [w for w in words if not (any(_like(w, [k], 0.85) for k in keys) or w in FILLERS or w in MEDIA_EXTRA)]
            if not rest:
                return Fast("media", {"action": action}, say, f"muzyka: {action}")
    return None


def _volume(words: list[str]) -> Fast | None:
    extra = {"glosnosc", "glosnosci", "dzwiek", "procent", "procentach", "troche", "bardziej", "o", "dziesiec"}
    rest = [w for w in words if w not in FILLERS and w not in extra and not w.isdigit()]
    if rest == ["glosniej"] or rest == ["poglosnij"] or rest == ["podglos"]:
        return Fast("volume", {"change": 10}, "Głośniej.", "głośność +10")
    if rest in (["ciszej"], ["przycisz"], ["scisz"]):
        return Fast("volume", {"change": -10}, "Ciszej.", "głośność -10")
    if rest in (["wycisz"], ["wycisz", "komputer"], ["mute"]):
        return Fast("volume", {"mute": True}, "Wyciszam.", "wyciszenie")
    if rest in (["wlacz", "dzwiek"], ["odcisz"]) or (rest == ["wlacz"] and "dzwiek" in words):
        return Fast("volume", {"mute": False}, "Dźwięk wraca.", "bez wyciszenia")
    nums = [int(w) for w in words if w.isdigit()]
    if ("glosnosc" in words or "glosnosci" in words) and len(nums) == 1 and set(rest) <= {"ustaw", "daj", "zmien"} \
            and 0 <= nums[0] <= 100:
        return Fast("volume", {"set": nums[0]}, f"Głośność {nums[0]} procent.", f"głośność = {nums[0]}%")
    return None


# ------------------------------------------------------------------------------------------ minutnik
NUM = {"jeden": 1, "jedna": 1, "jedno": 1, "jedna": 1, "jedną": 1, "dwa": 2, "dwie": 2, "trzy": 3, "cztery": 4,
       "piec": 5, "szesc": 6, "siedem": 7, "osiem": 8, "dziewiec": 9, "dziesiec": 10, "jedenascie": 11,
       "dwanascie": 12, "trzynascie": 13, "czternascie": 14, "pietnascie": 15, "szesnascie": 16,
       "siedemnascie": 17, "osiemnascie": 18, "dziewietnascie": 19, "dwadziescia": 20, "trzydziesci": 30,
       "czterdziesci": 40, "piecdziesiat": 50, "szescdziesiat": 60, "jedna": 1}
UNIT = {"sekund": 1, "sekunde": 1, "sekundy": 1, "minut": 60, "minute": 60, "minuty": 60, "minutke": 60,
        "minutki": 60, "godzin": 3600, "godzine": 3600, "godziny": 3600}
TIMER_WORDS = {"minutnik", "timer", "minutnika", "timera", "odliczanie", "stoper"}


def _timer(words: list[str]) -> Fast | None:
    if not any(w in TIMER_WORDS for w in words):
        return None
    secs, i, used = 0, 0, set()
    while i < len(words):
        w = words[i]
        n, start = None, i
        if w.isdigit():
            n = int(w)
        elif w in NUM:
            n = NUM[w]
            if i + 1 < len(words) and words[i + 1] in NUM and NUM[words[i + 1]] < 10 <= n:   # „dwadzieścia pięć”
                n += NUM[words[i + 1]]
                used.add(i + 1)
                i += 1
        elif w == "pol" and i + 1 < len(words) and words[i + 1] in UNIT:                      # „pół godziny”
            secs += UNIT[words[i + 1]] // 2
            used |= {i, i + 1}
            i += 2
            continue
        if n is not None and i + 1 < len(words) and words[i + 1] in UNIT:
            secs += n * UNIT[words[i + 1]]
            used |= {start, i, i + 1}
            i += 2
            continue
        if w in UNIT and w in ("minute", "godzine", "minutke", "sekunde"):                    # „na minutę”
            secs += UNIT[w]
            used.add(i)
        i += 1
    if not 0 < secs <= 24 * 3600:
        return None
    rest = [w for j, w in enumerate(words) if j not in used and w not in FILLERS and w not in TIMER_WORDS
            and w not in {"nastaw", "ustaw", "wlacz", "odpal", "daj", "zrob", "nastawisz", "ustawisz"}]
    if rest:
        return None
    h, r = divmod(secs, 3600)
    m, s = divmod(r, 60)
    parts = [f"{h} godz." if h else "", f"{m} min" if m else "", f"{s} s" if s else ""]
    label = " ".join(p for p in parts if p)
    return Fast("timer", {"secs": secs, "what": "minutnik"}, "Nastawione.", f"minutnik {label}")


# ------------------------------------------------------------------------------------------ wejście
def match(text: str, name: str = "Wigner") -> Fast | None:
    """Zdanie → szybka komenda albo None (wtedy decyduje mózg)."""
    words = norm_words(text)
    # „nie gaś”, „czy zgasiłeś…?” — przeczenie albo pytanie to nie polecenie
    if not words or "nie" in words or "czy" in words:
        return None
    # imię (też przekręcone) na początku zdania i tak już nas tu przyprowadziło
    # (pierwsze słowo luźniej: Whisper robi z „Wigner” nawet „Wiktor”)
    nm = norm_words(name)[:1]
    if nm:
        words = [w for j, w in enumerate(words) if not (j < 2 and len(w) >= 4
                 and difflib.SequenceMatcher(None, w, nm[0]).ratio() >= (0.5 if j == 0 else 0.66))]
    if not words:
        return None
    for f in (_lights, _timer, _media, _volume):
        if r := f(words):
            return r
    return None


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    for t in sys.argv[1:]:
        print(t, "→", match(t))
