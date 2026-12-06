"""Wybrane odgłosy z YAMNet. Wejście: mono 16 kHz, bloki po 512 próbek."""
from collections import deque
from dataclasses import dataclass

import numpy as np


# Indeksy z yamnet_class_map.csv. Pokrewne klasy współdzielą etykietę i blokadę dubli.
SOUNDS = {
    "śmiech": (13, 14, 15, 16, 17, 18),
    "gwizdanie": (35,), "chrapanie": (38,), "kichnięcie": (44,),
    "burczenie w brzuchu": (52,), "beknięcie": (53,), "czkawka": (54,), "pierdnięcie": (55,),
    "pstryknięcie palcami": (57,), "klaskanie": (58, 62),
    "szczekanie": (70, 71, 73), "mruczenie": (77,), "miauczenie": (78,),
}


@dataclass(frozen=True)
class SoundEvent:
    label: str
    score: float
    duration_s: float | None = None
    start_ago_s: float = 0.0

    @property
    def caption(self):
        if self.duration_s is None:
            return self.label
        return f"{self.label} · {self.duration_s:.2f} s".replace(".", ",")


@dataclass(frozen=True)
class TimedSound:
    event: SoundEvent
    sample: int  # środek odgłosu na osi mikrofonu
    wall_start: float


def align_sounds(text, words, sounds):
    """Zwraca pozycje w oryginalnym tekście. Bez zgodnych czasów zostaw osobny wpis."""
    spans = []
    cursor = 0
    for start, end, word in words:
        token = word.strip()
        if not token:
            continue
        pos = text.find(token, cursor)
        if pos < 0 or text[cursor:pos].strip():
            return []
        cursor = pos + len(token)
        spans.append((start, end, pos))
    if not spans or text[cursor:].strip():
        return []
    marks = []
    for seconds, sound in sorted(sounds, key=lambda item: item[0]):
        half = (sound.event.duration_s or 0) / 2
        overlap = any(seconds + half >= a and seconds - half < b for a, b, _ in spans)
        pos = next((p for a, b, p in spans if seconds < b), len(text))
        label = sound.event.caption + (" w tle" if overlap else "")
        marks.append((pos, f"[{label}]"))
    return marks


def marked_text(text, marks):
    parts = []
    previous = 0
    for pos, label in marks:
        parts.extend([text[previous:pos].strip(), label])
        previous = pos
    parts.append(text[previous:].strip())
    return " ".join(part for part in parts if part)


class SoundDetector:
    def __init__(self):
        from huggingface_hub import hf_hub_download
        import onnxruntime as ort

        model = hf_hub_download("audiomagic/yamnet-onnx", "yamnet.onnx",
                                revision="f25b741c2f0bdc6d7e6db24b5fddda23347dbafd")
        options = ort.SessionOptions()
        options.intra_op_num_threads = 1
        self.session = ort.InferenceSession(model, options, providers=["CPUExecutionProvider"])
        self.blocks = deque(maxlen=31)
        self.reset()

    def reset(self):
        self.blocks.clear()
        self.active = set()
        self.samples = 0
        self.burp_bounds = None
        self.burp_score = 0.0

    def feed(self, chunk):
        self.samples += len(chunk)
        self.blocks.append(chunk)
        if len(self.blocks) < self.blocks.maxlen:
            return []
        # YAMNet potrzebuje 15 600 próbek na jedną ocenę. Przesuwamy okno o 480 ms.
        waveform = np.concatenate(self.blocks)[-15600:]
        for _ in range(15):
            self.blocks.popleft()
        scores = self.session.run(["output_0"], {"waveform": waveform})[0][0]
        hits = [SoundEvent(label, score) for label, score in self.onsets(scores) if label != "beknięcie"]
        if "beknięcie" in self.active:
            self.track_burp(waveform, float(scores[53]))
        elif self.burp_bounds is not None:
            hits.append(self.finish_burp())
        return hits

    def track_burp(self, waveform, score):
        # Okna YAMNet zachodzą na siebie. Granice w próbkach obejmują tylko
        # słyszalny fragment; sumowanie długości okien liczyłoby go podwójnie.
        rms = np.sqrt(np.mean(waveform.reshape(-1, 240) ** 2, axis=1))
        audible = np.flatnonzero(rms > max(0.0001, float(rms.max()) * 0.1))
        if not audible.size:
            return
        offset = self.samples - len(waveform)
        first = offset + int(audible[0]) * 240
        last = offset + (int(audible[-1]) + 1) * 240
        if self.burp_bounds is not None:
            first = self.burp_bounds[0]
            last = max(last, self.burp_bounds[1])
        self.burp_bounds = first, last
        self.burp_score = max(self.burp_score, score)

    def finish_burp(self):
        if self.burp_bounds is None:
            return None
        first, last = self.burp_bounds
        event = SoundEvent("beknięcie", self.burp_score, round((last - first) / 16000, 2),
                           (self.samples - first) / 16000)
        self.burp_bounds = None
        self.burp_score = 0.0
        return event

    def onsets(self, scores):
        hits = []
        for label, indices in SOUNDS.items():
            score = max(float(scores[i]) for i in indices)
            threshold = 0.60 if label == "czkawka" else 0.45
            if score >= threshold and label not in self.active:
                self.active.add(label)
                hits.append((label, score))
            elif score < 0.15:
                self.active.discard(label)
        return hits
