"""Serwer diaryzacji (kto mówi) — NVIDIA Nemotron 3 Diarization, strumieniowo, osobny proces i venv.

Asystent wysyła tu każdy segment mowy z VAD (ten sam, który idzie do Whispera). Serwer skleja je w jeden
ciągły strumień (z ciszą między segmentami) i karmi nim model kawałek po kawałku, z pamięcią mówców
(speaker cache) między wywołaniami. Dzięki temu numer głosu jest stały przez całe życie serwera:
„głos 2” za godzinę to dalej ten sam człowiek. Model rozróżnia do 8 osób, w kolejności pojawienia się.

Torch + transformers z gita gryzą się z resztą asystenta — stąd osobny venv:

  py -3.12 -m venv .venv-diar
  .venv-diar\\Scripts\\pip install torch --index-url https://download.pytorch.org/whl/cu126
  .venv-diar\\Scripts\\pip install git+https://github.com/huggingface/transformers accelerate numpy
  .venv-diar\\Scripts\\python diar_server.py

API:
  GET  /health                 -> {"ok": true, "epoch": "...", "device": "cuda", "latency_ms": 1040, ...}
  POST /diarize  (PCM float32 mono 16 kHz)
                               -> {"epoch": "...", "turns": [[start_s, end_s, slot], ...], "ms": 42}
  POST /reset                  -> nowa epoka: zapomina wszystkie głosy

Wagi: nvidia/Nemotron-3-Diarization, licencja OpenMDW 1.1 (komercyjnie dozwolone).
"""
from __future__ import annotations

import argparse
import json
import sys
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy as np

sys.stdout.reconfigure(encoding="utf-8")

SR = 16000
MODEL_ID = "nvidia/Nemotron-3-Diarization"
GAP_S = 0.3          # cisza wstawiana między segmentami (granica wypowiedzi)
THRESHOLD = 0.5      # aktywność mówcy w ramce
MIN_SEG_S = 0.25     # krótsze wysepki mowy jednego głosu to szum
KEEP_S = 30.0        # tyle strumienia trzymamy w pamięci (kontekst STFT / nachodzenie kawałków)


def log(msg: str):
    print(f"{time.strftime('%H:%M:%S')} 👥 {msg}", flush=True)


class ExclusiveServer(ThreadingHTTPServer):
    allow_reuse_address = False
    daemon_threads = True

    def server_bind(self):
        import socket
        if sys.platform == "win32":
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        super().server_bind()


