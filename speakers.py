"""Kto mówi: klient serwera diaryzacji (diar_server.py, Nemotron 3 Diarization) + rejestr imion.

Model rozróżnia głosy („głos 1”, „głos 2” — w kolejności pojawienia się), ale nie zna imion.
Imiona nadaje mózg tagiem [OSOBA 2 = Józef], kiedy z rozmowy wynika, kto jest kim
(ktoś się przedstawia, ktoś kogoś przedstawia i nowy głos zaraz mówi „siema”).

Imiona w data/speakers.json należą do numerów głosów w danej epoce. Serwer przywraca epokę
razem z pamięcią modelu po restarcie. Jawne /reset rozpoczyna nową numerację.

W transkrypcji `who` ludzkiej wypowiedzi to „głos:<epoka>:<slot>” (albo stare „mikrofon”).
"""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import threading
import time
import unicodedata
from dataclasses import dataclass
from pathlib import Path

import httpx
import numpy as np

DIAR_URL = "http://127.0.0.1:47802"
SR = 16000
# Ile mowy (s) musi mieć drugi głos w jednym segmencie, żeby go wydzielić — krócej to zwykle szum
# na granicy albo „mhm” w tle, a Whisper i tak nie rozdzieli takiego strzępka.
MIN_TURN_S = 0.6
KEEP_EPOCHS = 4


@dataclass
class Turn:
    start: float
    end: float
    slot: int


def who_for(epoch: str, slot: int) -> str:
    return f"głos:{epoch}:{slot}"


def parse_who(who: str) -> tuple[str, int] | None:
    if not who.startswith("głos:"):
        return None
    _, epoch, slot = who.split(":", 2)
    try:
        return epoch, int(slot)
    except ValueError:
        return None


def _norm(text: str) -> str:
    t = unicodedata.normalize("NFKD", text.lower().replace("ł", "l"))
    return "".join(c for c in t if not unicodedata.combining(c))


# Przedstawianie się i powitania — po nich warto zapytać mózg, kto jest kim. Powitania też, bo
# scenariusz „jest ze mną Józef” → (nowy głos) „siema” rozstrzyga właśnie to „siema”.
INTRO = re.compile(
    r"\b(jestem|nazywam sie|mam na imie|na imie (mi|mam)|to jest|to (moj|moja|moi|moje)|jest ze mna|sa ze mna|"
    r"przyszedl|przyszla|przyszli|poznaj|poznajcie|przedstaw\w*|z tej strony|tu (mowi|jest)|ja to|"
    r"siema\w*|czesc|hej|dzien dobry|dobry wieczor|witam|witajcie|elo|hejka|joł|jol|siemanko)\b")


def intro_cue(text: str) -> bool:
    return bool(INTRO.search(_norm(text)))


