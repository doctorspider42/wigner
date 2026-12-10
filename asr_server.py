"""Serwer rozpoznawania mowy dla silnika Cohere Transcribe (osobny venv: .venv-asr, torch z CUDA).

Asystent (asr.py → CohereEngine) sam go odpala i zamyka. Jeden model na raz na GPU:
  GET  /health                     -> {"ready", "repo", "device", "compiled", "warming", "warm", "warm_total"}
  GET  /stack                      -> stosy wątków (diagnostyka zawieszek)
  POST /load {"repo", "device"}    -> ładuje (zwalnia poprzedni), rozgrzewka rusza w tle
  POST /transcribe?lang=pl&mode=verbatim|clean   body: surowe float32 16 kHz mono -> {"text", "lp", "ms"}
  POST /shutdown                   -> koniec procesu (zwalnia VRAM)

Szybkość: zwykłe HF generate() traci ~29 ms na token na Pythonie (2,5 s na 10-sekundowe zdanie).
Statyczny cache + torch.compile (triton-windows) i dopełnianie audio do kubełków po 5 s dają ~0,4 s.
Każdy kubełek kompiluje się raz (~30 s; z trwałym cache inductora kolejne starty sporo szybciej).
Rozgrzewka idzie w tle: /load wraca od razu po wczytaniu wag, kubełki kompilują się po jednym, gdy
przez IDLE_S nikt nic nie mówi, a zdanie w nierozgrzanym kubełku leci bez kompilacji (~2,5 s zamiast 0,4 s).
Wszystko na jednym wątku: osobny wątek bez kompilacji bił się z inductorem o GIL i stan generate()
(zdania po 10–45 s, wywrotki dynamo).
"""
from __future__ import annotations

import argparse
import concurrent.futures
import itertools
import json
import os
import queue
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

import numpy as np

SR = 16000
BUCKET = 5 * SR            # dopełnienie ciszą do wielokrotności 5 s — mniej rekompilacji
COMPILED_MAX = 35 * SR     # tyle mieści jeden kawałek modelu; dłuższe idą bez statycznego cache
WARM_ORDER = (2, 1, 3, 4, 5, 6, 7)   # kubełki do rozgrzania, najczęstsze długości wypowiedzi najpierw
IDLE_S = 5.0               # rozgrzewka rusza dopiero po takiej ciszy od ostatniego zdania

sys.stdout.reconfigure(encoding="utf-8")


def log(msg: str):
    print(f"{time.strftime('%H:%M:%S')} {msg}", flush=True)


class GpuThread:
    """Jeden wątek, dwie kolejki: zdania zawsze przed rozgrzewką, a rozgrzewka tylko po chwili ciszy."""

    def __init__(self):
        self.q: queue.PriorityQueue = queue.PriorityQueue()
        self.seq = itertools.count()
        self.last = 0.0
        threading.Thread(target=self._loop, daemon=True, name="gpu").start()

    def submit(self, fn, *args, background=False) -> concurrent.futures.Future:
        f = concurrent.futures.Future()
        self.q.put((1 if background else 0, next(self.seq), fn, args, f))
        return f

    def _loop(self):
        while True:
            prio, n, fn, args, f = self.q.get()
            if prio and time.monotonic() - self.last < IDLE_S:
                self.q.put((prio, n, fn, args, f))   # ktoś mówi — rozgrzewka poczeka
                time.sleep(0.2)
                continue
            try:
                f.set_result(fn(*args))
            except BaseException as e:
                f.set_exception(e)


