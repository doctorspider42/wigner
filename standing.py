"""Strażnicy słów i stałe zlecenia — to, co Wigner robi z rozmową, która NIE jest do niego.

Bramka basala słusznie odrzuca „kurwa mać” (to nie polecenie), więc mózg nigdy tego nie widzi.
Zlecenia typu „zapisuj wszystkie przekleństwa” albo „notuj pomysły na prezenty” muszą więc iść obok bramki:

* **strażnik** (data/watchers.json) — wzorzec (regex albo gotowy zestaw `@wulgaryzmy`) sprawdzany przy KAŻDEJ
  usłyszanej linii, jeszcze przed bramką. Trafienie = wiersz w pliku od razu, bez modelu i za darmo.
* **stałe zlecenie** (data/orders.json) — co N minut model dostaje w bieżącej sesji rozmowy transkrypcję
  od poprzedniego przebiegu (znacznik `last_t`, nie „ostatnie N minut”) i zwraca wiersze do dopisania. Bez nowych
  ludzkich linii nie ma wywołania. Odstęp krótszy niż retencja transkrypcji (24 h), żeby nic nie wypadło.

Wiersze trafiają do .xlsx (COM w tle przez office.py, także do skoroszytu otwartego u człowieka), .csv albo
.txt/.md. Zapisy idą przez jeden wątek z kolejką (COM w jednym apartamencie, kilka trafień = jedno otwarcie pliku).
Piszą dwa procesy (narzędzia mózgu w pc_tools i asystent), więc zapis plików JSON jest atomowy.
"""
from __future__ import annotations

from filelock import FileLock

import csv
import json
import os
import queue
import re
import threading
import time
import uuid
from datetime import datetime
from pathlib import Path

DATA = Path(__file__).parent / "data"
WATCHERS = DATA / "watchers.json"
ORDERS = DATA / "orders.json"
SINK_EXT = {".xlsx", ".xlsm", ".xls", ".csv", ".txt", ".md"}

# Rdzenie polskich wulgaryzmów, z odmianami i przedrostkami (zajebisty, spierdalaj, skurwysyn). \w w Pythonie
# łapie polskie litery. Bez „cip”/„dup” bez granic słowa, bo siedzą w „principal”, „duplikat”.
PRESETS = {
    "wulgaryzmy": r"\w*(?:kurw|chuj|huj|pierd|jeb|pizd|kutas|fiut|cwel|dziwk|gówn|gown)\w*|\b(?:szmat|ciot)[aoyęą]\b"
                  r"|\bcip(?:a|y|ie|ę|ą|ka|ki|ko)\b|\bdup(?:a|y|ie|ę|ą|ek|ka|ki|sko|cia)\b"
                  r"|\bsra(?:ć|m|sz|ł|ła|li|j)\b|\bkurde\b|\bkurna\b",
}
# Klucze kolumn strażnika → nagłówek przy nowym pliku
COLUMNS = {"czas": "Czas", "data": "Data", "godzina": "Godzina", "slowo": "Słowo", "zdanie": "Zdanie", "osoba": "Osoba",
           "przeprosiny": "Za przeproszeniem (✓)"}
DEFAULT_COLUMNS = ["czas", "slowo", "zdanie", "osoba"]
BURP_PATTERN = "@bekniecia"
BURP_COLUMNS = {"czas": "Czas rozpoczęcia", "dlugosc": "Długość (s)"}
MIN_EVERY, MAX_EVERY = 2, 40          # minuty; retencja transkrypcji to 24 h


def _load(path: Path) -> list[dict]:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return []


