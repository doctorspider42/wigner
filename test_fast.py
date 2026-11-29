"""Szybkie komendy: co ma odpalić od razu, a co MUSI pójść do mózgu.  python test_fast.py"""
import sys

import fast

sys.stdout.reconfigure(encoding="utf-8")

YES = [
    # (zdanie, rodzaj, kluczowe argumenty)
    ("Wigner, zgaś światło.", "hue", {"target": "wszystkie", "command": "wyłącz"}),
    ("Wigner zgaś proszę światło.", "hue", {"command": "wyłącz"}),
    ("Wiktor zgać proszę światło.", "hue", {"command": "wyłącz"}),          # prawdziwy log: przekręcone imię i „zgać”
    ("Wignar zgaś wszystkie światła proszę.", "hue", {"command": "wyłącz"}),  # prawdziwy log
    ("Wigner, włącz światła z powrotem.", None, None),                       # „z powrotem” → mózg (zostaje słowo)
    ("Zapal światło w salonie.", "hue", {"target": "salon", "command": "włącz"}),
    ("Zgaś lampę w sypialni", "hue", {"target": "sypialnia", "command": "wyłącz"}),
    ("Wigner, przyciemnij światło.", "hue", {"command": "jasność 30"}),
    ("Rozjaśnij w kuchni.", "hue", {"target": "kuchnia", "command": "jasność 100"}),
    ("Pauza.", "media", {"action": "play_pause"}),
    ("Wigner, zrób pauzę.", "media", {"action": "play_pause"}),
    ("Następny utwór.", "media", {"action": "next"}),
    ("Wigner, następna piosenka.", "media", {"action": "next"}),
    ("Głośniej.", "volume", {"change": 10}),
    ("Wigner, ciszej.", "volume", {"change": -10}),
    ("Wycisz.", "volume", {"mute": True}),
    ("Ustaw głośność na 30 procent.", "volume", {"set": 30}),
    ("Nastaw minutnik na pięć minut.", "timer", {"secs": 300}),
    ("Wigner, minutnik na 10 minut.", "timer", {"secs": 600}),
    ("Ustaw timer na dwadzieścia pięć minut.", "timer", {"secs": 1500}),
    ("Minutnik na pół godziny.", "timer", {"secs": 1800}),
    ("Minutnik na minutę.", "timer", {"secs": 60}),
]

NO = [
    "Nie gaś światła.",
    "Zgaś światło, jak wyjdziesz.",
    "Kurde, ale tu ciemno, zapal światło jakoś.",
    "Wigner, włącz muzykę.",                         # włącz bez „światła” → mózg wybierze, co puścić
    "Wigner, zgaś światło i powiedz, jaka jutro pogoda.",
    "Czy zgasiłeś światło w kuchni?",
    "Ile prądu żre to światło?",
    "Zgadzisz mi się wiatrmo?",                      # bełkot → mózg (on to rozszyfruje)
    "Ok, włącz z powrotem.",
    "Zapal na czerwono w salonie.",                  # kolor → mózg
    "Następnym razem zgaś światło.",
    "Minutnik.",
    "Ile zostało na minutniku?",
    "Głośniej mów, bo nie słyszę.",
    "Pauza na kawę?",
    "Włącz światło w garażu.",                       # nie znamy garażu → mózg
]

bad = 0
for text, kind, args in YES:
    r = fast.match(text)
    if kind is None:
        ok = r is None
    else:
        ok = r is not None and r.kind == kind and all(r.args.get(k) == v for k, v in args.items())
    bad += not ok
    print(f"{'✅' if ok else '❌'} {text:<48} → {r.what + ' · „' + r.say + '”' if r else 'mózg'}")
for text in NO:
    r = fast.match(text)
    ok = r is None
    bad += not ok
    print(f"{'✅' if ok else '❌'} {text:<48} → {r.what if r else 'mózg'}")
print(f"\n{len(YES) + len(NO) - bad}/{len(YES) + len(NO)}")
sys.exit(1 if bad else 0)