class Model:
    """Cała robota na GPU idzie JEDNYM wątkiem: skompilowany graf (CUDA graphs ze statycznego cache)
    jest związany z wątkiem, który go nagrał. Wątek na żądanie (ThreadingHTTPServer) nagrywał go
    przy każdym zapytaniu od nowa — 1,5 s zamiast 0,25 s na 10-sekundowe zdanie."""

    def __init__(self):
        self.gpu = GpuThread()
        self.warm: set[int] = set()   # kubełki (w jednostkach 5 s) skompilowane i nagrane w wątku GPU
        self.warming = False
        self.gen = 0                  # numer załadowania — stara rozgrzewka nie dotyka nowego modelu
        self.repo = None
        self.device = None
        self.compiled = False
        self.proc = self.model = None

    def load(self, repo: str, device: str = "auto", compile_: bool = True):
        self.gpu.submit(self._load, repo, device, compile_).result()
        if self.compiled and not self.warm:
            self.warming = True
            for n in WARM_ORDER:
                self.gpu.submit(self._warm, n, self.gen, background=True)

    def _warm(self, n: int, gen: int):
        if gen != self.gen or n in self.warm or self.model is None:
            if n == WARM_ORDER[-1] and gen == self.gen:
                self.warming = False
            return
        t = time.perf_counter()
        try:
            self._run(np.zeros(n * BUCKET, np.float32), "pl", "verbatim", True)
            self.warm.add(n)
            log(f"rozgrzany kubełek {n * 5} s ({time.perf_counter() - t:.1f} s)")
        except Exception as e:
            log(f"kubełek {n * 5} s się nie skompilował: {e!r}"[:300])
        if n == WARM_ORDER[-1] and gen == self.gen:
            self.warming = False
            log(f"rozgrzewka gotowa: {sorted(k * 5 for k in self.warm)} s")

    def _load(self, repo: str, device: str, compile_: bool):
        import torch
        from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor
        if self.repo == repo and self.model is not None:
            return
        self.gen += 1
        self.warm = set()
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
        # pierwszy generate() budzi kernele ~10 s — niech to zje ładowanie, a nie pierwsze zdanie
        self._run(np.zeros(SR, np.float32), "pl", "verbatim", False)
        log(f"{repo} na {dev} ({time.perf_counter() - t0:.1f} s)")
        self.compiled = False
        if compile_ and dev == "cuda":
            try:
                import torch._dynamo
                import triton  # noqa: F401 — bez tritona torch.compile nie ruszy
                torch._dynamo.config.cache_size_limit = 64
                torch._dynamo.config.recompile_limit = 64
                self.compiled = True
            except Exception as e:
                self.compiled = False
                log(f"bez kompilacji (wolniej): {e!r}"[:300])

    def bucket(self, y: np.ndarray) -> int | None:
        """Kubełek dla szybkiej ścieżki albo None, gdy zdanie ma iść bez kompilacji."""
        if not self.compiled or len(y) > COMPILED_MAX:
            return None
        return max(1, int(np.ceil(len(y) / BUCKET)))

    def _run(self, y: np.ndarray, lang: str, mode: str, static: bool) -> tuple[str, float]:
        import torch
        gk = {}
        if static:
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
        self.gpu.last = time.monotonic()   # rozgrzewka nie wskakuje między zdania rozmowy
        b = self.bucket(y)
        # decyzja w wątku GPU: kubełek mógł się rozgrzać, kiedy zdanie czekało w kolejce
        return self.gpu.submit(lambda: self._transcribe(y, lang, mode, b is not None and b in self.warm)).result()

    def _transcribe(self, y: np.ndarray, lang: str, mode: str, static: bool) -> dict:
        if self.model is None:
            raise RuntimeError("brak załadowanego modelu")
        t = time.perf_counter()
        text, lp = self._run(y, lang, mode, static)
        self.gpu.last = time.monotonic()   # cisza liczy się od końca zdania, nie od początku
        return {"text": text, "lp": round(lp, 3), "ms": round((time.perf_counter() - t) * 1000), "fast": static}

    def health(self) -> dict:
        vram = None
        if self.device == "cuda":
            import torch
            vram = round(torch.cuda.memory_reserved() / 2**30, 2)
        return {"ready": self.model is not None, "repo": self.repo, "device": self.device, "compiled": self.compiled, "vram_gb": vram,
                "warming": self.warming, "warm": len(self.warm), "warm_total": len(WARM_ORDER) if self.compiled else 0}


def watch_parent(pid: int):
    """Sierota trzymałaby VRAM do restartu komputera — wychodzimy, gdy asystent zniknie (też po kill -9)."""
    if sys.platform == "win32":
        import ctypes
        k = ctypes.windll.kernel32
        h = k.OpenProcess(0x00100000, False, pid)   # SYNCHRONIZE
        if not h:
            os._exit(0)
        k.WaitForSingleObject(h, 0xFFFFFFFF)
    else:
        while True:
            try:
                os.kill(pid, 0)
            except OSError:
                break
            time.sleep(2)
    log(f"asystent (pid {pid}) zniknął — kończę")
    os._exit(0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=47803)
    ap.add_argument("--no-compile", action="store_true")
    ap.add_argument("--parent", type=int, default=0, help="PID asystenta — gdy padnie, serwer kończy się razem z nim")
    a = ap.parse_args()
    if a.parent:
        threading.Thread(target=watch_parent, args=(a.parent,), daemon=True, name="parent").start()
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
                return self.reply(200, M.health())
            if urlparse(self.path).path == "/stack":   # diagnostyka: co robi każdy wątek
                import traceback
                return self.reply(200, {str(t): "".join(traceback.format_stack(f)[-12:])
                                        for t, f in sys._current_frames().items()})
            self.reply(404, {"error": "?"})

        def do_POST(self):
            u = urlparse(self.path)
            body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
            try:
                if u.path == "/load":
                    j = json.loads(body or b"{}")
                    M.load(j["repo"], j.get("device", "auto"), not a.no_compile)
                    return self.reply(200, M.health())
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
    log(f"asr_server na 127.0.0.1:{a.port}" + (" (bez kompilacji)" if a.no_compile else ""))
    srv.serve_forever()


if __name__ == "__main__":
    main()
