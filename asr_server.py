"""Serwer rozpoznawania mowy dla silnika Cohere Transcribe (osobny venv: .venv-asr, torch z CUDA).

Asystent (asr.py → CohereEngine) sam go odpala i zamyka. Jeden model na raz na GPU:
  GET  /health                     -> {"ready", "repo", "device", "compiled"}
  POST /load {"repo", "device"}    -> ładuje (zwalnia poprzedni) i rozgrzewa
  POST /transcribe?lang=pl&mode=verbatim|clean   body: surowe float32 16 kHz mono -> {"text", "lp", "ms"}
  POST /shutdown                   -> koniec procesu (zwalnia VRAM)

Szybkość: zwykłe HF generate() traci ~29 ms na token na Pythonie (2,5 s na 10-sekundowe zdanie).
Statyczny cache + torch.compile (triton-windows) i dopełnianie audio do kubełków po 5 s dają ~0,4 s.
Każdy kubełek kompiluje się raz (~30 s), więc najczęstsze rozgrzewamy przy ładowaniu.
"""
from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

import numpy as np

SR = 16000
BUCKET = 5 * SR            # dopełnienie ciszą do wielokrotności 5 s — mniej rekompilacji
COMPILED_MAX = 35 * SR     # tyle mieści jeden kawałek modelu; dłuższe idą bez statycznego cache
WARM_BUCKETS = (1, 2, 3)   # 5, 10 i 15 s: większość wypowiedzi

sys.stdout.reconfigure(encoding="utf-8")


def log(msg: str):
    print(f"{time.strftime('%H:%M:%S')} {msg}", flush=True)


class Model:
    """Cała robota na GPU idzie JEDNYM wątkiem: skompilowany graf (CUDA graphs ze statycznego cache)
    jest związany z wątkiem, który go nagrał. Wątek na żądanie (ThreadingHTTPServer) nagrywał go
    przy każdym zapytaniu od nowa — 1,5 s zamiast 0,25 s na 10-sekundowe zdanie."""

    def __init__(self):
        self.gpu = concurrent.futures.ThreadPoolExecutor(max_workers=1, thread_name_prefix="gpu")
        self.repo = None
        self.device = None
        self.compiled = False
        self.proc = self.model = None

    def load(self, repo: str, device: str = "auto", compile_: bool = True):
        return self.gpu.submit(self._load, repo, device, compile_).result()

    def _load(self, repo: str, device: str, compile_: bool):
        import torch
        from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor
        if self.repo == repo and self.model is not None:
            return
        self.model = self.proc = None
        if torch.cuda.is_available():
            torch.cuda.empty_cache()
        dev = "cuda" if device in ("auto", "cuda") and torch.cuda.is_available() else "cpu"
        # Turing (RTX 20xx) nie ma sprzętowego bf16 — fp16 jest tam szybszy
        self.dtype = torch.float16 if dev == "cuda" else torch.float32
        t0 = time.perf_counter()
        self.proc = AutoProcessor.from_pretrained(repo)
        self.model = AutoModelForSpeechSeq2Seq.from_pretrained(repo, dtype=self.dtype).to(dev).eval()
        self.repo, self.device = repo, dev
        log(f"{repo} na {dev} ({time.perf_counter() - t0:.1f} s)")
        self.compiled = False
        if compile_ and dev == "cuda":
            try:
                import torch._dynamo
                import triton  # noqa: F401 — bez tritona torch.compile nie ruszy
                torch._dynamo.config.cache_size_limit = 64
                torch._dynamo.config.recompile_limit = 64
                self.compiled = True
                for n in WARM_BUCKETS:
                    t = time.perf_counter()
                    self._run(np.zeros(n * BUCKET, np.float32), "pl", "verbatim")
                    log(f"rozgrzany kubełek {n * 5} s ({time.perf_counter() - t:.1f} s)")
            except Exception as e:
                self.compiled = False
                log(f"bez kompilacji (wolniej): {e!r}"[:300])

    def _run(self, y: np.ndarray, lang: str, mode: str) -> tuple[str, float]:
        import torch
        gk = {}
        if self.compiled and len(y) <= COMPILED_MAX:
            n = max(1, int(np.ceil(len(y) / BUCKET))) * BUCKET
            y = np.pad(y, (0, n - len(y)))
            gk["cache_implementation"] = "static"
        with torch.inference_mode():
            inp = self.proc.apply_transcription_request([y], language=lang or None, transcript_mode=mode)
            inp = inp.to(self.device, dtype=self.dtype)
            out = self.model.generate(**inp, **gk, return_dict_in_generate=True, output_scores=True)
            kw = {"audio_chunk_index": inp["audio_chunk_index"]} if "audio_chunk_index" in inp else {}
            text = self.proc.decode(out.sequences, skip_special_tokens=True, **kw)[0]
            lp = 0.0
            try:   # pewność jak avg_logprob Whispera: średni logprob wybranych tokenów
                sc = self.model.compute_transition_scores(out.sequences, out.scores, normalize_logits=True)
                sc = sc[0][torch.isfinite(sc[0])]
                lp = float(sc.mean()) if sc.numel() else 0.0
            except Exception:
                pass
        return text.strip(), lp

    def transcribe(self, y: np.ndarray, lang: str, mode: str) -> dict:
        return self.gpu.submit(self._transcribe, y, lang, mode).result()

    def _transcribe(self, y: np.ndarray, lang: str, mode: str) -> dict:
        if self.model is None:
            raise RuntimeError("brak załadowanego modelu")
        t = time.perf_counter()
        text, lp = self._run(y, lang, mode)
        return {"text": text, "lp": round(lp, 3), "ms": round((time.perf_counter() - t) * 1000)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=47803)
    ap.add_argument("--no-compile", action="store_true")
    a = ap.parse_args()
    M = Model()

    class H(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def reply(self, code: int, obj: dict):
            body = json.dumps(obj, ensure_ascii=False).encode()
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if urlparse(self.path).path == "/health":
                return self.reply(200, {"ready": M.model is not None, "repo": M.repo, "device": M.device, "compiled": M.compiled})
            self.reply(404, {"error": "?"})

        def do_POST(self):
            u = urlparse(self.path)
            body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
            try:
                if u.path == "/load":
                    j = json.loads(body or b"{}")
                    M.load(j["repo"], j.get("device", "auto"), not a.no_compile)
                    return self.reply(200, {"ready": True, "repo": M.repo, "device": M.device, "compiled": M.compiled})
                if u.path == "/transcribe":
                    q = parse_qs(u.query)
                    y = np.frombuffer(body, dtype=np.float32)
                    return self.reply(200, M.transcribe(y, q.get("lang", ["pl"])[0], q.get("mode", ["verbatim"])[0]))
                if u.path == "/shutdown":
                    self.reply(200, {"bye": True})
                    threading.Thread(target=lambda: (time.sleep(0.2), os._exit(0)), daemon=True).start()
                    return
                self.reply(404, {"error": "?"})
            except Exception as e:
                log(f"błąd {u.path}: {e!r}")
                self.reply(500, {"error": str(e)})

    srv = ThreadingHTTPServer(("127.0.0.1", a.port), H)
    log(f"asr_server na 127.0.0.1:{a.port}")
    srv.serve_forever()


if __name__ == "__main__":
    main()
