"""Basal jako dopasowanie szybkich akcji: na zdaniach, których tekstowe frazy NIE łapią (synonimy,
parafrazy), i na gadce, która nie może niczego odpalić. Potrzebuje działającego basal-serve.

    .venv\\Scripts\\python tools\\eval_actions.py
"""
from __future__ import annotations

import statistics
import sys
from pathlib import Path

import httpx

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.stdout.reconfigure(encoding="utf-8")

import gate  # noqa: E402
import situation  # noqa: E402
from gate import Line  # noqa: E402

PRES = situation.parse_tag("[SYTUACJA 60 | prowadzi prezentację i mówi głównie do publiczności; do asystenta tylko krótkie "
                           "polecenia slajdów | dalej, następny slajd, następny = right; wstecz, poprzedni slajd, poprzedni = left; "
                           "czarny ekran = b]")
FILM = situation.parse_tag("[SYTUACJA 120 | ogląda film na kanapie; do asystenta mówi krótko | pauza, stop = muzyka:pauza; "
                           "ciszej = głośność:-10; głośniej = głośność:+10; przewiń = right]")
CTX = [(80, "człowiek", "Jak widzicie, sprzedaż w drugim kwartale wzrosła o dwanaście procent."),
       (40, "człowiek", "To głównie zasługa nowego zespołu w Gdańsku.")]

# (sytuacja, wypowiedź, oczekiwana akcja albo None)
CASES = [
    (PRES, "Poproszę następne przeźrocze.", "right"),
    (PRES, "2011, znaczy nie wiem, ale ludzie szczerze zareagowali. Poproszę następne przeźrocze.", "right"),
    (PRES, "Przełącz dalej.", "right"),
    (PRES, "Możesz przejść do kolejnego?", "right"),
    (PRES, "Cofnij jeden do tyłu.", "left"),
    (PRES, "Wróć na chwilę do poprzedniego.", "left"),
    (PRES, "Zgaś ekran na chwilę.", "b"),
    (PRES, "Na następnym slajdzie zobaczymy wyniki za trzeci kwartał.", None),
    (PRES, "Wróćmy na chwilę do tego, co mówiłem o kosztach.", None),
    (PRES, "Czy ktoś ma pytania do tej części?", None),
    (PRES, "Tutaj macie podział na regiony, najmocniej rośnie południe.", None),
    (PRES, "Kolejny punkt to koszty, o nich za chwilę.", None),
    (PRES, "W kolejnej części pokażę wam demo.", None),
    (PRES, "To było na poprzednim slajdzie, wrócimy do tego.", None),
    (PRES, "Teraz przejdźmy dalej z tematem bezpieczeństwa.", None),
    (PRES, "Dawaj dalej.", "right"),
    (PRES, "Jeszcze raz poprzedni poproszę.", "left"),
    (FILM, "Zatrzymaj na sekundę.", "muzyka:pauza"),
    (FILM, "Daj trochę ciszej.", "głośność:-10"),
    (FILM, "Podgłośnij, nic nie słychać.", "głośność:+10"),
    (FILM, "Ej, czekaj, kto to w ogóle jest ten gość?", None),
    (FILM, "Ale on jest głośny, co nie?", None),
    (FILM, "Zrób mi herbatę, jak wstaniesz.", None),
]


def main():
    c = httpx.Client(timeout=120)
    gate.judge([], Line(t=0, text="test"), client=c)
    ok, lat = 0, []
    print(f"{'ok':<3} {'chcę':>14} {'basal':>14} {'p':>5} {'p(do mnie)':>10}  wypowiedź")
    for sit, text, want in CASES:
        now = 1_000_000.0
        hist = [Line(t=now - ago, text=t, who="mikrofon") for ago, _, t in CTX] if sit is PRES else []
        descr = [f"{' / '.join(a.phrases)} → {a.keys}" for a in sit.actions]
        v = gate.judge(hist, Line(t=now, text=text), client=c, situation=sit.text, actions=descr)
        lat.append(v.latency_ms)
        got = sit.actions[v.action].keys if gate.action_fires(v) else None
        good = got == want
        ok += good
        raw = sit.actions[v.action].keys if v.action is not None else "żadna"
        print(f"{'✅' if good else '❌':<3} {str(want):>14} {raw:>14} {v.action_p:5.2f} {v.p:10.2f}  {text[:70]}")
    print(f"\n{ok}/{len(CASES)} trafnie (akcja ≥ {gate.ACTION_MIN_P}, akcja + 0,3×p ≥ {gate.ACTION_SCORE}); basal z 5 pytaniami: mediana {statistics.median(lat):.0f} ms, max {max(lat):.0f} ms")


if __name__ == "__main__":
    main()
