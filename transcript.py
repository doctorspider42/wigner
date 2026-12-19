"""Bufor transkrypcji: SQLite, trzyma ostatnie N minut, starsze wylatują."""
from __future__ import annotations

import sqlite3
import threading
import time
from datetime import datetime
from pathlib import Path

from gate import Line

RETENTION_MIN = 365 * 24 * 60


def _plain_label(who: str) -> str:
    return "człowiek"


class Transcript:
    SOUND = "otoczenie"
    TYPED = "klawiatura"   # napisane w czacie widgetu (nie mówione)
    # Etykieta ludzkiej wypowiedzi w tekście dla mózgu. Z rozpoznawaniem mówców (speakers.py)
    # podmieniana na „Józef (głos 2)” / „głos 3”.
    human_label = staticmethod(_plain_label)

    def __init__(self, path: str | Path = "data/transcript.db", retention_min: int = RETENTION_MIN):
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        self.db = sqlite3.connect(str(path), check_same_thread=False)
        self.db.execute("CREATE TABLE IF NOT EXISTS lines (t REAL, who TEXT, text TEXT)")
        self.db.execute("CREATE INDEX IF NOT EXISTS lines_time ON lines(t)")
        cols = {row[1] for row in self.db.execute("PRAGMA table_info(lines)")}
        if "caption" not in cols:
            self.db.execute("ALTER TABLE lines ADD COLUMN caption TEXT")
        if "to_me" not in cols:   # 1 = wypowiedź była do asystenta (bramka / imię / czat)
            self.db.execute("ALTER TABLE lines ADD COLUMN to_me INTEGER DEFAULT 0")
        if self.db.execute("PRAGMA user_version").fetchone()[0] < 2:
            # Jednorazowo (linie sprzed znacznika i te, które bramka przepuściła, a mózg przemilczał):
            # do asystenta była wypowiedź, po której najbliższą linią (w ciągu 30 s) jest jego odpowiedź.
            self.db.execute("""UPDATE lines SET to_me = CASE
                WHEN who = ? THEN 1
                WHEN who IN ('asystent', ?) THEN 0
                WHEN (SELECT n.who FROM lines n WHERE n.t > lines.t AND n.who != ? ORDER BY n.t LIMIT 1) = 'asystent'
                     AND (SELECT MIN(n.t) FROM lines n WHERE n.t > lines.t AND n.who = 'asystent') - lines.t <= 30 THEN 1
                ELSE 0 END""", (self.TYPED, self.SOUND, self.SOUND))
            self.db.execute("PRAGMA user_version = 2")
            self.db.commit()
        # Czat w widgecie: każda nowa linia i każde oznaczenie „do mnie” idzie też na szynę zdarzeń.
        self.on_add = None    # (Line, caption, to_me) -> None
        self.on_mark = None   # (t) -> None
        self.retention = retention_min * 60
        self.lock = threading.RLock()
        with self.db:
            self.db.execute("DELETE FROM lines WHERE t < ?", (time.time() - self.retention,))

    def add(self, text: str, who: str = "mikrofon", t: float | None = None, caption: str | None = None,
            to_me: bool = False) -> Line:
        line = Line(t=t or time.time(), text=text, who=who)
        with self.lock:
            self.db.execute("INSERT INTO lines (t,who,text,caption,to_me) VALUES (?,?,?,?,?)",
                            (line.t, line.who, line.text, caption, int(to_me)))
            self.db.execute("DELETE FROM lines WHERE t < ?", (time.time() - self.retention,))
            self.db.commit()
        if self.on_add is not None:
            self.on_add(line, caption, to_me)
        return line

    def mark_to_me(self, t: float):
        """Bramka / imię uznały wypowiedź (dodaną wcześniej) za skierowaną do asystenta."""
        with self.lock:
            self.db.execute("UPDATE lines SET to_me = 1 WHERE t = ?", (t,))
            self.db.commit()
        if self.on_mark is not None:
            self.on_mark(t)

    def history(self, before: float | None = None, limit: int = 150, everything: bool = False
                ) -> tuple[list[tuple[float, str, str, bool]], bool]:
        """Strona historii dla czatu w widgecie: najnowsze `limit` linii starszych niż `before`
        (rosnąco po czasie) i czy jest coś jeszcze starszego. (t, who, tekst z podpisem, do_mnie).
        Bez `everything` tylko rozmowa z asystentem: do niego, napisane w czacie i jego odpowiedzi."""
        only = "" if everything else " AND (COALESCE(to_me, 0) = 1 OR who IN ('asystent', ?))"
        args: list = [time.time() - self.retention, before if before is not None else 1e18]
        if not everything:
            args.append(self.TYPED)
        with self.lock:
            rows = self.db.execute("SELECT t, who, COALESCE(caption, text), COALESCE(to_me, 0) FROM lines "
                                   f"WHERE t >= ? AND t < ?{only} ORDER BY t DESC LIMIT ?",
                                   (*args, limit + 1)).fetchall()
        more = len(rows) > limit
        return [(t, w, x, bool(m)) for t, w, x, m in reversed(rows[:limit])], more

    def since(self, seconds: float, *, speech_only: bool = False, after: float | None = None,
              through: float | None = None) -> list[Line]:
        column = "text" if speech_only else "COALESCE(caption, text)"
        query = f"SELECT t, who, {column} FROM lines WHERE t >= ?"
        args: list[float | str] = [time.time() - min(seconds, self.retention)]
        if after is not None:
            query += " AND t > ?"
            args.append(after)
        if through is not None:
            query += " AND t <= ?"
            args.append(through)
        if speech_only:
            query += " AND who != ?"
            args.append(self.SOUND)
        with self.lock:
            rows = self.db.execute(query + " ORDER BY t", args).fetchall()
        return [Line(t=t, who=w, text=x) for t, w, x in rows]

    @staticmethod
    def fmt(lines: list[Line]) -> str:
        labels = {Transcript.SOUND: "OTOCZENIE", "asystent": "ASYSTENT", Transcript.TYPED: "CZŁOWIEK (napisał w czacie)"}
        formatted = []
        for line in lines:
            label = labels.get(line.who) or Transcript.human_label(line.who)
            formatted.append(f"[{datetime.fromtimestamp(line.t):%Y-%m-%d %H:%M:%S}] {label}: {line.text}")
        return "\n".join(formatted)

    def recent_messages(self, limit: int, *, through: float | None = None) -> list[Line]:
        """Ostatnie wiadomości i maksymalnie pięć towarzyszących im odgłosów."""
        if limit <= 0:
            return []
        messages = []
        sounds = 0
        with self.lock:
            rows = self.db.execute(
                "SELECT t, who, COALESCE(caption, text) FROM lines WHERE t >= ? AND t <= ? "
                "ORDER BY t DESC, rowid DESC",
                (time.time() - self.retention, through if through is not None else float("inf")))
            for t, who, text in rows:
                if who == self.SOUND:
                    if sounds >= 5:
                        continue
                    sounds += 1
                messages.append(Line(t=t, who=who, text=text))
                if len(messages) - sounds == limit:
                    break
        messages.reverse()
        return messages

    def dump(self, path: str | Path, *, seconds: float = 24 * 3600) -> Path:
        """Podręczna kopia dla narzędzia Read. Archiwum pozostaje w SQLite."""
        p = Path(path)
        with self.lock:
            p.write_text(self.fmt(self.since(seconds)) or "(pusto)", encoding="utf-8")
        return p

    def forget_since(self, cutoff: float, export: Path) -> int:
        with self.lock:
            # Usuń kopię przed zmianą bazy. Następny prompt zbuduje ją na nowo.
            export.unlink(missing_ok=True)
            self.db.execute("PRAGMA secure_delete=ON")
            deleted = self.db.execute("DELETE FROM lines WHERE t >= ?", (cutoff,)).rowcount
            self.db.commit()
            return deleted
