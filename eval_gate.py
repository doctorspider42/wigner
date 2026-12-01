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


def in_conversation(s) -> bool:
    """Tak jak w asystencie: ostatnia odpowiedź asystenta nie dalej niż FOLLOWUP_S temu."""
    return any(who == "asystent" and ago <= gate.FOLLOWUP_S for ago, who, _ in s["ctx"])


def decide(s, v, thr: float, thr_conv: float) -> bool:
    if gate.courtesy_only(s["last"]):
        return False
    return v.p >= (thr_conv if in_conversation(s) else thr)


def run(threshold: float | None = None):
    c = httpx.Client(timeout=300)
    gate.judge([], Line(t=0, text="test"), client=c)  # rozgrzewka
    rows = []
    for s in S:
        now = 1_000_000.0
        hist = [Line(t=now - ago, text=txt, who="asystent" if who == "asystent" else "mikrofon")
                for ago, who, txt in s["ctx"]]
        rows.append((s, gate.judge(hist, Line(t=now, text=s["last"]), client=c, situation=s.get("sit"))))

    thr = threshold if threshold is not None else gate.THRESHOLD
    print(f"{'ok':<3} {'lab':<3} {'tryb':<5} {'p':>5} {'dir':>5} {'ast':>5} {'odp':>5} {'tel':>5}  tekst  [notka]")
    for s, v in rows:
        g = v.signals
        ok = decide(s, v, thr, gate.FOLLOWUP_THRESHOLD) == bool(s["label"])
        mode = "grzec" if gate.courtesy_only(s["last"]) else "rozm" if in_conversation(s) else ""
        print(f"{'✅' if ok else '❌':<3} {s['label']:<3} {mode:<5} {v.p:5.2f} {g['directed']:5.2f} {g['to_assistant']:5.2f} "
              f"{g['reply_to_human']:5.2f} {g['phone']:5.2f}  {s['last'][:60]}  [{s['note']}]")

    sit = [(s, v) for s, v in rows if s.get("sit")]
    if sit:
        print()
        print("A/B sytuacji: te same sceny bez opisu sytuacji (p bez → p z)")
        for s, v in sit:
            now = 1_000_000.0
            hist = [Line(t=now - ago, text=txt, who="asystent" if who == "asystent" else "mikrofon")
                    for ago, who, txt in s["ctx"]]
            v0 = gate.judge(hist, Line(t=now, text=s["last"]), client=c)
            ok0 = decide(s, v0, thr, gate.FOLLOWUP_THRESHOLD) == bool(s["label"])
            ok = decide(s, v, thr, gate.FOLLOWUP_THRESHOLD) == bool(s["label"])
            print(f"  {s['label']}  {v0.p:5.2f} {'✅' if ok0 else '❌'} → {v.p:5.2f} {'✅' if ok else '❌'}  {s['last'][:60]}")

    n = len(rows)
    lat = [v.latency_ms for _, v in rows]
    print()
    print(f"Latencja basala (4 pytania w 1 żądaniu): mediana {statistics.median(lat):.0f} ms, max {max(lat):.0f} ms")
    print()
    print(f"bez filtra i trybu rozmowy (komórka: trafność FP/FN):")
    for name, f in COMBOS.items():
        cells = []
        for t in [0.3, 0.4, 0.5]:
            tp, tn, fp, fn = metrics(rows, f, t)
            cells.append(f"thr {t:.1f}: {(tp+tn)/n:4.0%} {fp}/{fn}")
        print(f"  {name:<16} " + "   ".join(cells))
    convs = [0.1, 0.15, 0.2, 0.25, 0.3]
    print()
    print(f"z filtrem grzeczności i progiem w rozmowie (wiersz: próg zwykły, kolumna: próg w rozmowie)")
    print("        " + "  ".join(f"rozm {c:.2f}  " for c in convs))
    for t in [0.25, 0.3, 0.35, 0.4, 0.45]:
        cells = []
        for tc in convs:
            fp = sum(decide(s, v, t, tc) and not s["label"] for s, v in rows)
            fn = sum(not decide(s, v, t, tc) and s["label"] for s, v in rows)
            cells.append(f"{(n-fp-fn)/n:4.0%} {fp}/{fn}  ")
        print(f"{t:.2f}    " + "  ".join(cells))
    print("(komórka: trafność FP/FN — FP = fałszywe budzenie, FN = olana komenda)")


if __name__ == "__main__":
    run(float(sys.argv[1]) if len(sys.argv) > 1 else None)