class Diarizer:
    """Strumień = segmenty mowy sklejone z ciszą. Kawałki dla modelu wycinamy wg procesora (pierwszy jest
    dłuższy, potem stały krok + podgląd w przód), wyniki ramek (10 ms) zbieramy w globalnej osi czasu."""

    def __init__(self, device: str, mode: str, fp16: bool = False,
                 memory_path: Path | None = Path(__file__).resolve().parent / "data" / "speaker-cache.pt",
                 model_path=MODEL_ID):
        import torch
        from transformers import AutoModelForAudioFrameClassification, AutoProcessor
        self.torch = torch
        t0 = time.perf_counter()
        self.device = "cuda" if device == "auto" and torch.cuda.is_available() else ("cpu" if device == "auto" else device)
        self.processor = AutoProcessor.from_pretrained(model_path)
        self.processor.set_streaming_mode(mode)
        self.mode = mode
        dtype = torch.float16 if fp16 and self.device == "cuda" else torch.float32
        self.model = AutoModelForAudioFrameClassification.from_pretrained(model_path, dtype=dtype).to(self.device).eval()
        self.lock = threading.RLock()
        self.worker = ThreadPoolExecutor(max_workers=1, thread_name_prefix="diar")
        self.memory_path = memory_path
        self.reset()
        log(f"{MODEL_ID} na {self.device}/{str(dtype).split('.')[-1]}, tryb {mode} ({self.processor.streaming_latency_ms} ms), "
            f"załadowany w {time.perf_counter() - t0:.1f} s")
        self.diarize(np.zeros(SR, np.float32), remember=False)
        self.cache_type = type(self.cache)
        self.reset()
        if memory_path and memory_path.exists():
            try:
                state = torch.load(memory_path, map_location="cpu", weights_only=True)
                if state["model"] != MODEL_ID or state["mode"] != mode:
                    raise ValueError("zmiana modelu lub trybu")
                self.epoch, self.cache = state["epoch"], self.restore_cache(state)
                log(f"wczytano pamięć głosów {self.epoch}")
            except Exception as e:
                log(f"nie udało się odtworzyć pamięci głosów: {e}")

    def restore_cache(self, state):
        cache = self.cache_type(self.model.config.streaming_config)
        cache.lazy_initialization(state["embeds"].to(device=self.device, dtype=self.model.dtype))
        for key in ("embeds", "probs", "fifo"):
            tensor = getattr(cache, key)
            if tensor.shape != state[key].shape:
                raise ValueError("Niezgodny rozmiar pamięci mówców")
            tensor.copy_(state[key])
        for key in ("num_cache_frames", "num_fifo_frames", "is_compressed"):
            setattr(cache, key, state[key])
        return cache

    def _save_memory(self):
        state = {key: getattr(self.cache, key) for key in
                 ("embeds", "probs", "fifo", "num_cache_frames", "num_fifo_frames", "is_compressed")}
        state.update(epoch=self.epoch, mode=self.mode, model=MODEL_ID)
        tmp = self.memory_path.with_suffix(".tmp")
        self.memory_path.parent.mkdir(parents=True, exist_ok=True)
        self.torch.save(state, tmp)
        tmp.replace(self.memory_path)

    def reset(self):
        self.epoch = uuid.uuid4().hex
        self.audio = np.zeros(0, np.float32)   # strumień od próbki `self.base`
        self.base = 0
        self.total = 0               # ile próbek strumienia już przyszło
        self.next_start = 0          # skąd (globalnie) wycinamy następny kawałek
        self.mel_idx = 0
        self.first = True
        self.cache = None
        self.frames: list[np.ndarray] = []   # prawdopodobieństwa (ramki × 8), od ramki `self.frame0`
        self.frame0 = 0              # globalny numer pierwszej ramki w `self.frames`
        self.frame_done = 0          # ile ramek wyniku mamy (globalnie)
        self.frame_s = None

    def _feed(self):
        """Przelicz wszystkie pełne kawałki, które już mamy w strumieniu."""
        p = self.processor
        while True:
            n = p.num_samples_first_audio_chunk if self.first else p.num_samples_per_audio_chunk
            if self.next_start + n > self.total:
                return
            chunk = self.audio[self.next_start - self.base:self.next_start - self.base + n]
            inputs = p(chunk, sampling_rate=SR, is_streaming=True, is_first_audio_chunk=self.first,
                       return_tensors="pt").to(self.device, dtype=self.model.dtype)
            with self.torch.inference_mode():
                out = self.model(**inputs, speaker_cache=self.cache)
            self.cache = out.speaker_cache
            # surowe logity, jedna ramka na 10 ms, tylko własne ramki kawałka (bez podglądu w przód)
            probs = out.logits[0].float().sigmoid().cpu().numpy()
            self.frames.append(probs)
            self.frame_done += len(probs)
            self.first = False
            self.mel_idx += p.num_mel_frames_per_step
            self.next_start = p.audio_chunk_start(self.mel_idx)

    def diarize(self, seg: np.ndarray, remember: bool = True) -> list[list]:
        """Model liczy zawsze ten sam, stały wątek. ThreadingHTTPServer obsługuje każde zapytanie w nowym wątku,
        a torch/CUDA zakłada stan per wątek (uchwyty cuBLAS/cuDNN, workspace), którego po śmierci wątku nie oddaje:
        ~7 MB na zapytanie, po kilku godzinach dziesiątki GB commitu."""
        return self.worker.submit(self._diarize, seg, remember).result()

    def _diarize(self, seg: np.ndarray, remember: bool) -> list[list]:
        with self.lock:
            gap = np.zeros(int(GAP_S * SR), np.float32) if self.total else np.zeros(0, np.float32)
            seg_start = self.total + len(gap)
            seg_end = seg_start + len(seg)
            self.audio = np.concatenate([self.audio, gap, seg])
            self.total += len(gap) + len(seg)
            self._feed()
            # dopchnij ciszą, aż wynik obejmie cały segment (kawałek + podgląd w przód)
            while self._covered_s() * SR < seg_end:
                pad = np.zeros(int(0.08 * SR), np.float32)
                self.audio = np.concatenate([self.audio, pad])
                self.total += len(pad)
                self._feed()
            turns = self._turns(seg_start / SR, seg_end / SR)
            self._trim()
            if remember and self.cache is not None and self.memory_path:
                try:
                    self._save_memory()
                except (OSError, RuntimeError) as e:
                    log(f"nie udało się zapisać pamięci głosów: {e}")
            return turns

    def _covered_s(self) -> float:
        if self.frame_s is None:
            self.frame_s = 0.01
        return self.frame_done * self.frame_s

    def _turns(self, t0: float, t1: float) -> list[list]:
        probs = np.concatenate(self.frames) if self.frames else np.zeros((0, 8))
        fs = self.frame_s
        a, b = int(t0 / fs) - self.frame0, min(len(probs), int(np.ceil(t1 / fs)) - self.frame0)
        win = probs[a:b]
        out = []
        for spk in range(win.shape[1] if len(win) else 0):
            act = win[:, spk] > THRESHOLD
            i = 0
            while i < len(act):
                if act[i]:
                    j = i
                    while j < len(act) and act[j]:
                        j += 1
                    if (j - i) * fs >= MIN_SEG_S:
                        out.append([round(i * fs, 2), round(j * fs, 2), spk])
                    i = j
                else:
                    i += 1
        out.sort()
        return out

    def _trim(self):
        """Stary dźwięk wyrzucamy (zostaje KEEP_S przed miejscem, skąd tniemy następny kawałek). Ramki wyniku
        sprzed końca strumienia też: następny segment zaczyna się dopiero za nim, starsze nikomu nie są potrzebne."""
        keep_from = max(self.base, self.next_start - int(KEEP_S * SR))
        if keep_from > self.base:
            self.audio = self.audio[keep_from - self.base:]
            self.base = keep_from
        drop = min(self.frame_done, int(self.total / SR / self.frame_s)) - self.frame0
        if drop > 0 and self.frames:
            self.frames = [np.concatenate(self.frames)[drop:]]
            self.frame0 += drop


