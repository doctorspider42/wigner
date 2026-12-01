"""Sytuacja: parsowanie tagu, bezpieczne klawisze, co odpala szybką akcję, a co idzie do bramki.
    python test_situation.py"""
import json
import sys
import tempfile
import time
from pathlib import Path

import situation

sys.stdout.reconfigure(encoding="utf-8")

TAG = ("[SYTUACJA 45 | prowadzi prezentację w PowerPoincie; do asystenta mówi tylko polecenia slajdów | "
       "dalej, następny slajd, następny = right; wstecz, poprzedni slajd = left; czarny ekran = b; "
       "zamknij = alt+f4; zapisz = ctrl+s; start = shift+f5]")

YES = [
    ("dalej", "right"), ("Dalej.", "right"), ("Wigner, następny slajd.", "right"), ("Wiktor dalej", "right"),
    ("Następny slajd, proszę.", "right"), ("dale", "right"), ("Teraz dalej.", "right"),
    ("Wstecz.", "left"), ("Poprzedni slajd.", "left"), ("Czarny ekran.", "b"), ("Start.", "shift+f5"),
    # prawdziwe z prezentacji: polecenie na końcu gadki do sali (wcześniej 4–16 s przez mózg i operatora)
    ("Też na następnych slajdach będzie to wytłuszczone, ale tam przejdziemy za chwilę. Dobrze, komputer, następny slajd proszę.", "right"),
    ("No i tutaj proszę proszę, sraty pierdaty, przypały są jak widać gęste, ale następny slajd.", "right"),
    ("Oj, dwa się przełączyły, poprzedni slajd.", "left"),
    ("Dobra, wstecz", "left"),
    ("Pozostawię, pozostawię jakby do przyglądnięcia się, a ja poproszę następny slajd...", "right"),
    ("No i tutaj będzie demo. Sraty pierdaty. A ja poproszę następny.", "right"),
    ("Tyle, następny.", "right"),
]
NO = [
    "Na następnym slajdzie zobaczymy wyniki.",   # zapowiedź do sali — dodatkowe słowa
    "Nie dalej.",                                # przeczenie
    "Czy dalej?",                                # pytanie
    "Idziemy dalej z tematem.",
    "Zamknij.",                                  # alt+f4 odrzucone przy parsowaniu
    "Zapisz.",                                   # ctrl+litera odrzucone
    "Dziękuję.",
    "Pokażę wam wykres, a potem i tak dalej.",   # „i tak dalej” to nie polecenie
    "Tu jest tabela. Na następnym slajdzie wykres.",
    "Pytanie z sali: co dalej?",
    "Tego nie zrobimy, następny slajd nie.",
    "No i tutaj mamy slajd, w którym będziemy mówić co to jest fentanyl.",
    "A tak to już wiecie, następny raz pokażę wam więcej.",
    "Tak to wygląda.",
]

fails = 0


def check(ok: bool, what: str):
    global fails
    fails += not ok
    print(("✅ " if ok else "❌ ") + what)


s = situation.parse_tag(TAG, now=1000.0)
check(isinstance(s, situation.Situation), "tag się parsuje")
check(abs(s.until - (1000 + 45 * 60)) < 1e-6, "45 minut ważności")
check([a.keys for a in s.actions] == ["right", "left", "b", "shift+f5"], f"tylko bezpieczne klawisze: {[a.keys for a in s.actions]}")
for text, keys in YES:
    a = s.match(text, "Wigner")
    check(a is not None and a.keys == keys, f"{text!r} → {a.keys if a else None} (chcę {keys})")
for text in NO:
    a = s.match(text, "Wigner")
    check(a is None, f"{text!r} → {a.keys if a else None} (chcę nic)")

check(situation.parse_tag("[SYTUACJA koniec]") is None, "koniec czyści")
check(isinstance(situation.parse_tag("[SYTUACJA 30 | ]"), str), "bez opisu = błąd")
only = situation.parse_tag("[SYTUACJA ogląda film na kanapie, steruje głosem]")
check(isinstance(only, situation.Situation) and not only.actions and only.left_s() > 59 * 60,
      "sam opis: domyślne 60 min, bez akcji")