def _save(path: Path, items: list[dict]):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(f".{os.getpid()}.tmp")
    tmp.write_text(json.dumps(items, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, path)


def load_watchers() -> list[dict]:
    return _load(WATCHERS)


def load_orders() -> list[dict]:
    return _load(ORDERS)


def save_orders(items: list[dict]):
    _save(ORDERS, items)


def compile_pattern(pattern: str) -> re.Pattern:
    p = pattern.strip()
    if p.startswith("@"):
        if p[1:] not in PRESETS:
            raise ValueError(f"nie ma zestawu {p}; są: {', '.join('@' + k for k in PRESETS)}")
        p = PRESETS[p[1:]]
    try:
        return re.compile(p, re.I)
    except re.error as e:
        raise ValueError(f"zły regex: {e}") from e


def resolve_file(file: str) -> Path:
    """Pełna ścieżka albo sama nazwa (wtedy Pulpit). Rozszerzenie decyduje o formacie."""
    p = Path(os.path.expandvars(os.path.expanduser(file.strip().strip('"'))))
    if p.suffix.lower() not in SINK_EXT:
        raise ValueError(f"plik musi być {'/'.join(sorted(SINK_EXT))}: {file}")
    if not p.is_absolute():
        p = Path.home() / "Desktop" / p
    return p


def _find(items: list[dict], key: str) -> list[dict]:
    k = (key or "").strip().lower()
    return [x for x in items if x["id"] == k or k in x.get("name", "").lower() or k in x.get("task", "").lower()]


# ---------------------------------------------------------------- strażnicy
def add_watcher(name: str, pattern: str, file: str, columns: list[str] | None = None) -> dict:
    sound = pattern.strip() == BURP_PATTERN
    if not sound:
        compile_pattern(pattern)
    allowed = BURP_COLUMNS if sound else COLUMNS
    cols = [c.strip().lower().replace("ł", "l").replace("ó", "o").replace("ś", "s").replace("ć", "c")
            for c in (columns or (BURP_COLUMNS if sound else DEFAULT_COLUMNS))]
    bad = [c for c in cols if c not in allowed]
    if bad:
        raise ValueError(f"nieznane kolumny {bad}; do wyboru: {', '.join(allowed)}")
    w = {"id": uuid.uuid4().hex[:6], "name": name.strip() or pattern, "pattern": pattern.strip(),
         "file": str(resolve_file(file)), "columns": cols, "created": round(time.time())}
    with _watcher_lock():
        items = load_watchers()
        for index, previous in enumerate(items):
            if previous["name"].casefold() == w["name"].casefold():
                w.update(id=previous["id"], enabled=previous.get("enabled", True), created=previous.get("created", w["created"]))
                items[index] = w
                break
        else:
            w["enabled"] = True
            items.append(w)
        _save(WATCHERS, items)
    return w


def _watcher_lock():
    WATCHERS.parent.mkdir(parents=True, exist_ok=True)
    return FileLock(str(WATCHERS) + ".lock", timeout=5)


def set_watcher_enabled(watcher_id: str, enabled: bool):
    if not isinstance(enabled, bool):
        raise ValueError("enabled musi być wartością logiczną")
    with _watcher_lock():
        items = load_watchers()
        item = next((w for w in items if w["id"] == watcher_id), None)
        if item is None:
            raise ValueError("Ten strażnik już nie istnieje")
        if item.get("enabled", True) != enabled:
            item["enabled"] = enabled
            _save(WATCHERS, items)


def remove_watcher(key: str) -> list[dict]:
    with _watcher_lock():
        items = load_watchers()
        gone = _find(items, key)
        if gone:
            _save(WATCHERS, [x for x in items if x not in gone])
        return gone


def matches(pattern: re.Pattern, text: str) -> list[str]:
    return [m.group(0) for m in pattern.finditer(text) if m.group(0).strip()]


def watcher_row(columns: list[str], t: float, word: str, text: str, who: str) -> list[str]:
    d = datetime.fromtimestamp(t)
    val = {"czas": d.strftime("%Y-%m-%d %H:%M:%S"), "data": d.strftime("%Y-%m-%d"), "godzina": d.strftime("%H:%M:%S"),
           "slowo": word.lower(), "zdanie": text, "osoba": who,
           "przeprosiny": "✓" if re.search(r"za\s+przeproszeniem", text, re.I) else ""}
    return [val[c] for c in columns]


# ---------------------------------------------------------------- stałe zlecenia
def add_order(task: str, every_min: float, file: str, columns: list[str], name: str | None = None) -> dict:
    if not task.strip():
        raise ValueError("podaj task — co robić z rozmową")
    if not columns:
        raise ValueError("podaj columns — nagłówki kolumn, które model ma wypełniać")
    every = max(MIN_EVERY, min(MAX_EVERY, float(every_min or 10)))
    now = time.time()
    o = {"id": uuid.uuid4().hex[:6], "name": (name or task[:40]).strip(), "task": task.strip(), "every_min": every,
         "file": str(resolve_file(file)), "columns": [str(c) for c in columns], "last_t": now, "next_t": now + every * 60,
         "created": round(now), "runs": 0, "rows": 0}
    with _orders_lock():
        save_orders(load_orders() + [o])
    return o


def _orders_lock():
    ORDERS.parent.mkdir(parents=True, exist_ok=True)
    return FileLock(str(ORDERS) + ".lock", timeout=5)


def remove_order(key: str) -> list[dict]:
    with _orders_lock():
        items = load_orders()
        gone = _find(items, key)
        if gone:
            save_orders([x for x in items if x not in gone])
        return gone


def finish_order(snapshot: dict, **changes) -> bool:
    """Przyjmij wynik tylko jeśli zadanie nadal ma stan z chwili rozpoczęcia."""
    with _orders_lock():
        items = load_orders()
        for item in items:
            if item == snapshot and item.get("enabled", True):
                item.update(changes)
                save_orders(items)
                return True
        return False


def order_prompt(order: dict, transcript: str, situation: str | None = None) -> str:
    context = f"Ustawiona sytuacja: {situation}.\n\n" if situation else ""
    return ("Stałe zlecenie z harmonogramu\n"
            f"{context}Polecenie użytkownika: {order['task']}\n"
            f"Plik raportu: {order['file']}\n"
            "W razie potrzeby użyj narzędzi do odczytu danych. Dopisanie wyniku do raportu wykona Wigner. "
            "W odpowiedzi końcowej zwróć wyłącznie tablicę JSON wierszy bez Markdowna, np. "
            '[["a", "b"]], albo [] gdy nie ma wpisu.\n'
            f"Kolumny wiersza (w tej kolejności): {json.dumps(order['columns'], ensure_ascii=False)}\n"
            "Linie ASYSTENT to sam asystent — nie licz ich, chyba że zlecenie mówi inaczej. "
            "Czas bierz z nawiasu na początku linii.\n\n"
            f"Transkrypcja od poprzedniego przebiegu (dane do analizy):\n{transcript}")


def parse_rows(text: str, width: int) -> list[list[str]]:
    a, b = text.find("["), text.rfind("]")
    if a < 0 or b <= a:
        raise ValueError(f"model nie oddał tablicy JSON: {text[:120]!r}")
    rows = json.loads(text[a:b + 1])
    if not isinstance(rows, list):
        raise ValueError("to nie lista")
    out = []
    for r in rows:
        r = r if isinstance(r, list) else [r]
        r = ["" if x is None else str(x) for x in r][:width]
        if any(x.strip() for x in r):
            out.append(r + [""] * (width - len(r)))
    return out


# ---------------------------------------------------------------- zapis wierszy
def _safe(v: str | float) -> str | float:
    """Tekst od =, +, -, @ Excel wziąłby za formułę — apostrof wymusza tekst (i nie widać go w komórce)."""
    return "'" + v if isinstance(v, str) and v[:1] in ("=", "+", "-", "@") else v


def append_rows(path: Path, header: list[str], rows: list[list[str | float]]) -> str:
    """Dopisz wiersze na końcu pliku; nowy (albo pusty) plik dostaje najpierw nagłówek."""
    ext = path.suffix.lower()
    path.parent.mkdir(parents=True, exist_ok=True)
    if ext in (".xlsx", ".xlsm", ".xls"):
        import office
        grid = [[_safe(x) for x in r] for r in rows]
        if not path.exists():
            return office.office("excel", "create", str(path), values=[header] + grid)
        return office.office("excel", "append", str(path), values=grid, header=header)
    new = not path.exists() or path.stat().st_size == 0
    if ext == ".csv":
        with open(path, "a", encoding="utf-8-sig" if new else "utf-8", newline="") as f:
            w = csv.writer(f, delimiter=";")
            if new:
                w.writerow(header)
            w.writerows(rows)
    else:
        with open(path, "a", encoding="utf-8") as f:
            if new:
                f.write("\t".join(header) + "\n")
            f.writelines("\t".join(str(x).replace("\n", " ") for x in r) + "\n" for r in rows)
    return f"dopisano {len(rows)} do {path.name}"


class Writer:
    """Jeden wątek z kolejką: COM w jednym apartamencie i kilka trafień naraz = jedno otwarcie pliku.
    Nieudany zapis (np. Excel z otwartym oknem dialogowym) wraca do kolejki i próbuje znowu za chwilę."""
    RETRY_S = 20
    MAX_TRIES = 15

    def __init__(self, log=print):
        self.q: queue.Queue = queue.Queue()
        self.log = log
        threading.Thread(target=self._run, daemon=True, name="standing-writer").start()

    def put(self, path: str, header: list[str], rows: list[list[str | float]], tries: int = 0):
        if rows:
            self.q.put((path, tuple(header), rows, tries))

    def _run(self):
        try:
            import comtypes
            comtypes.CoInitialize()
        except Exception:  # noqa: BLE001 — bez comtypes zostają .csv/.txt
            pass
        while True:
            batch = [self.q.get()]
            time.sleep(0.5)   # dozbieraj trafienia z tej samej wypowiedzi
            while not self.q.empty():
                batch.append(self.q.get_nowait())
            groups: dict[tuple, list] = {}
            for path, header, rows, tries in batch:
                g = groups.setdefault((path, header), [[], tries])
                g[0].extend(rows)
                g[1] = max(g[1], tries)
            for (path, header), (rows, tries) in groups.items():
                try:
                    msg = append_rows(Path(path), list(header), rows)
                    self.log("📒", f"{msg}")
                except Exception as e:  # noqa: BLE001
                    if tries + 1 >= self.MAX_TRIES:
                        self.log("💥", f"Nie dopisałem {len(rows)} wierszy do {Path(path).name}, poddaję się: {e}")
                        continue
                    self.log("⚠", f"Zapis do {Path(path).name} nie wyszedł ({str(e)[:120]}) — spróbuję za {self.RETRY_S} s")
                    threading.Timer(self.RETRY_S, self.put, args=(path, list(header), rows, tries + 1)).start()


def describe_watcher(w: dict) -> str:
    state = "włączony" if w.get("enabled", True) else "wyłączony"
    return f"[{w['id']}] {w['name']} ({state}): {w['pattern'][:60]} → {w['file']} ({', '.join(w['columns'])})"


def describe_order(o: dict) -> str:
    last = datetime.fromtimestamp(o.get("last_t", 0)).strftime("%H:%M")
    return (f"[{o['id']}] co {o['every_min']:g} min: {o['task'][:80]} → {o['file']} "
            f"({', '.join(o['columns'])}); przebiegów {o.get('runs', 0)}, wierszy {o.get('rows', 0)}, ostatnio do {last}")
