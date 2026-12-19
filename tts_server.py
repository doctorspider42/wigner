"""Serwer syntezy mowy (polski) — osobny proces z osobnym venvem, gada z asystentem po HTTP.

Silniki:
  supertonic (domyślny) — Supertonic 3 (99M, ONNX). 385 MB modelu, na RTX 2070 ~0,5 s na zdanie
                          (RTF ~0,05), start ~7 s. Głosy M1–M5, F1–F5, bez klonowania.
                          Wagi: BigScience OpenRAIL-M (ograniczenia użycia — patrz README).
  onnx  — Chatterbox Multilingual w ONNX Runtime, polskie wagi Folx + nasze Q4 (tts_onnx.py).
          ~1,2 GB VRAM, RTF ~1,4, start na CUDA ~3 min. Umie klonować głos (--voice).
  torch — oryginalny pakiet chatterbox-tts, T3 w fp16. ~2-3 GB VRAM, RTF ~4,5.

Chatterbox pinuje torch 2.6 / numpy<2, a asystent żyje na nowszych — stąd osobny venv.

  .venv-tts\\Scripts\\python tts_server.py                     # Supertonic, głos M1
  .venv-tts\\Scripts\\python tts_server.py --style F3          # inny głos (M1–M5, F1–F5)
  .venv-tts\\Scripts\\python tts_server.py --engine onnx --voice glos.wav   # Chatterbox + klon głosu

API:
  GET  /health               -> {"ok": true, "device": "cuda", "sr": 24000, ...}
  POST /tts {"text": "..."}  -> surowe PCM float32 mono; nagłówek X-Sample-Rate
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy as np

sys.stdout.reconfigure(encoding="utf-8")


def log(msg: str):
    print(f"{time.strftime('%H:%M:%S')} 🗣️ {msg}", flush=True)


class ExclusiveServer(ThreadingHTTPServer):
    """HTTPServer domyślnie ustawia SO_REUSEADDR, a na Windows to pozwala DRUGIEMU serwerowi
    podpiąć się pod ten sam port. Chcemy błędu, a nie dwóch serwerów."""
    allow_reuse_address = False
    daemon_threads = True

    def server_bind(self):
        import socket
        if sys.platform == "win32":
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        super().server_bind()


class SupertonicEngine:
    """Supertonic 3 (Supertone, ONNX). SDK domyślnie bierze tylko CPU — dopinamy CUDA."""

    STYLES = ["M1", "M2", "M3", "M4", "M5", "F1", "F2", "F3", "F4", "F5"]
    QUOTES = str.maketrans({ch: '"' for ch in "„“”«»"})

    def __init__(self, device: str, style: str, steps: int, speed: float):
        import os
        from pathlib import Path
        # model w projekcie (models/ jest w .gitignore), nie w profilu użytkownika
        os.environ.setdefault("SUPERTONIC_CACHE_DIR", str(Path(__file__).parent / "models" / "supertonic3"))
        import torch  # DLL-e CUDA 12 / cuDNN 9 dla onnxruntime-gpu
        import supertonic.config as cfg
        import supertonic.loader as loader
        gpu = device == "cuda" or (device == "auto" and torch.cuda.is_available())
        prov = ["CUDAExecutionProvider", "CPUExecutionProvider"] if gpu else ["CPUExecutionProvider"]
        cfg.DEFAULT_ONNX_PROVIDERS = loader.DEFAULT_ONNX_PROVIDERS = prov
        from supertonic import TTS
        t0 = time.perf_counter()
        self.tts = TTS(model="supertonic-3", auto_download=True)
        self.device = "cuda" if self.tts.model.vocoder_ort.get_providers()[0].startswith("CUDA") else "cpu"
        self.sr = self.tts.sample_rate
        self.steps, self.speed = steps, speed
        self.lock = threading.Lock()
        self.set_style(style)
        # rozgrzewka: pierwsze przebiegi na CUDA stroją kernele (~2 s), niech to nie trafi w pierwszą odpowiedź
        for _ in range(2):
            self.say("Rozgrzewka syntezatora.")
        log(f"Supertonic 3 na {self.device}, głos {self.style_name}, {time.perf_counter() - t0:.1f} s")

    def set_style(self, name: str):
        if name not in self.STYLES:
            raise ValueError(f"nie ma głosu {name!r}; są: {', '.join(self.STYLES)}")
        self.style = self.tts.get_voice_style(voice_name=name)
        self.style_name = name

    def say(self, text: str, steps: int | None = None) -> np.ndarray:
        """`steps` na zapytanie: pierwsze zdanie odpowiedzi szybciej (5), reszta w pełnej jakości."""
        with self.lock:
            wav, _ = self.tts.synthesize(text.translate(self.QUOTES), voice_style=self.style, lang="pl",
                                         total_steps=int(steps or self.steps), speed=self.speed)
        return np.asarray(wav, dtype=np.float32).squeeze()

    def info(self) -> dict:
        return {"ok": True, "engine": "supertonic", "device": self.device, "sr": self.sr, "voice": self.style_name,
                "voices": self.STYLES, "steps": self.steps, "speed": self.speed}


class OnnxEngine:
    """Chatterbox w ONNX Runtime (tts_onnx.py): Q4 modelu językowego, KV cache trzymany na GPU."""

    def __init__(self, device: str, voice: str | None, exaggeration: float, lm: str):
        import torch  # tylko po DLL-e CUDA/cuDNN dla onnxruntime-gpu
        from tts_onnx import ChatterboxOnnx
        gpu = device == "cuda" or (device == "auto" and torch.cuda.is_available())
        prov = ["CUDAExecutionProvider", "CPUExecutionProvider"] if gpu else ["CPUExecutionProvider"]
        self.model = ChatterboxOnnx(lm=lm, providers=prov, voice=voice, exaggeration=exaggeration)
        self.device = "cuda" if self.model.decoder.get_providers()[0].startswith("CUDA") else "cpu"
        self.sr = 24000
        self.voice = voice
        self.lm = lm
        self.lock = threading.Lock()

    def say(self, text: str) -> np.ndarray:
        with self.lock:
            return self.model.generate(text)

    def info(self) -> dict:
        return {"ok": True, "engine": "onnx", "lm": self.lm, "device": self.device, "providers": self.model.devices,
                "sr": self.sr, "voice": self.voice or "wbudowany"}


class TorchEngine:
    def __init__(self, device: str, voice: str | None, exaggeration: float, cfg_weight: float, half: bool):
        import torch
        from chatterbox.mtl_tts import ChatterboxMultilingualTTS
        if device == "auto":
            device = "cuda" if torch.cuda.is_available() else "cpu"
        t0 = time.perf_counter()
        try:
            self.model = ChatterboxMultilingualTTS.from_pretrained(device=torch.device(device))
        except torch.OutOfMemoryError:
            if device != "cuda":
                raise
            log("brak VRAM na GPU — lecę na CPU (będzie wolniej)")
            torch.cuda.empty_cache()
            device = "cpu"
            self.model = ChatterboxMultilingualTTS.from_pretrained(device=torch.device("cpu"))
        self.device = device
        # fp16 dla T3 (500M, autoregresja) — połowa VRAM; na 8 GB dzielonych z Whisperem to być albo nie być
        self.half = half and device == "cuda"
        if self.half:
            self.model.t3.to(torch.float16)
            torch.cuda.empty_cache()
        self.exaggeration = exaggeration
        self.cfg_weight = cfg_weight
        if voice:
            self.model.prepare_conditionals(voice, exaggeration=exaggeration)
        self._cast_conds()
        self.voice = voice
        self.lock = threading.Lock()  # jeden model, jedna synteza naraz
        self.sr = self.model.sr
        vram = torch.cuda.memory_allocated() / 2**20 if device == "cuda" else 0
        log(f"Chatterbox Multilingual na {device}{' fp16' if self.half else ''}, {time.perf_counter() - t0:.1f} s, VRAM {vram:.0f} MiB")

    def _cast_conds(self):
        import torch
        if not self.half or self.model.conds is None:
            return
        c = self.model.conds.t3
        for k, v in vars(c).items():
            if torch.is_tensor(v) and v.is_floating_point():
                setattr(c, k, v.to(torch.float16))

    def say(self, text: str) -> np.ndarray:
        import torch
        with self.lock, torch.inference_mode():
            wav = self.model.generate(text, language_id="pl", exaggeration=self.exaggeration,
                                      cfg_weight=self.cfg_weight)
        return wav.squeeze().detach().cpu().numpy().astype(np.float32)

    def info(self) -> dict:
        import torch
        d = {"ok": True, "engine": "torch", "device": self.device, "fp16": self.half, "sr": self.model.sr, "voice": self.voice or "wbudowany"}
        if self.device == "cuda":
            d["vram_mib"] = round(torch.cuda.memory_allocated() / 2**20)
            d["vram_peak_mib"] = round(torch.cuda.max_memory_allocated() / 2**20)
        return d


ENGINE_PREF = Path(__file__).resolve().parent / "data" / "tts-engine.json"
MENU_ENGINES = ("supertonic", "phonon")


def load_engine(name, a, token=None):
    if name == "phonon":
        from phonon import RoutedPhonon
        from remote_audio import host_for
        device = a.phonon_device or a.device
        host = host_for("phonon")
        return RoutedPhonon(host, token, device=device)
    if name == "supertonic":
        return SupertonicEngine(a.device, a.style, a.steps, a.speed)
    if name == "onnx":
        return OnnxEngine(a.device, a.voice, a.exaggeration, a.lm)
    return TorchEngine(a.device, a.voice, a.exaggeration, a.cfg_weight, half=not a.fp32)


class EngineSelection:
    def __init__(self, engine, args):
        self.active = engine
        self.args = args
        self.lock = threading.Lock()
        self.loading = None
        self.error = None

    def set_phonon_host(self, host):
        engine = self.active
        if hasattr(engine, "set_host"):
            engine.set_host(host)

    def info(self):
        with self.lock:
            return dict(self.active.info(), engines=MENU_ENGINES, loading=self.loading, engine_error=self.error)

    def select(self, name, token=None):
        if name not in MENU_ENGINES:
            raise ValueError("Nieznany syntezator")
        if token is not None and (name != "phonon" or not isinstance(token, str)
                                  or not token.startswith("hf_") or not token.isascii()
                                  or not token[3:].isalnum()):
            raise ValueError("Podaj osobisty token Hugging Face zaczynający się od hf_.")
        with self.lock:
            if self.loading:
                raise ValueError("Trwa już zmiana syntezatora")
            if name == self.active.info()["engine"] and not self.error:
                return
            self.loading, self.error = name, None
        threading.Thread(target=self._load, args=(name, token), daemon=True).start()

    def _load(self, name, token):
        candidate = None
        try:
            candidate = load_engine(name, self.args, token)
            ENGINE_PREF.parent.mkdir(parents=True, exist_ok=True)
            temp = ENGINE_PREF.with_suffix(".tmp")
            temp.write_text(json.dumps(name), encoding="utf-8")
            temp.replace(ENGINE_PREF)
            with self.lock:
                previous, self.active = self.active, candidate
            if hasattr(previous, "close"):
                previous.close()
        except Exception as exc:
            if candidate is not self.active and hasattr(candidate, "close"):
                candidate.close()
            message = str(exc).replace(token, "[ukryty]") if token else str(exc)
            with self.lock:
                self.error = message
            log(f"Zmiana syntezatora: {message}")
        finally:
            with self.lock:
                self.loading = None


def make_handler(selection):
    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):  # cicho
            pass

        def _json(self, code: int, obj: dict):
            body = json.dumps(obj, ensure_ascii=False).encode()
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if self.path == "/health":
                self._json(200, selection.info())
            else:
                self._json(404, {"error": "nie ma"})

        def do_POST(self):
            if self.path == "/engine":
                try:
                    req = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))
                    selection.select(req["engine"], req.get("token"))
                    return self._json(202, selection.info())
                except (KeyError, ValueError) as exc:
                    return self._json(400, {"error": str(exc)})
            engine = selection.active  # jedno żądanie używa jednego modelu, nawet podczas przełączania
            if self.path == "/voice":  # {"style": "F3", "speed": 1.1, "steps": 8} — wszystko opcjonalne, w locie
                try:
                    req = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))
                    if not hasattr(engine, "set_style"):
                        raise ValueError("ten silnik nie ma wbudowanych głosów")
                    with engine.lock:
                        if req.get("style"):
                            engine.set_style(str(req["style"]))
                        if req.get("speed") is not None:
                            sp = float(req["speed"])
                            if not 0.7 <= sp <= 2.0:
                                raise ValueError("tempo 0,7–2,0")
                            engine.speed = sp
                        if req.get("steps") is not None:
                            st = int(req["steps"])
                            if not 2 <= st <= 16:
                                raise ValueError("kroki 2–16")
                            engine.steps = st
                    log(f"głos -> {engine.style_name}")
                    return self._json(200, selection.info())
                except Exception as e:
                    return self._json(400, {"error": str(e)})
            if self.path != "/tts":
                return self._json(404, {"error": "nie ma"})
            try:
                req = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))
                text = str(req["text"]).strip()
                if not text:
                    raise ValueError("pusty tekst")
                t0 = time.perf_counter()
                steps = req.get("steps")
                pcm = engine.say(text, steps) if steps and isinstance(engine, SupertonicEngine) else engine.say(text)
                dt = time.perf_counter() - t0
                dur = len(pcm) / engine.sr
                log(f"{dur:.1f} s audio w {dt:.1f} s (RTF {dt / max(dur, 1e-3):.2f}): {text[:60]}")
            except Exception as e:
                log(f"błąd: {e}")
                return self._json(500, {"error": str(e)})
            body = pcm.tobytes()
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("X-Sample-Rate", str(engine.sr))
            self.send_header("X-Synth-Seconds", f"{dt:.3f}")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    return H


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=47801)
    ap.add_argument("--engine", choices=[*MENU_ENGINES, "onnx", "torch"])
    ap.add_argument("--style", default="M1", help="Supertonic: głos M1–M5 / F1–F5")
    ap.add_argument("--steps", type=int, default=8, help="Supertonic: kroki syntezy 5–12 (więcej = lepiej, wolniej)")
    ap.add_argument("--speed", type=float, default=1.05, help="Supertonic: tempo mowy 0,7–2,0")
    ap.add_argument("--lm", default="language_model_q4.onnx", help="ONNX: plik modelu językowego (q4 / fp32)")
    ap.add_argument("--device", default="auto", choices=["auto", "cuda", "cpu"])
    ap.add_argument("--phonon-device", choices=["auto", "cuda", "cpu"])
    ap.add_argument("--voice", help="WAV do sklonowania głosu (~10 s, najlepiej po polsku)")
    ap.add_argument("--exaggeration", type=float, default=0.5, help="ekspresja 0..1+")
    ap.add_argument("--cfg-weight", type=float, default=0.5, help="0 = mniej akcentu z próbki głosu")
    ap.add_argument("--fp32", action="store_true", help="bez fp16 na GPU (więcej VRAM)")
    ap.add_argument("--bench", help="tylko zsyntetyzuj ten tekst, zmierz i wyjdź")
    a = ap.parse_args()
    name = a.engine or "supertonic"
    if not a.engine and ENGINE_PREF.is_file():
        try:
            saved = json.loads(ENGINE_PREF.read_text(encoding="utf-8"))
            if saved in MENU_ENGINES:
                name = saved
        except (ValueError, OSError) as exc:
            log(f"Nie udało się odczytać wyboru syntezatora: {exc}")
    try:
        selection = EngineSelection(load_engine(name, a), a)
    except Exception as exc:
        if a.engine or name == "supertonic":
            raise
        selection = EngineSelection(load_engine("supertonic", a), a)
        selection.error = f"Nie udało się przywrócić {name}: {exc}"
        log(selection.error)
    engine = selection.active
    if a.bench:
        for i in range(2):  # pierwszy przebieg rozgrzewa
            t0 = time.perf_counter()
            pcm = engine.say(a.bench)
            dt = time.perf_counter() - t0
            log(f"bench #{i}: {len(pcm) / engine.sr:.1f} s audio w {dt:.1f} s")
        log(json.dumps(engine.info(), ensure_ascii=False))
        return
    try:
        srv = ExclusiveServer(("127.0.0.1", a.port), make_handler(selection))
    except OSError as e:
        raise SystemExit(f"Port {a.port} zajęty ({e}) — serwer TTS już chodzi?")
    from remote_audio import watch
    watch("phonon", selection.set_phonon_host)
    log(f"Słucham na 127.0.0.1:{a.port}")
    srv.serve_forever()


if __name__ == "__main__":
    main()