def pack_cache(cache):
    from safetensors.torch import save
    if cache is None:
        return {}, b""
    meta = {key: getattr(cache, key) for key in ("num_cache_frames", "num_fifo_frames", "is_compressed")}
    return meta, save({key: getattr(cache, key).cpu().contiguous() for key in ("embeds", "probs", "fifo")})


def unpack_cache(meta, raw):
    from safetensors.torch import load
    state = load(raw)
    if set(state) != {"embeds", "probs", "fifo"} or type(meta["is_compressed"]) is not bool:
        raise ValueError("Błędna pamięć głosów")
    for key, tensor in (("num_cache_frames", "embeds"), ("num_fifo_frames", "fifo")):
        if type(meta[key]) is not int or not 0 <= meta[key] <= state[tensor].shape[1]:
            raise ValueError("Błędna liczba ramek")
    return dict(meta, **state)


class RoutedDiarizer(Diarizer):
    """Zapasowe wagi w RAM, na lokalnej karcie tylko podczas awarii. Stan utrwala PC."""

    def __init__(self, host, args):
        import torch
        torch.set_num_threads(min(4, torch.get_num_threads()))
        self.link = self.synced = None
        self.allow_cuda = args.device != "cpu"
        self.fp16 = not args.fp32
        super().__init__("cpu", args.mode, memory_path=args.memory)
        self.set_host(host)

    def set_host(self, host):
        from remote_audio import AudioLink
        with self.lock:
            if self.link:
                if self.link.host == host:
                    return
                self.link.close()
            self.synced = None
            self.link = AudioLink(host, "diar", lambda: self.worker.submit(self._park))
            self.link.start()

    def reset(self):
        super().reset()
        self.synced = None
        self.remote_samples = 0

    def _move(self, device):
        state = vars(self.cache) if self.cache is not None else None
        dtype = self.torch.float16 if device == "cuda" and self.fp16 else self.torch.float32
        self.model.to(device=device, dtype=dtype)
        self.device = device
        if state is not None:
            self.cache = self.restore_cache(state)

    def _park(self):
        with self.lock:
            if self.link.session and self.device == "cuda":
                self._move("cpu")
                self.torch.cuda.empty_cache()

    def _diarize(self, seg, remember):
        if self.link is None:  # rozgrzewka konstruktora
            return super()._diarize(seg, remember)
        with self.lock:
            proc = self.link.session
            if proc:
                try:
                    return self._remote(proc, seg, remember)
                except Exception as exc:
                    self.link.fail(proc, exc)
            self.synced = None
            if self.device == "cpu" and self.allow_cuda and self.torch.cuda.is_available():
                try:
                    self._move("cuda")
                except RuntimeError as exc:
                    log(f"Rezerwa na CPU: {exc}")
                    self._move("cpu")
            return super()._diarize(seg, remember)

    def _remote(self, proc, seg, remember):
        header = {"epoch": self.epoch}
        payload = seg.astype("<f4", copy=False).tobytes()
        if proc is not self.synced:
            meta, raw = pack_cache(self.cache)
            header.update(restore=meta, size=len(raw))
            payload = raw + payload
        # Pierwszy fragment wysyła też pamięć mówców w drugą stronę.
        timeout = (4 if proc is not self.synced else 2) + len(seg) / SR * 0.18
        result, raw = self.link.request(proc, header, payload, timeout=timeout)
        turns = result["turns"]
        if result["epoch"] != self.epoch or not isinstance(turns, list) or not all(
                0 <= s <= e <= len(seg) / SR + 0.02 and type(k) is int and 0 <= k < 8 for s, e, k in turns):
            raise ValueError("Niepoprawny wynik diaryzacji")
        if self.device == "cuda":
            self._park()
        cache = self.restore_cache(unpack_cache(result["cache"], raw))
        if proc is not self.synced:
            # Po zmianie maszyny nie wolno dopisać próbek do dawnego strumienia.
            epoch = self.epoch
            self.reset()
            self.epoch, self.synced = epoch, proc
        self.cache = cache
        self.remote_samples += len(seg)
        if remember:
            try:
                self._save_memory()
            except OSError as exc:
                log(f"Nie udało się zapisać pamięci głosów: {exc}")
        return turns


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=47802)
    ap.add_argument("--device", default="auto", choices=["auto", "cuda", "cpu"])
    ap.add_argument("--mode", default="low_latency", choices=["low_latency", "very_low_latency", "ultra_low_latency"],
                    help="dłuższy podgląd w przód = celniej; segment i tak liczymy po jego końcu, równolegle z Whisperem")
    ap.add_argument("--fp32", action="store_true", help="pełna precyzja na GPU (domyślnie fp16 — szybciej, mniej VRAM)")
    ap.add_argument("--memory", type=Path, default=Path(__file__).resolve().parent / "data" / "speaker-cache.pt",
                    help="plik pamięci głosów (druga instancja, np. do testów, niech ma własny)")
    args = ap.parse_args()
    from remote_audio import host_for, watch
    if args.mode == "low_latency":
        d = RoutedDiarizer(host_for("diar"), args)
        watch("diar", d.set_host)
    else:
        d = Diarizer(args.device, args.mode, fp16=not args.fp32, memory_path=args.memory)

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def _json(self, code: int, obj: dict):
            body = json.dumps(obj).encode()
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if self.path == "/health":
                remote = getattr(d, "link", None)
                active = bool(remote and remote.session)
                self._json(200, {"ok": True, "model": MODEL_ID, "device": "cuda" if active else d.device, "mode": d.mode,
                                 "remote_host": remote.host if active else None,
                                 "remote_error": remote.error if remote else None,
                                 "latency_ms": d.processor.streaming_latency_ms, "epoch": d.epoch,
                                 "stream_s": round((d.total + getattr(d, "remote_samples", 0)) / SR, 1),
                                 "vram_mb": round(d.torch.cuda.max_memory_reserved() / 2**20) if d.device == "cuda" else 0})
            else:
                self._json(404, {"error": "?"})

        def do_POST(self):
            n = int(self.headers.get("Content-Length") or 0)
            raw = self.rfile.read(n)
            try:
                if self.path == "/diarize":
                    seg = np.frombuffer(raw, dtype=np.float32)
                    t0 = time.perf_counter()
                    turns = d.diarize(seg)
                    ms = (time.perf_counter() - t0) * 1000
                    log(f"{len(seg) / SR:.1f} s → {[(s, e, k + 1) for s, e, k in turns]} ({ms:.0f} ms)")
                    self._json(200, {"epoch": d.epoch, "turns": turns, "ms": round(ms, 1)})
                elif self.path == "/reset":
                    with d.lock:
                        d.memory_path.unlink(missing_ok=True)
                        d.reset()
                    log(f"reset — nowa epoka {d.epoch}")
                    self._json(200, {"epoch": d.epoch})
                else:
                    self._json(404, {"error": "?"})
            except Exception as e:  # noqa: BLE001
                log(f"błąd: {type(e).__name__}: {e}")
                self._json(500, {"error": f"{type(e).__name__}: {e}"})

    srv = ExclusiveServer(("127.0.0.1", args.port), H)
    log(f"słucham na 127.0.0.1:{args.port}")
    srv.serve_forever()


if __name__ == "__main__":
    main()
