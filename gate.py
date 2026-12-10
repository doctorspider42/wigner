"""Bramka: czy ostatnia wypowiedź była skierowana do asystenta? Decyduje basal (lokalnie)."""
from __future__ import annotations

import re
import time
import unicodedata
from dataclasses import dataclass

import httpx

BASAL_URL = "http://127.0.0.1:8000/v1/systemone"


def unload_ollama_model(client: httpx.Client) -> bool:
    """Zwolnij model lokalnej bramki uruchomionej przez basal-serve w trybie Ollama."""
    import argparse
    import psutil

    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--mode")
    parser.add_argument("--ollama-model")
    parser.add_argument("--ollama-url", default="http://127.0.0.1:11434")
    port = httpx.URL(BASAL_URL).port
    for conn in psutil.net_connections("tcp"):
        if conn.status != psutil.CONN_LISTEN or conn.laddr.port != port or not conn.pid:
            continue
        try:
            argv = psutil.Process(conn.pid).cmdline()
        except psutil.Error:
            continue
        if not any("basal-serve" in arg.lower() for arg in argv):
            continue
        args, _ = parser.parse_known_args(argv)
        url = httpx.URL(args.ollama_url)
        if args.mode == "ollama" and args.ollama_model and url.host in {"127.0.0.1", "localhost", "::1"}:
            response = client.post(str(url).rstrip("/") + "/api/generate", timeout=5,
                                   json={"model": args.ollama_model, "keep_alive": 0})
            response.raise_for_status()
            return True
    return False
ASSISTANT_NAME = "Wigner"
CONTEXT_SECONDS = 90      # ile ostatnich sekund transkrypcji widzi bramka
THRESHOLD = 0.3           # p(do asystenta) od którego budzimy mózg (dobrane na scenarios.py)
FOLLOWUP_S = 12.0         # okno rozmowy: tyle sekund po odpowiedzi asystenta działa niższy próg
FOLLOWUP_THRESHOLD = 0.15 # próg w oknie rozmowy — dopytania („a jabłko?”) mają tu niskie p, ale bez bramki
                          # leciało wszystko, łącznie z „dupa” i „test, test”

# Same grzeczności / testy mikrofonu: nie ma tu żadnej prośby, więc mózg nawet tego nie dostaje
# (chyba że padło imię). Zdanie przechodzi dalej, jeśli ma choć jedno słowo spoza tej listy.
COURTESY = set("""
dziekuje dzieki dziekowa dziekujemy dzienki wielkie bardzo serdecznie pieknie
dzien dobry dobranoc wieczor czesc hej siema siemka elo witam witaj hejka
ok okej okay oki dobra dobrze jasne super spoko git fajnie swietnie extra ekstra
no aha mhm yhm aaa acha rozumiem jasne pewnie tak
test testy testuje raz dwa trzy cztery proba mikrofonu halo
koniec
""".split())


def norm_words(text: str) -> list[str]:
    """Małe litery, bez polskich znaków i interpunkcji."""
    t = unicodedata.normalize("NFKD", text.lower().replace("ł", "l"))
    t = "".join(c for c in t if not unicodedata.combining(c))
    return re.findall(r"[a-z0-9]+", t)


def courtesy_only(text: str) -> bool:
    """„Dziękuję.”, „Dzień dobry!”, „Test, test, raz dwa” — nic do zrobienia, nie budzimy mózgu."""
    w = norm_words(text)
    return bool(w) and all(x in COURTESY for x in w)


def threshold_for(conversation: bool) -> float:
    return FOLLOWUP_THRESHOLD if conversation else THRESHOLD


@dataclass
class Line:
    t: float          # unix time końca wypowiedzi
    text: str
    who: str = "mikrofon"   # "mikrofon" albo "asystent"


@dataclass
class Verdict:
    directed: bool
    p: float
    addressee: str
    addressee_probs: dict
    latency_ms: float
    signals: dict | None = None
    action: int | None = None      # indeks szybkiej akcji wskazanej przez basala (None = żadna)
    action_p: float = 0.0


def build_state(history: list[Line], last: Line, now: float | None = None, situation: str | None = None) -> str:
    """`situation` — kontekst ustawiony przez asystenta (situation.py), np. „prowadzi prezentację;
    do asystenta mówi tylko krótkie polecenia slajdów”. Bez niego bramka nie wie, że po dwóch
    minutach mówienia do sali „dalej” jest do asystenta."""
    now = now or last.t
    out = [
        f"Transkrypcja z mikrofonu w pokoju (bez podziału na mówców). W pokoju działa asystent "
        f"głosowy AI o imieniu {ASSISTANT_NAME}, który słucha cały czas. Ludzie w pokoju rozmawiają "
        "ze sobą, przez telefon, mówią do siebie, może grać telewizja lub muzyka. Czasem mówią do "
        "asystenta, także bez użycia jego imienia.",
    ]
    if situation:
        out += ["", f"Bieżąca sytuacja (ustalona wcześniej z asystentem): {situation}"]
    out += ["", "Wcześniejsze wypowiedzi:"]
    ctx = [l for l in history if now - l.t <= CONTEXT_SECONDS]
    if not ctx:
        out.append("(cisza, brak wcześniejszych wypowiedzi)")
    for l in ctx:
        ago = int(now - l.t)
        who = "ASYSTENT" if l.who == "asystent" else "człowiek"
        out.append(f"[{ago} s temu] {who}: {l.text}")
    out += ["", f"OSTATNIA WYPOWIEDŹ (człowiek): {last.text}"]
    return "\n".join(out)


