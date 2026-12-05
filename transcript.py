"""Bufor transkrypcji: SQLite, trzyma ostatnie N minut, starsze wylatują."""
from __future__ import annotations

import sqlite3
import threading
import time
from datetime import datetime
from pathlib import Path

from gate import Line

RETENTION_MIN = 45


def _plain_label(who: str) -> str:
    return "człowiek"


class Transcript:
    # Etykieta ludzkiej wypowiedzi w tekście dla mózgu. Z rozpoznawaniem mówców (speakers.py)
    # podmieniana na „Józef (głos 2)” / „głos 3”.
    human_label = staticmethod(_plain_label)

    def __init__(self, path: str | Path = "data/transcript.db", retention_min: int = RETENTION_MIN):
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        self.db = sqlite3.connect(str(path), check_same_thread=False)
        self.db.execute("CREATE TABLE IF NOT EXISTS lines (t REAL, who TEXT, text TEXT)")
        self.retention = retention_min * 60
        self.lock = threading.Lock()

    def add(self, text: str, who: str = "mikrofon", t: float | None = None) -> Line:
        line = Line(t=t or time.time(), text=text, who=who)
        with self.lock:
            self.db.execute("INSERT INTO lines VALUES (?,?,?)", (line.t, line.who, line.text))
            self.db.execute("DELETE FROM lines WHERE t < ?", (time.time() - self.retention,))
            self.db.commit()
        return line

    def since(self, seconds: float) -> list[Line]:
        with self.lock:
            rows = self.db.execute("SELECT t, who, text FROM lines WHERE t >= ? ORDER BY t",
                                   (time.time() - seconds,)).fetchall()
        return [Line(t=t, who=w, text=x) for t, w, x in rows]

    @staticmethod
    def fmt(lines: list[Line]) -> str:
        return "\n".join(
            f"[{datetime.fromtimestamp(l.t).strftime('%H:%M:%S')}] "
            f"{'ASYSTENT' if l.who == 'asystent' else Transcript.human_label(l.who)}: {l.text}" for l in lines)

    def dump(self, path: str | Path) -> Path:
        p = Path(path)
        p.write_text(self.fmt(self.since(self.retention)) or "(pusto)", encoding="utf-8")
        return p
