"""Strażnicy słów i stałe zlecenia bez asystenta: zestaw @wulgaryzmy na zdaniach-pułapkach i jedno stałe
zlecenie w sesji rozmowy na prawdziwym modelu, z zapisem do pliku tymczasowego.

  python tools/test_standing.py               # strażnik + zlecenie (Haiku)
  python tools/test_standing.py --engine codex
  python tools/test_standing.py --no-model    # tylko strażnik
"""
from __future__ import annotations

import argparse
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import brain  # noqa: E402
import speakers  # noqa: E402
import standing  # noqa: E402
from gate import Line  # noqa: E402
from transcript import Transcript  # noqa: E402

# (zdanie, ile wulgaryzmów)
SWEARS = [
    ("no kurwa mać, znowu się zjebało", 2),
    ("spierdalaj z tym chujowym pomysłem", 2),
    ("kurde, dupa blada", 2),
    ("to jest zajebisty duplikat", 1),
    ("principal participant, cipher, duplikat, Kurdystan", 0),
    ("szmatka do kurzu leży na kurniku", 0),
    ("huśtawka i hujnia", 1),
    ("co to za gówno, gówniany dzień", 2),
]

DIALOG = [
    ("Ania", "Słuchaj, w przyszłym tygodniu urodziny Marka, nie mam pojęcia, co mu kupić."),
    ("Paweł", "On ostatnio gadał, że chciałby nowe słuchawki do biegania."),
    ("Ania", "O, albo ten kurs gotowania sushi, pamiętasz, jak się zachwycał?"),
    ("Paweł", "Dobra, a co na obiad dzisiaj?"),
    ("Ania", "Pizza. I kup mleko, bo się skończyło."),
]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--engine", default="claude", choices=["claude", "codex"])
    ap.add_argument("--no-model", action="store_true")
    a = ap.parse_args()

    pat = standing.compile_pattern("@wulgaryzmy")
    bad = 0
    for text, want in SWEARS:
        got = standing.matches(pat, text)
        ok = len(got) == want
        bad += not ok
        print(f"{'✅' if ok else '❌'} {len(got)}/{want} {got}  ← {text}")

    out = Path(tempfile.mkdtemp(prefix="wigner-standing-"))
    rows = [standing.watcher_row(standing.DEFAULT_COLUMNS, time.time(), w, t, "test")
            for t, _ in SWEARS for w in standing.matches(pat, t)]
    print(standing.append_rows(out / "wulgaryzmy.csv", [standing.COLUMNS[c] for c in standing.DEFAULT_COLUMNS], rows))

    if not a.no_model:
        t0 = time.time() - 60
        lines = [Line(t=t0 + i * 8, text=x, who="mikrofon") for i, (_, x) in enumerate(DIALOG)]
        Transcript.human_label = staticmethod(lambda who: "człowiek")
        order = {"task": "Zapisuj pomysły na prezenty, które padną w rozmowie. Kolumny: Czas, Pomysł, Dla kogo.",
                 "file": str(out / "prezenty.csv")}
        columns = standing.order_columns(order)
        prompt = standing.order_prompt(order, Transcript.fmt(lines), columns)
        s = time.perf_counter()
        model = speakers.TAG_MODEL if a.engine == "claude" else speakers.CODEX_TAG_MODEL
        session = brain.make_session(a.engine, out, None, model=model)
        try:
            result = session.ask_stream(prompt, lambda _: None)
            if result["is_error"]:
                raise RuntimeError(f"Tura zlecenia: {result['subtype']}")
        finally:
            session.stop()
        columns, got = standing.order_output(order, result["text"], columns)
        print(f"\nzlecenie [{model}, {time.perf_counter() - s:.1f} s] → {got}")
        if got:
            print(standing.append_rows(Path(order["file"]), columns, got))
        if columns != ["Czas", "Pomysł", "Dla kogo"] or not 1 <= len(got) <= 3:
            bad += 1
            print("❌ oczekiwałem kolumn z polecenia i 2 pomysłów (słuchawki, kurs sushi)")
    print(f"\npliki: {out}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
