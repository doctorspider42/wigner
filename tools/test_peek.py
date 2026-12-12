"""Wczesny podgląd szybkich akcji na prawdziwym nagraniu: segmenter + Silero VAD + Whisper + podgląd,
w czasie rzeczywistym, bez mózgu i bez wciskania klawiszy (zapisujemy, kiedy by poleciały).

    .venv\\Scripts\\python tools\\test_peek.py data\\segments\\a.wav data\\segments\\b.wav …

Dla każdego WAV-a: kiedy padł koniec mowy, kiedy klawisz poszedłby podglądem, a kiedy zwykłą ścieżką
(po pełnej ciszy końca wypowiedzi). Sytuacja: prezentacja (dalej / następny slajd → right, wstecz → left).
Działa obok uruchomionego Wignera (nie bierze jego blokady ani portów)."""
from __future__ import annotations

import queue
import sys
import threading
import time
import types
import wave
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.stdout.reconfigure(encoding="utf-8")

import assistant as A  # noqa: E402
import situation  # noqa: E402
import transcript_privacy  # noqa: E402

pressed: list[tuple[float, str, str]] = []
T0 = [0.0]


def fake_press(keys: str):
    pressed.append((time.time() - T0[0], keys, threading.current_thread().name))


import pc_tools  # noqa: E402
pc_tools.press = fake_press


class Store:
    def add(self, *a, **k):
        pass


class Situations:
    def __init__(self):
        self.s = situation.parse_tag("[SYTUACJA 60 | prowadzi prezentację; do asystenta tylko polecenia slajdów | "
                                     "dalej, następny slajd, następny = right; wstecz, poprzedni slajd, poprzedni = left]")

    def get(self):
        return self.s


def main(paths: list[str]):
    from silero_vad import VADIterator, load_silero_vad
    o = types.SimpleNamespace()
    o.args = types.SimpleNamespace(silence_ms=700)
    o.audio_q = queue.Queue()
    o.mute_until = 0.0
    o.reset_segmenter = False
    o.barge_active = False
    o.handoff = None
    o.asr_lock = threading.Lock()
    o.seg_no = o.seg_closed = o.peek_fired = 0
    o.interjections = A.Interjections(False)
    o.seg_start_t = 0.0
    o.last_press = (0.0, '', '')
    o.situations = Situations()
    o.transcript_privacy = transcript_privacy.TranscriptPrivacy(transcript_privacy.settings(), lambda _: None)
    o.store = Store()
    o.vad = VADIterator(load_silero_vad(onnx=True), threshold=0.5, sampling_rate=A.SR, min_silence_duration_ms=700, speech_pad_ms=200)
    print("ładuję Whispera…")
    o.whisper = A.load_whisper("large-v3-turbo", "auto")
    # rozgrzewka na prawdziwej mowie (cisza nic nie dekoduje, a zimny Whisper na GPU potrafi mielić minutę)
    with wave.open(paths[0]) as w:
        warm = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
    for n in (len(warm), A.SR * 3):
        A.transcribe(o.whisper, warm[-n:])
    last_voice = [0.0]

    def on_segment(audio, listen=None, sounds=()):
        t_end = time.time() - T0[0]
        with o.asr_lock:
            text = A.transcribe(o.whisper, audio)
            act = o.situations.get().match(text, "Wigner") if text else None
            if act and o.peek_fired == o.seg_closed:
                print(f"   koniec wypowiedzi {t_end:5.2f} s: „{text}” → już wciśnięte podglądem, bez dubla")
            elif act:
                fake_press(act.keys)
                print(f"   koniec wypowiedzi {t_end:5.2f} s: „{text}” → {act.keys} zwykłą ścieżką")
            else:
                print(f"   koniec wypowiedzi {t_end:5.2f} s: „{text}” → nic (do bramki)")

    o.sound_detector = None
    o.on_segment = on_segment
    if "-v" in sys.argv:
        real = A.transcribe

        def traced(model, audio, context=None):
            t = time.perf_counter()
            out = real(model, audio, context)
            print(f"   · whisper [{threading.current_thread().name}] {len(audio) / A.SR:.1f} s audio → {(time.perf_counter() - t) * 1000:.0f} ms: „{out}”")
            return out
        A.transcribe = traced
    o.do_action = lambda spec: fake_press(spec)   # w teście każda akcja to tylko zapis „co by poleciało”
    for name in ("segmenter", "maybe_peek", "peek", "_peek", "dup_of_brain"):
        setattr(o, name, types.MethodType(getattr(A.Assistant, name), o))
    A.log = lambda icon, msg: print(f"   {icon} {msg}")

    for path in paths:
        with wave.open(path) as w:
            pcm = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
        # koniec mowy w nagraniu: ostatnia ramka głośniejsza niż szum
        rms = np.sqrt(np.convolve(pcm ** 2, np.ones(512) / 512, mode="same"))
        loud = np.nonzero(rms > max(0.01, rms.max() * 0.08))[0]
        voice_end = (loud[-1] / A.SR) if len(loud) else len(pcm) / A.SR
        pcm = np.concatenate([pcm, np.zeros(A.SR * 2, dtype=np.float32)])
        print(f"\n▶ {Path(path).name} ({len(pcm) / A.SR - 2:.1f} s, mowa kończy się ~{voice_end:.2f} s)")
        pressed.clear()
        o.vad.reset_states()
        T0[0] = time.time()

        def feeder():
            for i in range(0, len(pcm) - A.CHUNK, A.CHUNK):
                o.audio_q.put(pcm[i:i + A.CHUNK])
                time.sleep(A.CHUNK / A.SR)
            o.audio_q.put(None)

        threading.Thread(target=feeder, daemon=True).start()
        o.segmenter()
        time.sleep(0.5)
        for t, k, th in pressed:
            how = "podgląd" if th == "peek" else "zwykła ścieżka"
            print(f"   ⌨️  {k} po {t - voice_end:+.2f} s od końca mowy ({how})")
        if not pressed:
            print("   ⌨️  nic nie wciśnięte")


if __name__ == "__main__":
    main([a for a in sys.argv[1:] if a != "-v"])
