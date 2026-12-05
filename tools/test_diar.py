"""Test diaryzacji na pliku: Silero VAD tnie WAV na wypowiedzi (jak asystent), każda idzie do diar_server.py.

  .venv\\Scripts\\python tools\\test_diar.py data\\dialog_test.wav [--reset]
"""
from __future__ import annotations

import argparse
import sys
import time
import wave
from pathlib import Path

import httpx
import numpy as np

sys.stdout.reconfigure(encoding="utf-8")
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import speakers  # noqa: E402

SR = 16000


def segments(audio: np.ndarray, silence_ms: int = 700):
    from silero_vad import VADIterator, load_silero_vad
    vad = VADIterator(load_silero_vad(onnx=True), threshold=0.5, sampling_rate=SR,
                      min_silence_duration_ms=silence_ms, speech_pad_ms=200)
    start = None
    for i in range(0, len(audio) - 512, 512):
        ev = vad(audio[i:i + 512])
        if ev and "start" in ev:
            start = ev["start"]
        if ev and "end" in ev and start is not None:
            yield start / SR, audio[start:ev["end"]]
            start = None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("wav")
    ap.add_argument("--reset", action="store_true", help="nowa epoka w serwerze przed testem")
    args = ap.parse_args()
    with wave.open(args.wav) as w:
        assert w.getframerate() == SR and w.getnchannels() == 1, "WAV 16 kHz mono"
        audio = np.frombuffer(w.readframes(w.getnframes()), np.int16).astype(np.float32) / 32768
    if args.reset:
        httpx.post(f"{speakers.DIAR_URL}/reset")
    sp = speakers.Speakers(Path("NUL"))
    for t0, seg in segments(audio):
        t = time.perf_counter()
        turns = sp.diarize(seg)
        ms = (time.perf_counter() - t) * 1000
        desc = ", ".join(f"głos {x.slot + 1} {x.start:.1f}–{x.end:.1f}" for x in turns or []) or "nikt"
        print(f"{t0:6.1f} s  ({len(seg) / SR:.1f} s)  → {desc}   [{ms:.0f} ms]")


if __name__ == "__main__":
    main()