long = situation.parse_tag("[SYTUACJA 99999 | maraton]", now=0.0)
check(long.until == situation.MAX_MINUTES * 60, "limit długości")
for k, want in [("right right", "right right"), ("win+d", None), ("alt+tab", None), ("delete", None),
                ("ctrl+right", "ctrl+right"), ("1 enter", "1 enter"), ("right " * 5, None)]:
    check(situation.safe_keys(k) == want, f"safe_keys({k.strip()!r}) = {situation.safe_keys(k)}")

# edycja z UI
u = situation.from_ui("prezentacja", 30, [{"phrases": ["dalej", " "], "keys": "Right"}, {"phrases": ["wstecz"], "keys": "left"}], now=0.0)
check(u.until == 1800 and [a.keys for a in u.actions] == ["right", "left"] and u.actions[0].phrases == ["dalej"],
      "from_ui: czas, klawisze, puste frazy wycięte")
for bad, why in [(("", 30, []), "pusty opis"), (("x", 0, []), "zero minut"),
                 (("x", 30, [{"phrases": ["zamknij"], "keys": "alt+f4"}]), "alt+f4"),
                 (("x", 30, [{"phrases": [" "], "keys": "right"}]), "pusta fraza")]:
    try:
        situation.from_ui(*bad)
        check(False, f"from_ui odrzuca: {why}")
    except ValueError as e:
        check(True, f"from_ui odrzuca: {why} ({e})")

# typy akcji
for spec, want in [("muzyka:pauza", "muzyka:pauza"), ("Muzyka: wznów", "muzyka:pauza"), ("muzyka:dalej", "muzyka:następny"),
                   ("głośność:-10", "głośność:-10"), ("glosnosc: +5 %", "głośność:+5"), ("głośność:wycisz", "głośność:wycisz"),
                   ("głośność:40", "głośność:40"), ("głośność:+80", None), ("głośność:120", None),
                   ("światło:przyciemnij", "światło:przyciemnij"), ("Światło: zgaś @ salon", "światło:zgaś@salon"),
                   ("światło:jasność 30", "światło:jasność 30"), ("światło:podpal", None), ("światło:zgaś@salon; rm -rf", None),
                   ("klawisz:right", "right"), ("right", "right"), ("skrypt:demo.ps1", None), ("otwórz:https://x", None),
                   ("muzyka:usuń", None)]:
    check(situation.safe_action(spec) == want, f"safe_action({spec!r}) = {situation.safe_action(spec)!r}")
film = situation.parse_tag("[SYTUACJA 120 | ogląda film | pauza, stop = muzyka:pauza; ciszej = głośność:-10; ciemno = światło:przyciemnij; dalej = right; skasuj = skrypt:x]")
check([a.keys for a in film.actions] == ["muzyka:pauza", "głośność:-10", "światło:przyciemnij", "right"], f"tag z typami, skrypt odrzucony: {[a.keys for a in film.actions]}")
check(situation.split_action("głośność:-10") == ("głośność", "-10") and situation.split_action("ctrl+plus") == ("klawisz", "ctrl+plus"), "split_action")

# zapis i wygaśnięcie
with tempfile.TemporaryDirectory() as d:
    p = Path(d) / "situation.json"
    st = situation.Store(p)
    st.set(situation.parse_tag(TAG))
    check(situation.Store(p).get() is not None, "przeżywa restart")
    raw = json.loads(p.read_text(encoding="utf-8"))
    raw["until"] = time.time() - 1
    p.write_text(json.dumps(raw), encoding="utf-8")
    st2 = situation.Store(p)
    check(st2.get() is None and st2.event()["text"] == "", "po czasie znika")

print(f"\n{'OK' if not fails else 'BŁĘDY: ' + str(fails)}")
sys.exit(1 if fails else 0)
