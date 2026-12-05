"""Syntetyczna rozmowa kilku osób (różne głosy Supertonica) jako WAV 16 kHz — do testu rozpoznawania mówców.

  .venv\\Scripts\\python tools\\make_dialog.py                  # -> data\\dialog_test.wav
  .venv\\Scripts\\python assistant.py --wav data\\dialog_test.wav --no-tts

Wymaga działającego tts_server.py (Supertonic). Głos serwera przestawiamy na czas syntezy i oddajemy.
"""
from __future__ import annotations

import argparse
import sys
import wave
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

import httpx
import numpy as np

TTS = "http://127.0.0.1:47801"
SR = 16000

DIALOG = [
    ("M1", "Siema, jestem Spider, a jest ze mną Józef."),
    ("M4", "Siema, siema, co tam?"),
    ("M1", "Józef jest tu pierwszy raz, więc bądź dla niego miły."),
    ("M4", "Słyszałem, że ten twój asystent gada prawie jak człowiek."),
    ("F3", "Cześć chłopaki, ja jestem Kasia, sorry za spóźnienie."),
    ("M1", "Wigner, powiedz Józefowi, która jest godzina."),
]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=str(Path(__file__).resolve().parent.parent / "data" / "dialog_test.wav"))
    ap.add_argument("--pause", type=float, default=1.2, help="cisza między wypowiedziami [s]")
    args = ap.parse_args()
    http = httpx.Client(timeout=120)
    try:
        orig = http.get(f"{TTS}/health").json()
    except httpx.HTTPError:
        sys.exit("tts_server.py nie działa (127.0.0.1:47801)")
    out: list[np.ndarray] = [np.zeros(int(SR * 0.5), np.float32)]
    try:
        for voice, text in DIALOG:
            http.post(f"{TTS}/voice", json={"style": voice}).raise_for_status()
            r = http.post(f"{TTS}/tts", json={"text": text})
            r.raise_for_status()
            sr = int(r.headers["X-Sample-Rate"])
            pcm = np.frombuffer(r.content, dtype=np.float32)
            t = np.arange(int(len(pcm) * SR / sr)) * sr / SR
            out += [np.interp(t, np.arange(len(pcm)), pcm).astype(np.float32), np.zeros(int(SR * args.pause), np.float32)]
            print(f"{voice}: {text}  ({len(pcm) / sr:.1f} s)")
    finally:
        http.post(f"{TTS}/voice", json={"style": orig.get("voice")})
    audio = np.concatenate(out)
    with wave.open(args.out, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes((np.clip(audio, -1, 1) * 32767).astype(np.int16).tobytes())
    print(f"→ {args.out} ({len(audio) / SR:.1f} s)")


if __name__ == "__main__":
    main()
