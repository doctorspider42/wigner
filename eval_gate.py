"""Odpala bramkę na scenariuszach i pokazuje, jak sobie radzi."""
import statistics
import sys

import httpx

import gate
from gate import Line
from scenarios import S

sys.stdout.reconfigure(encoding="utf-8")

# różne sposoby łączenia sygnałów basala -> p(do asystenta)
COMBOS = {
    "tylko directed": lambda s: s["directed"],
    "tylko choice":   lambda s: s["to_assistant"],
    "średnia":        lambda s: (s["directed"] + s["to_assistant"]) / 2,
    "combine()":      gate.combine,
}


def metrics(rows, f, thr):
    tp = tn = fp = fn = 0
    for s, v in rows:
        hit = f(v.signals) >= thr
        if s["label"]:
            tp += hit; fn += not hit
        else:
            fp += hit; tn += not hit
    return tp, tn, fp, fn


def run(threshold: float | None = None):
    c = httpx.Client(timeout=300)
    gate.judge([], Line(t=0, text="test"), client=c)  # rozgrzewka
    rows = []
    for s in S:
        now = 1_000_000.0
        hist = [Line(t=now - ago, text=txt, who="asystent" if who == "asystent" else "mikrofon")
                for ago, who, txt in s["ctx"]]
        rows.append((s, gate.judge(hist, Line(t=now, text=s["last"]), client=c)))

    thr = threshold if threshold is not None else gate.THRESHOLD
    print(f"{'ok':<3} {'lab':<3} {'p':>5} {'dir':>5} {'ast':>5} {'odp':>5} {'tel':>5}  tekst  [notka]")
    for s, v in rows:
        g = v.signals
        ok = (v.p >= thr) == bool(s["label"])
        print(f"{'✅' if ok else '❌':<3} {s['label']:<3} {v.p:5.2f} {g['directed']:5.2f} {g['to_assistant']:5.2f} "
              f"{g['reply_to_human']:5.2f} {g['phone']:5.2f}  {s['last'][:60]}  [{s['note']}]")

    n = len(rows)
    lat = [v.latency_ms for _, v in rows]
    print(f"\nLatencja basala (4 pytania w 1 żądaniu): mediana {statistics.median(lat):.0f} ms, max {max(lat):.0f} ms")
    print(f"\n{'metoda':<16} " + "  ".join(f"thr {t:.1f}" for t in [0.3, 0.4, 0.5, 0.6, 0.7]))
    for name, f in COMBOS.items():
        cells = []
        for t in [0.3, 0.4, 0.5, 0.6, 0.7]:
            tp, tn, fp, fn = metrics(rows, f, t)
            cells.append(f"{(tp+tn)/n:4.0%} {fp}/{fn}")
        print(f"{name:<16} " + "  ".join(cells))
    print("(komórka: trafność FP/FN — FP = fałszywe budzenie, FN = olana komenda)")


if __name__ == "__main__":
    run(float(sys.argv[1]) if len(sys.argv) > 1 else None)