class Speakers:
    def __init__(self, path: Path, url: str = DIAR_URL):
        self.path = path
        self.url = url
        self.http = httpx.Client(timeout=10)
        self.lock = threading.Lock()
        self.epoch: str | None = None
        self.names: dict[str, str] = {}      # „epoka:slot” → imię
        self.epochs: list[str] = []          # od najstarszej
        self.ok = False
        self.last_err = ""
        try:
            d = json.loads(path.read_text(encoding="utf-8"))
            self.names = dict(d.get("names") or {})
            self.epochs = list(d.get("epochs") or [])
        except (OSError, ValueError):
            pass

    # --- serwer
    def health(self) -> dict | None:
        try:
            r = self.http.get(f"{self.url}/health", timeout=1.0)
            h = r.json() if r.status_code == 200 else None
        except (httpx.HTTPError, ValueError):
            h = None
        self.ok = bool(h)
        if h:
            self._set_epoch(h["epoch"])
        return h

    def _set_epoch(self, epoch: str):
        with self.lock:
            if epoch == self.epoch:
                return
            self.epoch = epoch
            if epoch not in self.epochs:
                self.epochs.append(epoch)
                self.epochs = self.epochs[-KEEP_EPOCHS:]
                keep = set(self.epochs)
                self.names = {k: v for k, v in self.names.items() if k.split(":")[0] in keep}
                self._save()

    def diarize(self, audio: np.ndarray) -> list[Turn] | None:
        """Segment mowy → tury mówców (czasy względem początku segmentu). None = serwer nie działa."""
        try:
            r = self.http.post(f"{self.url}/diarize", content=audio.astype(np.float32).tobytes(),
                               headers={"Content-Type": "application/octet-stream"}, timeout=8)
            r.raise_for_status()
            d = r.json()
        except (httpx.HTTPError, ValueError) as e:
            self.ok, self.last_err = False, f"{type(e).__name__}: {e}"
            return None
        self.ok = True
        self._set_epoch(d["epoch"])
        return [Turn(float(s), float(e), int(k)) for s, e, k in d["turns"]]

    # --- imiona
    def _save(self):
        try:
            tmp = self.path.with_suffix(".json.tmp")
            tmp.write_text(json.dumps({"epochs": self.epochs, "names": self.names}, ensure_ascii=False, indent=2),
                           encoding="utf-8")
            tmp.replace(self.path)
        except OSError:
            pass

    def name_of(self, who: str) -> str | None:
        p = parse_who(who)
        return self.names.get(f"{p[0]}:{p[1]}") if p else None

    def label(self, who: str) -> str:
        """Etykieta do transkrypcji dla mózgu: „Józef (głos 2)” / „głos 3” / „człowiek”."""
        p = parse_who(who)
        if not p:
            return "człowiek"
        epoch, slot = p
        name = self.names.get(f"{epoch}:{slot}")
        if epoch != self.epoch:   # sprzed restartu serwera — numer już nic nie znaczy
            return f"{name} (wcześniej)" if name else "człowiek (wcześniej)"
        return f"{name} (głos {slot + 1})" if name else f"głos {slot + 1}"

    def set_name(self, voice: int, name: str) -> str | None:
        """Z tagu [OSOBA <voice> = <imię>]; „-” albo „?” zapomina. Zwraca stare imię."""
        if self.epoch is None:
            return None
        key = f"{self.epoch}:{voice - 1}"
        with self.lock:
            old = self.names.get(key)
            if name.strip() in ("-", "?", ""):
                self.names.pop(key, None)
            else:
                self.names[key] = name.strip()
            self._save()
        return old

    def roster(self) -> dict[int, str]:
        """Bieżąca epoka: numer głosu (od 1) → imię."""
        if self.epoch is None:
            return {}
        return {int(k.split(":")[1]) + 1: v for k, v in self.names.items() if k.split(":")[0] == self.epoch}

    def untagged(self, whos) -> list[int]:
        """Numery głosów bieżącej epoki z listy `who`, które nie mają jeszcze imienia."""
        out = []
        for w in whos:
            p = parse_who(w)
            if p and p[0] == self.epoch and f"{p[0]}:{p[1]}" not in self.names and p[1] + 1 not in out:
                out.append(p[1] + 1)
        return sorted(out)


def split_by_speaker(parts: list[tuple[float, float, str]], turns: list[Turn]) -> list[tuple[int | None, str]]:
    """Kawałki Whispera (start, koniec, tekst) → [(slot, tekst)], kolejne tego samego mówcy sklejone.
    Kawałek dostaje mówcę, który najdłużej mówił w jego czasie. Głosy z łączną mową < MIN_TURN_S
    w segmencie pomijamy (doklejają się do dominującego)."""
    if not parts:
        return []
    talk: dict[int, float] = {}
    for t in turns:
        talk[t.slot] = talk.get(t.slot, 0.0) + (t.end - t.start)
    real = [t for t in turns if talk[t.slot] >= MIN_TURN_S]
    main = max(talk, key=talk.get) if talk else None
    out: list[tuple[int | None, str]] = []
    for s, e, text in parts:
        best, best_ov = main, 0.0
        for t in real:
            ov = min(e, t.end) - max(s, t.start)
            if ov > best_ov:
                best, best_ov = t.slot, ov
        if out and out[-1][0] == best:
            out[-1] = (best, out[-1][1] + " " + text)
        else:
            out.append((best, text))
    return out


