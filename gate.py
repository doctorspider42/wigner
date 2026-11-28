"""Bramka: czy ostatnia wypowiedź była skierowana do asystenta? Decyduje basal (lokalnie)."""
from __future__ import annotations

import time
from dataclasses import dataclass

import httpx

BASAL_URL = "http://127.0.0.1:8000/v1/systemone"
ASSISTANT_NAME = "Wigner"
CONTEXT_SECONDS = 90      # ile ostatnich sekund transkrypcji widzi bramka
THRESHOLD = 0.3           # p(do asystenta) od którego budzimy Claude'a (dobrane na scenarios.py)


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


def build_state(history: list[Line], last: Line, now: float | None = None) -> str:
    now = now or last.t
    out = [
        f"Transkrypcja z mikrofonu w pokoju (bez podziału na mówców). W pokoju działa asystent "
        f"głosowy AI o imieniu {ASSISTANT_NAME}, który słucha cały czas. Ludzie w pokoju rozmawiają "
        "ze sobą, przez telefon, mówią do siebie, może grać telewizja lub muzyka. Czasem mówią do "
        "asystenta, także bez użycia jego imienia.",
        "",
        "Wcześniejsze wypowiedzi:",
    ]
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


def judge(history: list[Line], last: Line, client: httpx.Client | None = None) -> Verdict:
    state = build_state(history, last)
    c = client or httpx.Client(timeout=30)
    t0 = time.perf_counter()
    r = c.post(BASAL_URL, json={"state": state, "questions": QUESTIONS, "lang": "pl"})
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
    return Verdict(
        directed=p >= THRESHOLD,
        p=p,
        addressee=a["addressee"]["choice"],
        addressee_probs=a["addressee"]["probabilities"],
        latency_ms=dt,
        signals=sig,
    )


def combine(s: dict) -> float:
    """Łączy sygnały w jedno p(do asystenta). Weta: odpowiedź człowiekowi, rozmowa telefoniczna."""
    base = (s["directed"] + s["to_assistant"]) / 2
    reply = 0.0 if s.get("assistant_last") else s["reply_to_human"]
    veto = max(reply, s["phone"])
    return base * (1 - 0.8 * veto)
