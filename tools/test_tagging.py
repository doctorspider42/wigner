"""Test tagowania osób przez mózg, bez odpalania całego asystenta (np. gdy prawdziwy właśnie chodzi).

Bierze WAV z rozmową, tnie go Silero VAD, każdy segment wysyła do diar_server.py (prawdziwe numery głosów),
a tekst bierze ze skryptu rozmowy (bez Whispera). Potem robi to samo co asystent: po wypowiedzi z
przedstawieniem / powitaniem i z głosami bez imion pyta w tle mały model (speakers.ask_tags), parsuje tagi
[OSOBA …], a na koniec zadaje ostatnie zdanie jako zwykłe pytanie (z promptem systemowym o mówcach).

  .venv\\Scripts\\python tools\\make_dialog.py
  .venv\\Scripts\\python tools\\test_tagging.py data\\dialog_test.wav
"""
from __future__ import annotations

import argparse
import re
import sys
import tempfile
import time
import wave
from pathlib import Path

import httpx
import numpy as np

sys.stdout.reconfigure(encoding="utf-8")
ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tools"))
import brain  # noqa: E402
import speakers  # noqa: E402
from make_dialog import DIALOG  # noqa: E402
from test_diar import segments  # noqa: E402
from transcript import Transcript  # noqa: E402

SR = 16000


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("wav")
    ap.add_argument("--model", default=None, help="model mózgu (domyślnie jak w brain.MODEL)")
    ap.add_argument("--tag-engine", default="claude", choices=["claude", "codex"], help="silnik tagowania w tle")
    ap.add_argument("--tag-model", default=None, help="model tagowania (domyślnie Haiku / gpt-6-luna)")
    args = ap.parse_args()
    with wave.open(args.wav) as w:
        audio = np.frombuffer(w.readframes(w.getnframes()), np.int16).astype(np.float32) / 32768
    tmp = Path(tempfile.mkdtemp(prefix="wigner-tag-"))
    httpx.post(f"{speakers.DIAR_URL}/reset")
    sp = speakers.Speakers(tmp / "speakers.json")
    sp.health()
    store = Transcript(tmp / "t.db")
    Transcript.human_label = staticmethod(sp.label)
    brain.EXTRA_PROMPTS.append(lambda: speakers.system_prompt())
    sess = brain.make_session("claude", tmp, lambda *a: None, model=args.model)

    def ask(prompt: str) -> str:
        tags: list[str] = []
        st = brain.ReplyStream(on_sentence=lambda s: None, on_tag=tags.append)
        t0 = time.perf_counter()
        sess.ask_stream(prompt, st.feed)
        st.close()
        for tag in tags:
            if m := re.fullmatch(r"\[\s*OSOBA\s+(?:g[łl]os\s*)?(\d+)\s*=\s*([^\]]*)\]", tag.strip(), re.I):
                sp.set_name(int(m.group(1)), m.group(2).strip())
        out = "[CISZA]" if st.silent else " ".join(st.spoken)
        print(f"      mózg ({time.perf_counter() - t0:.1f} s): {out} {' '.join(tags)}")
        return out

    segs = list(segments(audio))
    assert len(segs) == len(DIALOG), f"VAD dał {len(segs)} segmentów, rozmowa ma {len(DIALOG)}"
    done: set = set()
    for (t0, seg), (voice, text) in zip(segs, DIALOG):
        turns = sp.diarize(seg) or []
        slot = max(turns, key=lambda t: t.end - t.start).slot if turns else None
        who = speakers.who_for(sp.epoch, slot) if slot is not None else "mikrofon"
        store.add(text, who=who)
        print(f"{t0:5.1f} s  [{sp.label(who)}] ({voice}) {text}")
        if text.lower().startswith("wigner"):
            continue   # to idzie zwykłą drogą — niżej
        humans = [l for l in store.since(90) if l.who != "asystent"]
        unt = sp.untagged(l.who for l in humans)
        cues = [l for l in humans if speakers.intro_cue(l.text)]
        key = (tuple(unt), round(cues[-1].t, 3)) if cues else None
        if unt and cues and key not in done:
            done.add(key)
            print(f"      → pytam w tle {args.tag_engine} (bez imion: {unt})")
            t = time.perf_counter()
            tags, raw = speakers.ask_tags(speakers.tag_prompt(Transcript.fmt(store.since(90)), unt, sp.roster(), brain.SILENT),
                                          tmp, brain._clean_env(), model=args.tag_model, engine=args.tag_engine)
            for n, name in tags:
                sp.set_name(n, name)
            print(f"      tagi ({time.perf_counter() - t:.1f} s): {raw!r}")
    print(f"\nimiona: {sp.roster()}\n")
    print("Ostatnie zdanie jako zwykłe pytanie do asystenta:")
    print(Transcript.fmt(store.since(90)))
    ask(brain.build_prompt(store, tmp, "po imieniu — na pewno do Ciebie"))
    sess.stop()


if __name__ == "__main__":
    main()