def tag_prompt(transcript: str, untagged: list[int], roster: dict[int, str], silent: str) -> str:
    """Cicha prośba do mózgu: kto jest kim. Odpowiedź to same tagi [OSOBA …] albo [CISZA]."""
    known = ", ".join(f"głos {n} = {name}" for n, name in sorted(roster.items())) or "nikt"
    return ("Cicha aktualizacja, NIE wypowiedź do Ciebie — nic z tego nie zostanie powiedziane na głos.\n\n"
            f"Ostatnie 90 s transkrypcji:\n{transcript}\n\n"
            f"Głosy bez imion: {', '.join(f'głos {n}' for n in untagged)}. Znani: {known}.\n"
            "Oceń KAŻDY głos bez imienia osobno. Imię da się ustalić, gdy np.:\n"
            "- ten głos sam się przedstawił („jestem Kasia”, „mam na imię…”),\n"
            "- ktoś zapowiedział osobę („jest ze mną Józef”), a zaraz potem odezwał się nowy, nieznany głos "
            "(przywitał się, odpowiedział) — to najpewniej ta zapowiedziana osoba,\n"
            "- ktoś zwrócił się do kogoś po imieniu, a ten głos od razu odpowiedział.\n"
            "NIE taguj, gdy: imię padło o kimś nieobecnym albo w przyszłości („Józef zaraz przyjdzie”, „dzwonił "
            "Marek”) — nowy głos to wtedy niekoniecznie ta osoba; ktoś przedstawia się w telewizji, radiu, filmie "
            "albo nagraniu (prezenter, lektor, „zapraszam na wiadomości”) — to nie człowiek w pokoju.\n"
            "Dla każdego głosu, którego imię da się tak ustalić, podaj tag [OSOBA <numer> = <imię>], każdy w osobnej "
            "linii — także gdy pozostałych głosów nie da się ustalić. Odpowiadasz WYŁĄCZNIE tagami. "
            f"Jeśli nie da się ustalić żadnego — odpowiedz dokładnie {silent}.")


def system_prompt(owner: str = "") -> str:
    """Dopisek do promptu systemowego mózgu, gdy rozpoznawanie mówców działa."""
    return ("Rozpoznawanie mówców: lokalny model diaryzacji rozróżnia głosy w pokoju i każda ludzka wypowiedź "
            "w transkrypcji ma etykietę głosu („głos 2”) albo imię z numerem („Józef (głos 2)”), jeśli już je "
            "nadałeś. Model nie zna imion — nadajesz je Ty, gdy z rozmowy wynika, kto jest kim: ktoś się "
            "przedstawia („jestem Spider”), ktoś przedstawia innych („jest ze mną Józef”) i zaraz potem odzywa się "
            "nowy głos („siema”), ktoś zwraca się do kogoś po imieniu i ten odpowiada. Wtedy dopisz na końcu "
            "odpowiedzi tag [OSOBA <numer głosu> = <imię>], np. [OSOBA 2 = Józef] (kilka tagów = kilka osób). "
            "Ten sam człowiek z dwoma numerami (model się pomylił) — daj obu to samo imię. Pomyłkę poprawiasz "
            "kolejnym tagiem, [OSOBA 2 = -] zapomina. Taguj tylko, gdy to rozsądnie pewne. Model myli się przy "
            "gadaniu naraz i bardzo krótkich wtrąceniach — etykieta to wskazówka, nie dowód. Wiedząc, kto mówi, "
            "zwracaj się do ludzi po imieniu, gdy to naturalne, i pamiętaj, kto o co prosił."
            + (f" Właściciel komputera (z profilu) to {owner}." if owner else ""))


# Ciche tagowanie idzie OSOBNYM, jednorazowym wywołaniem, obok sesji mózgu: bez jego zamka (nie blokuje
# odpowiedzi), bez zdarzeń brain_* (kula w widgecie nie „myśli” od samego „cześć”) i bez zjadania tur sesji.
# Zadanie jest proste, więc mały model bez narzędzi i bez domyślnego promptu wystarcza — Haiku przez claude -p
# albo gpt-6-luna przez codex exec, zależnie od tego, na czym chodzi mózg.
TAG_MODEL = "haiku"
TAG_TIMEOUT_S = 60
TAG_SYSTEM = ("Jesteś modułem asystenta głosowego, który przypisuje imiona głosom z transkrypcji rozmowy w pokoju. "
              "Lokalny model diaryzacji numeruje głosy (głos 1, głos 2…), ale nie zna imion. Nie rozmawiasz z nikim: "
              "odpowiadasz wyłącznie tagami [OSOBA <numer> = <imię>] (każdy w osobnej linii) albo samym [CISZA]. "
              "Imię bierzesz tylko z rozmowy, nigdy nie zgadujesz z sufitu.")
