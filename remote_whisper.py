"""Jeden jawnie wybrany odbiorca audio. Lokalny Whisper przejmuje ten sam fragment."""
import json
import math
import struct
import threading

import httpx
import numpy as np

import asr
from remote_compute import Tunnel

MODEL = "whisper-large-v3-turbo"


def parse_segments(data):
    if not isinstance(data, list):
        raise ValueError("segments")
    result = []
    for start, end, text, silence, score, words in data:
        if not (isinstance(text, str) and 0 <= start <= end and math.isfinite(end)
                and 0 <= silence <= 1 and math.isfinite(score)):
            raise ValueError("segment")
        items = []
        for a, b, word in words:
            if not (0 <= a <= b and math.isfinite(b) and isinstance(word, str)):
                raise ValueError("word")
            items.append(asr.Word(a, b, word))
        result.append(asr.Segment(start, end, text, silence, score, items))
    return result


class WhisperTunnel(Tunnel):
    model = MODEL
    port = 47815
    script = "whisper_worker.py"
    env = "whisper-env"

    def probe(self, url):
        if self.client.get(url + "/health").raise_for_status().json()["model"] != self.model:
            raise ValueError("model")

    def decode(self, audio, options):
        url = self.url
        if not url:
            return None
        if self.model != MODEL:
            options = dict(options, context=None, word_times=False)
        header = json.dumps(dict(options, model=self.model) if self.model != MODEL else options).encode()
        pcm = np.clip(audio * 32768, -32768, 32767).astype("<i2").tobytes()
        body = struct.pack("<I", len(header)) + header + pcm
        try:
            timeout = 1.5 if options["quick"] else 2.5 + len(audio) / 16000 * 0.1
            if options["word_times"]:
                timeout += 3
            response = self.client.post(url + "/segments", content=body, timeout=timeout)
            return parse_segments(response.raise_for_status().json())
        except (httpx.HTTPError, ValueError, TypeError, OverflowError):
            if self.url == url:
                self.url = None
                self.publish()
            return None


class CohereTunnel(WhisperTunnel):
    model = "cohere-transcribe-2-nano"
    script = "cohere_worker.py"
    env = "cohere-env"


class FullCohereTunnel(CohereTunnel):
    model = "cohere-transcribe-2"
    script = "cohere_worker.py --full"


TUNNELS = {cls.model: cls for cls in (WhisperTunnel, CohereTunnel, FullCohereTunnel)}


def selected_model(config, default=MODEL):
    model = config.get("remote_asr_model")
    if isinstance(model, str) and model in TUNNELS:
        return model
    if config.get("remote_cohere_nano") is True or config.get("cohere_nano") is True:
        return CohereTunnel.model
    return MODEL if config.get("cohere_nano") is False else default


class RoutedWhisper(asr.Engine):
    id = MODEL
    supports_context = True
    supports_words = True

    def __init__(self, device, log, publish):
        self.name = asr.find(MODEL)["name"]
        self.device, self.log, self.publish = device, log, publish
        self.lock = threading.RLock()
        self.tunnel = None
        self.local = None
        self.parked = False

    def _load(self):
        # Nie czekaj na Hugging Face, gdy zniknęła cała sieć.
        spec = asr.find(self.id)
        snapshots = asr.repo_dir(spec["repo"]) / "snapshots"
        weights = next(snapshots.glob("*/model.bin"), None)
        if weights:
            spec["model"] = str(weights.parent)
        return asr.WhisperEngine(spec, self.device, log=self.log)

    def prepare(self):
        """Rozgrzej rezerwę jak przy zwykłym starcie i przenieś jej wagi do RAM."""
        with self.lock:
            if not self.local:
                self.local = self._load()
            self._park()

    def _park(self):
        if not (self.tunnel and self.tunnel.url and self.local and not self.parked):
            return
        if self.local.device.startswith("cuda"):
            try:
                self.local.model.model.unload_model(to_cpu=True)
                self.parked = True
                self.log(f"{self.tunnel.model} przez SSH gotowy, lokalne wagi Whispera czekają w RAM")
            except Exception as exc:
                self.log(f"Zwalniam lokalny model, nie udało się przenieść go do RAM: {exc}")
                self.local.close()
                self.local = None

    def select(self, host, model=MODEL):
        with self.lock:
            old = self.tunnel
            tunnel = TUNNELS[model]
            if old and host and (old.host, old.windows, old.model) == (host["host"], host["windows"], tunnel.model):
                return
            self.tunnel = None
            if old:
                old.configure(False)
            if host:
                self.tunnel = tunnel(host["host"], self._changed, host["windows"])
                self.tunnel.configure(True)

    def _changed(self):
        with self.lock:
            self._park()
        self.publish()

    def segments(self, audio, *, language="pl", context=None, word_times=False, quick=False):
        with self.lock:
            options = dict(language=language, context=context, word_times=word_times, quick=quick)
            if self.tunnel and self.tunnel.url:
                result = self.tunnel.decode(audio, options)
                if result is not None:
                    return result
            if self.parked:
                self.parked = False
                try:
                    self.local.model.model.load_model(keep_cache=True)
                except Exception as exc:
                    self.log(f"Ponownie ładuję Whisper po błędzie przywracania: {exc}")
                    self.local.close()
                    self.local = None
            if self.local is None:
                self.log("Ładuję lokalny Whisper")
                self.local = self._load()
            return self.local.segments(audio, **options)

    def close(self):
        with self.lock:
            self.select(None)
            if self.local:
                self.local.close()
                self.local = None
            self.parked = False