QUESTIONS = {
    "directed": {
        "type": "noul",
        "instructions": "Czy ostatnia wypowiedź jest skierowana do asystenta AI (pytanie, prośba lub "
                        "polecenie, na które asystent powinien zareagować)?",
        "criteria": {
            "true": "mówi do asystenta AI i oczekuje od niego odpowiedzi lub działania",
            "false": "mówi do innej osoby, do siebie, przez telefon, albo to dźwięk z telewizji/muzyki",
        },
    },
    "reply_to_human": {
        "type": "noul",
        "instructions": "Czy ostatnia wypowiedź jest odpowiedzią lub reakcją na pytanie albo prośbę, "
                        "którą wcześniej wypowiedział człowiek (nie asystent)?",
    },
    "phone": {
        "type": "noul",
        "instructions": "Czy z transkrypcji wynika, że człowiek właśnie rozmawia przez telefon "
                        "albo z kimś, kogo nie słychać?",
    },
    "addressee": {
        "type": "choice",
        "instructions": "Do kogo jest skierowana ostatnia wypowiedź?",
        "criteria": {
            "asystent": "do asystenta AI",
            "osoba": "do innej osoby w pokoju lub przez telefon",
            "siebie": "do samego siebie, komentarz pod nosem",
            "media": "to nie człowiek w pokoju, tylko telewizja, film, radio lub muzyka",
        },
    },
}


ACTION_MIN_P = 0.6     # poniżej tej pewności wyboru akcji — nic
ACTION_SCORE = 0.85    # pewność akcji + 0,3 × p(do mnie): zapowiedź „na następnym slajdzie…” ma niskie oba
                       # (0,69 + 0,3×0,39), a „dawaj dalej” wysoką akcję (0,79 + 0,3×0,35) — tools/eval_actions.py


def action_fires(v: "Verdict") -> bool:
    """Czy basal wskazał szybką akcję na tyle pewnie, żeby wykonać ją bez mózgu."""
    return v.action is not None and v.action_p >= ACTION_MIN_P and v.action_p + 0.3 * v.p >= ACTION_SCORE


def action_question(actions: list[str]) -> dict:
    """Pytanie wyboru „która szybka akcja?”. `actions` = opisy („dalej / następny slajd → strzałka w prawo”)."""
    crit = {f"akcja{i + 1}": f"polecenie: {d}" for i, d in enumerate(actions)}
    crit["zadna"] = ("żadna: to nie jest prośba ani polecenie, tylko opis, opowieść albo zapowiedź (np. „na następnym "
                     "slajdzie zobaczymy…”, „w kolejnej części…”), rozmowa z kimś innym albo prośba o coś innego")
    return {
        "type": "choice",
        "instructions": "Czy OSTATNIA wypowiedź (albo jej końcówka) to PROŚBA lub POLECENIE do asystenta (tryb rozkazujący, "
                        "„poproszę…”, „możesz…?”), które oznacza jedną z szybkich akcji poniżej, nawet innymi słowami? "
                        "Samo wspomnienie słowa („następny”, „poprzedni”) w opisie albo zapowiedzi to NIE polecenie.",
        "criteria": crit,
    }


def judge(history: list[Line], last: Line, client: httpx.Client | None = None, conversation: bool = False,
          situation: str | None = None, actions: list[str] | None = None) -> Verdict:
    """`actions` (w trakcie sytuacji): opisy szybkich akcji — basal w tym samym żądaniu wskazuje, która
    pasuje, gdy tekst nie trafił dosłownie we frazę („poproszę następne przeźrocze”)."""
    state = build_state(history, last, situation=situation)
    c = client or httpx.Client(timeout=30)
    t0 = time.perf_counter()
    qs = dict(QUESTIONS)
    if actions:
        qs["action"] = action_question(actions)
    r = c.post(BASAL_URL, json={"state": state, "questions": qs, "lang": "pl"})
    dt = (time.perf_counter() - t0) * 1000
    r.raise_for_status()
    a = r.json()["answers"]
    sig = {
        "directed": float(a["directed"]["noul"]),
        "reply_to_human": float(a["reply_to_human"]["noul"]),
        "phone": float(a["phone"]["noul"]),
        "to_assistant": float(a["addressee"]["probabilities"]["asystent"]),
        # czy ostatnią rzeczą przed tą wypowiedzią był głos asystenta (wtedy "odpowiedź" jest do niego)
        "assistant_last": 1.0 if history and history[-1].who == "asystent" else 0.0,
    }
    p = combine(sig)
    act, act_p = None, 0.0
    if actions and "action" in a:
        probs = a["action"]["probabilities"]
        best = max(probs, key=probs.get)
        if best.startswith("akcja"):
            act, act_p = int(best[5:]) - 1, float(probs[best])
        sig["action"] = float(probs.get(best, 0.0)) if act is not None else 0.0
    return Verdict(
        directed=p >= threshold_for(conversation),
        p=p,
        addressee=a["addressee"]["choice"],
        addressee_probs=a["addressee"]["probabilities"],
        latency_ms=dt,
        signals=sig,
        action=act,
        action_p=act_p,
    )


def combine(s: dict) -> float:
    """Łączy sygnały w jedno p(do asystenta). Weta: odpowiedź człowiekowi, rozmowa telefoniczna."""
    base = (s["directed"] + s["to_assistant"]) / 2
    reply = 0.0 if s.get("assistant_last") else s["reply_to_human"]
    veto = max(reply, s["phone"])
    return base * (1 - 0.8 * veto)
