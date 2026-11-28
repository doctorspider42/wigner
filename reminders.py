"""Przypomnienia, które przeżywają restart: data/reminders.json.

Pisze do nich narzędzie mózgu (pc_tools: `reminder`) i tag [MINUTNIK …]; czyta i odpala harmonogram
w asystencie (mówi o czasie, chmura pulsuje). Zapis atomowy (plik tymczasowy + replace), bo piszą
dwa procesy.
"""
from __future__ import annotations

import json
import os
import time
import uuid
from datetime import datetime, timedelta
from pathlib import Path

FILE = Path(__file__).parent / "data" / "reminders.json"
REPEATS = ("none", "daily", "weekdays", "weekly")


def load() -> list[dict]:
    try:
        return json.loads(FILE.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return []


def save(items: list[dict]):
    FILE.parent.mkdir(parents=True, exist_ok=True)
    tmp = FILE.with_suffix(f".{os.getpid()}.tmp")
    tmp.write_text(json.dumps(sorted(items, key=lambda r: r["due"]), ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, FILE)


def parse_when(at: str | None = None, in_minutes: float | None = None, in_seconds: float | None = None) -> float:
    """Kiedy: za N minut/sekund albo o konkretnej porze ('2026-11-28 09:00', '09:00' = najbliższe takie)."""
    now = time.time()
    if in_seconds is not None:
        return now + float(in_seconds)
    if in_minutes is not None:
        return now + float(in_minutes) * 60
    if not at:
        raise ValueError("podaj 'at' (np. '2026-11-29 09:00' albo '09:00') albo 'in_minutes'")
    at = at.strip().replace("T", " ")
    for fmt in ("%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S", "%d.%m.%Y %H:%M"):
        try:
            return datetime.strptime(at, fmt).timestamp()
        except ValueError:
            pass
    for fmt in ("%H:%M", "%H:%M:%S"):
        try:
            t = datetime.strptime(at, fmt)
            d = datetime.now().replace(hour=t.hour, minute=t.minute, second=t.second, microsecond=0)
            if d.timestamp() <= now:
                d += timedelta(days=1)
            return d.timestamp()
        except ValueError:
            pass
    raise ValueError(f"nie rozumiem terminu „{at}” (format: RRRR-MM-DD GG:MM albo GG:MM)")


def next_due(r: dict) -> float | None:
    """Następny termin dla powtarzanych; None = jednorazowe."""
    d = datetime.fromtimestamp(r["due"])
    if r.get("repeat") == "daily":
        d += timedelta(days=1)
    elif r.get("repeat") == "weekly":
        d += timedelta(days=7)
    elif r.get("repeat") == "weekdays":
        d += timedelta(days=1)
        while d.weekday() >= 5:
            d += timedelta(days=1)
    else:
        return None
    while d.timestamp() <= time.time():   # komputer był wyłączony kilka dni — dogoń teraźniejszość
        d += timedelta(days=1 if r.get("repeat") != "weekly" else 7)
    return d.timestamp()


def add(text: str, due: float, repeat: str = "none", kind: str = "przypomnienie") -> dict:
    if repeat not in REPEATS:
        raise ValueError(f"repeat: {', '.join(REPEATS)}")
    r = {"id": uuid.uuid4().hex[:8], "text": text.strip(), "due": round(due, 1), "repeat": repeat,
         "kind": kind, "created": round(time.time(), 1)}
    items = load()
    items.append(r)
    save(items)
    return r


def remove(query: str) -> list[dict]:
    """Usuń po id albo fragmencie tekstu. Zwraca usunięte."""
    q = query.strip().lower()
    items = load()
    gone = [r for r in items if r["id"] == q or q in r["text"].lower()]
    save([r for r in items if r not in gone])
    return gone


def describe(r: dict) -> str:
    d = datetime.fromtimestamp(r["due"])
    when = d.strftime("%H:%M") if d.date() == datetime.now().date() else d.strftime("%d.%m %H:%M")
    rep = {"daily": ", codziennie", "weekdays": ", w dni robocze", "weekly": ", co tydzień"}.get(r.get("repeat"), "")
    return f"{when}{rep}: {r['text']}"
