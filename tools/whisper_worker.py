"""Whisper large-v3-turbo przez tunel SSH. Audio jest przetwarzane w pamięci."""
import json
import os
import platform
import struct
import threading
import time
from pathlib import Path
from http.server import BaseHTTPRequestHandler, HTTPServer

DISABLED = Path(__file__).resolve().with_name("disabled")
if __name__ == "__main__" and DISABLED.exists():
    raise SystemExit

import numpy as np


def load_decoder():
    if platform.system() == "Darwin" and platform.machine() == "arm64":
        import mlx.core as mx
        import mlx_whisper
        from huggingface_hub import hf_hub_download

        mx.set_default_device(mx.gpu)
        path = str(Path(hf_hub_download("mlx-community/whisper-large-v3-turbo", "config.json",
                                        local_files_only=True)).parent)

        def decode(audio, options):
            return mlx_whisper.transcribe(audio, path_or_hf_repo=path, verbose=None, **options)["segments"]
    else:
        from faster_whisper import WhisperModel

        model = WhisperModel("large-v3-turbo", local_files_only=True)

        def decode(audio, options):
            segments, _ = model.transcribe(audio, beam_size=1, **options)
            for s in segments:
                yield dict(start=s.start, end=s.end, text=s.text, avg_logprob=s.avg_logprob,
                           no_speech_prob=s.no_speech_prob,
                           words=[dict(start=w.start, end=w.end, word=w.word) for w in s.words or []])
    return decode


def transcribe(decode, audio, language="pl", context=None, word_times=False, quick=False):
    options = dict(language=language, initial_prompt=context, word_timestamps=word_times,
                   condition_on_previous_text=False, no_speech_threshold=0.6)
    if quick:
        options["temperature"] = 0.0
    result = []
    for s in decode(audio, options):
        words = [[float(w["start"]), float(w["end"]), w["word"]] for w in s.get("words") or []]
        result.append([float(s["start"]), float(s["end"]), s["text"], float(s["no_speech_prob"]),
                       float(s["avg_logprob"]), words])
    return result


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/health":
            self.reply(json.dumps(self.server.health).encode())
        else:
            self.send_error(404)

    def do_POST(self):
        if self.path != "/segments":
            return self.send_error(404)
        try:
            length = int(self.headers["Content-Length"])
            if not 4 < length <= 32 * 1024 * 1024:
                return self.send_error(413)
            data = self.rfile.read(length)
            size, = struct.unpack_from("<I", data)
            options = json.loads(data[4:4+size])
            if options.pop("model", "whisper-large-v3-turbo") != self.server.health["model"]:
                return self.send_error(409)
            audio = np.frombuffer(data, dtype="<i2", offset=4+size).astype(np.float32) / 32768
            result = self.server.recognize(audio, **options)
            body = json.dumps(result, allow_nan=False).encode()
        except Exception:
            return self.send_error(500)
        self.reply(body)


def serve(model, load):
    if DISABLED.exists():
        return
    with HTTPServer(("127.0.0.1", 47815), Handler) as server:
        print("ready", flush=True)
        last = time.monotonic()
        closed = threading.Event()

        def watch():
            nonlocal last
            try:
                while os.read(0, 1):
                    last = time.monotonic()
            finally:
                closed.set()

        threading.Thread(target=watch, daemon=True).start()
        server.recognize, device = load()
        server.health = dict(model=model, device=device)
        sample = np.random.default_rng(42).normal(0, 0.001, 32000).astype(np.float32)
        server.recognize(sample, context="Test", word_times=True, quick=True)
        server.timeout = 0.5
        while not DISABLED.exists() and not closed.is_set() and time.monotonic() - last < 45:
            server.handle_request()


def load_whisper():
    from functools import partial
    return partial(transcribe, load_decoder()), "mlx" if platform.system() == "Darwin" and platform.machine() == "arm64" else "auto"


if __name__ == "__main__":
    serve("whisper-large-v3-turbo", load_whisper)