TAG_RE = re.compile(r"\[\s*OSOBA\s+(?:g[łl]os\s*)?(\d+)\s*=\s*([^\]]*)\]", re.I)


def parse_tags(text: str) -> list[tuple[int, str]]:
    return [(int(n), name.strip()) for n, name in TAG_RE.findall(text)]


# Na 6 scenkach (przedstawienie, zapowiedź + „siema”, po imieniu, TV w tle, imię nieobecnego, samo „cześć”):
# gpt-6-sol 6/6 w ~4-5 s, Haiku 5/6 (raz za ostrożny), gpt-6-luna myliła się już na pierwszym zdaniu.
CODEX_TAG_MODELS = ("gpt-6-sol", "gpt-6.1-sol", "gpt-6-luna")
CODEX_TAG_MODEL = CODEX_TAG_MODELS[0]


def ask_tags(prompt: str, cwd: Path, env: dict | None = None, model: str | None = None,
             engine: str = "claude") -> tuple[list[tuple[int, str]], str]:
    """Tagowanie imion: (tagi, surowa odpowiedź). Patrz ask_once."""
    out = ask_once(prompt, TAG_SYSTEM, cwd, env, model, engine)
    return parse_tags(out), out


def ask_once(prompt: str, system: str, cwd: Path, env: dict | None = None, model: str | None = None,
             engine: str = "claude", timeout: float = TAG_TIMEOUT_S, *,
             thinking: bool = False, effort: str | None = None, text_only: bool = False) -> str:
    """Świeża sesja Claude lub Codexa, z izolacją dotychczasowych wywołań w tle. Zwraca surową odpowiedź."""
    exe = shutil.which(engine)
    if not exe:
        raise FileNotFoundError(f"brak {engine} CLI")
    env = dict(env or os.environ)
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    if engine == "codex":
        import tempfile
        fd, out_path = tempfile.mkstemp(prefix="wigner-tags-", suffix=".txt")
        os.close(fd)
        try:
            # prompt przez stdin („-”): bez limitu długości linii poleceń Windows; odpowiedź z -o (sam tekst)
            r = subprocess.run(
                [exe, "exec", "--skip-git-repo-check", "--ephemeral", "--ignore-user-config", "-s", "read-only",
                 *(["--disable", "shell_tool", "-c", 'web_search="disabled"'] if text_only else []),
                 "-m", model or CODEX_TAG_MODEL, "-c", f'model_reasoning_effort="{effort or "low"}"', "--color", "never",
                 "-o", out_path, "-"],
                input=system + "\n\n" + prompt, capture_output=True, text=True, encoding="utf-8",
                timeout=timeout, cwd=str(cwd), env=env, creationflags=flags)
            out = Path(out_path).read_text(encoding="utf-8", errors="replace").strip()
        finally:
            Path(out_path).unlink(missing_ok=True)
        if r.returncode != 0 and not out:
            raise RuntimeError(f"codex exec: {(r.stderr or r.stdout or '').strip()[-200:]}")
        return out
    if not thinking:
        env["MAX_THINKING_TOKENS"] = "0"
    r = subprocess.run(
        [exe, "-p", "--model", model or TAG_MODEL, "--system-prompt", system, "--tools", "",
         "--strict-mcp-config", "--disable-slash-commands", "--setting-sources", "project", "--no-session-persistence",
         "--output-format", "text", *(["--effort", effort] if effort else [])],
        input=prompt, capture_output=True, text=True, encoding="utf-8", timeout=timeout,
        cwd=str(cwd), env=env, creationflags=flags)
    out = (r.stdout or "").strip()
    if r.returncode != 0 and not out:
        raise RuntimeError(f"claude -p: {(r.stderr or '').strip()[:200]}")
    return out


def tag_engines(brain_kind: str) -> list[str]:
    """Kolejność silników tagowania: najpierw ten, na którym chodzi mózg (to konto na pewno działa), potem drugi."""
    return ["codex", "claude"] if brain_kind == "codex" else ["claude", "codex"]
