"""Tor wejściowy mikrofonu. PortAudio przechwytuje w formacie urządzenia;
FFmpeg utrzymuje stan filtrów i resamplera między buforami."""
from collections import deque
from dataclasses import dataclass
import math

import av
import numpy as np


@dataclass(frozen=True)
class MicSettings:
    gain_db: float = 0
    threshold_db: float = -18
    ratio: float = 1
    ceiling_db: float = 0
    channel: int = 0  # 0 = miks, 1 = lewe, 2 = prawe

    def __post_init__(self):
        for value, low, high in ((self.gain_db, -12, 30), (self.threshold_db, -48, 0),
                                 (self.ratio, 1, 20), (self.ceiling_db, -12, 0)):
            if not math.isfinite(value) or not low <= value <= high:
                raise ValueError("ustawienie mikrofonu poza zakresem")
        if self.channel not in (0, 1, 2):
            raise ValueError("nieznany kanał mikrofonu")


class MicPipeline:
    def __init__(self, rate, settings):
        self.rate = rate
        self.configure(settings)

    def configure(self, settings):
        graph = av.filter.Graph()
        graph.threads = 1
        tail = graph.add_abuffer(sample_rate=self.rate, format="flt", layout="mono")
        amp = lambda db: 10 ** (db / 20)
        filters = [("volume", f"volume={amp(settings.gain_db)}")]
        if settings.ratio > 1:
            filters.append(("acompressor", f"threshold={amp(settings.threshold_db)}:ratio={settings.ratio}:attack=8:release=100"))
        filters += [("alimiter", f"limit={amp(settings.ceiling_db)}:attack=3:release=60:level=false:latency=true"),
                    ("aresample", "48000"), ("aformat", "sample_fmts=flt"), ("asetnsamples", "n=1536:p=0"),
                    ("abuffersink", None)]
        for name, args in filters:
            node = graph.add(name, args)
            tail.link_to(node)
            tail = node
        graph.configure()
        self.graph = graph
        self.asr = av.AudioResampler(format="flt", layout="mono", rate=16000, frame_size=512)
        self.pending = deque()
        self.settings = settings

    def process(self, data, settings):
        if self.settings != settings:
            self.configure(settings)
        if data.shape[1] == 1 or settings.channel:
            mono = data[:, min(max(0, settings.channel - 1), data.shape[1] - 1)]
        else:
            mono = data.mean(axis=1)
        frame = av.AudioFrame.from_ndarray(np.ascontiguousarray(mono.reshape(1, -1)), format="flt", layout="mono")
        frame.sample_rate = self.rate
        self.graph.push(frame)
        while True:
            try:
                full = self.graph.pull()
            except av.error.BlockingIOError:
                return
            self.pending.append(full.to_ndarray().ravel())
            for speech in self.asr.resample(full):
                yield speech.to_ndarray().ravel(), self.pending.popleft()
