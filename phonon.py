"""Polski Phonon Q8. Osobny proces CUDA FP16 z rezerwą na CPU."""
import json
import os
from pathlib import Path
import subprocess
import threading
import weakref

import numpy as np

ROOT = Path(__file__).resolve().parent
REPO = "gradium/phonon-40m-pl"
REVISION = "e8c97ceb00e15e1273849ed1e2114c0950409baf"
FILES = ("config.json", "tokenizer.json", "default-voice.safetensors", "model.q8.gguf")
VOICE_REVISION = "bedb08b99d9e5470eb17fc0005b0049c7e54f748"
VOICES = {
    "Domyślny": "default",
    "Karolina": "AdkkAibS2NuBXIoo",
    "Marta": "wzz1LszeW9kOSsYy",
    "Natalia": "3cGDqxECSIwbbKst",
    "Paweł": "HRhovt10DHZWtLT9",
    "Łukasz": "0Pak5sD3E4uyVSpb",
    "Michał": "1JsurIoznDCTSXrT",
}


def model_dir(token=None):
    import httpx
    from huggingface_hub import hf_hub_download
    from huggingface_hub.errors import HfHubHTTPError

    directory = ROOT / "models" / "phonon-40m-pl" / REVISION
    for name in FILES:
        if not (directory / name).is_file():
            try:
                hf_hub_download(REPO, name, revision=REVISION, local_dir=directory, token=token)
            except HfHubHTTPError as exc:
                if exc.response is not None and exc.response.status_code in (401, 403):
                    raise RuntimeError(
                        f"Brak dostępu do huggingface.co/{REPO}. Zaakceptuj warunki i podaj token "
                        "tego samego konta z dostępem do odczytu modelu."
                    ) from None
                raise RuntimeError(f"Hugging Face nie udostępnił pliku {name}. Spróbuj ponownie.") from None
    for voice_id in VOICES.values():
        name = f"voices/{voice_id}.safetensors"
        if voice_id == "default" or (directory / name).is_file():
            continue
        try:
            hf_hub_download("gradium/phonon-voices", name, revision=VOICE_REVISION,
                            local_dir=directory, token=False, etag_timeout=4)
        except (OSError, HfHubHTTPError, httpx.HTTPError) as exc:
            print(f"Katalog głosów niedostępny ({type(exc).__name__}), korzystam z lokalnych.", flush=True)
            break
    return directory


class PhononEngine:
    def __init__(self, token=None, device="auto", *, node=False):
        self.directory = ROOT / "phonon" if node else model_dir(token)
        self.lock = threading.Lock()
        self.style_name = "Domyślny"
        self.fallback = None
        if node:
            self._start(ROOT / "wigner-phonon-sm52.exe", "cuda")
            if self.sr != 24000 or set(self.voices) != set(VOICES):
                raise RuntimeError("Niepełny zestaw głosów Phonona")
            self._say("Gotowe.")
            return
        gpu = ROOT / "data/phonon-cuda/wigner-phonon-cuda.exe"
        if device != "cpu" and (gpu.is_file() or device == "cuda"):
            try:
                self._start(gpu, "cuda")
                self._say("Gotowe.")  # sprawdź też dekoder przed przejęciem ruchu
                return
            except (OSError, RuntimeError, ValueError, TypeError) as exc:
                self._fallback(exc)
                return
        self._cpu()

    def _cpu(self):
        binary = ROOT / "ui/target/release/wigner-phonon.exe"
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        source = ROOT / "ui/crates/wigner-phonon/src/main.rs"
        if not binary.is_file() or (source.is_file() and source.stat().st_mtime > binary.stat().st_mtime):
            subprocess.run(["cargo", "build", "--locked", "--release", "-p", "wigner-phonon"],
                           cwd=ROOT / "ui", check=True, creationflags=flags, stdout=subprocess.DEVNULL)
        self._start(binary, "cpu")

    def _start(self, binary, device):
        env = os.environ.copy()
        if device == "cpu":
            env.setdefault("RAYON_NUM_THREADS", "4")
        if device == "cuda":
            # DLL-e cuBLAS i cuRAND dostarcza torch. Zmieniamy PATH tylko procesowi syntezatora.
            paths = [str(ROOT / v / "Lib/site-packages/torch/lib") for v in (".venv-tts", ".venv-asr")]
            env["PATH"] = os.pathsep.join([*paths, env.get("PATH", "")])
        self.worker = subprocess.Popen([binary, self.directory, device], stdin=subprocess.PIPE,
                                       stdout=subprocess.PIPE, env=env,
                                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.cleanup = weakref.finalize(self, self.worker.stdin.close)
        header = self.worker.stdout.readline()
        if not header:
            raise RuntimeError("Phonon nie wczytał modelu. Szczegóły w data/tts_server.err.")
        self.sr, registered, *backend = json.loads(header)
        if device == "cuda" and not (backend and backend[0].startswith("CUDA")):
            raise RuntimeError("Proces nie potwierdził CUDA")
        self.device = device
        self.voices = [name for name, key in VOICES.items() if key in registered]
        if self.style_name not in self.voices:
            self.style_name = self.voices[0]

    def _fallback(self, exc):
        self.fallback = str(exc)
        print(f"Phonon CUDA → CPU: {exc}", flush=True)
        self.close()
        self._cpu()

    def close(self):
        if hasattr(self, "worker"):
            try:
                self.cleanup()
            except OSError:
                pass
            if self.worker.poll() is None:
                self.worker.terminate()
            self.worker.wait(timeout=5)

    def set_style(self, name):
        if name not in self.voices:
            raise ValueError("Nieznany głos Phonona")
        self.style_name = name

    def say(self, text):
        with self.lock:
            try:
                return self._say(text)
            except (OSError, RuntimeError, ValueError) as exc:
                if self.device != "cuda":
                    raise
                self._fallback(exc)
                return self._say(text)

    def _say(self, text):
        self.worker.stdin.write(json.dumps([text, VOICES[self.style_name]]).encode("ascii") + b"\n")
        self.worker.stdin.flush()
        header = self.worker.stdout.readline()
        if not header:
            raise RuntimeError("Proces Phonona zakończył pracę.")
        size = json.loads(header)
        if not isinstance(size, int) or size <= 0 or size % 4:
            raise RuntimeError(str(size))
        pcm = self.worker.stdout.read(size)
        if len(pcm) != size:
            raise RuntimeError("Phonon zwrócił niepełne audio.")
        samples = np.frombuffer(pcm, dtype="<f4")
        if not np.isfinite(samples).all():
            raise RuntimeError("Nieprawidłowe próbki audio")
        return samples

    def info(self):
        return {"ok": True, "engine": "phonon", "device": self.device, "sr": self.sr, "fallback": self.fallback,
                "voice": self.style_name, "voices": self.voices}


class RoutedPhonon:
    """Głos jest częścią każdego żądania, więc po przełączeniu pozostaje ten sam."""

    def __init__(self, host, token=None, device="auto"):
        from remote_audio import AudioLink
        # Gotowy proces CPU pozwala przejąć zdanie nawet przy całkowicie zajętej karcie.
        self.device = device
        self.closed = False
        self.local = PhononEngine(token, device="cpu" if host else device)
        self.lock = threading.Lock()
        self.style_name = self.local.style_name
        self.sr, self.voices = self.local.sr, self.local.voices
        self.link = AudioLink(host, "phonon")
        self.link.start()

    def close(self):
        with self.lock:
            self.closed = True
            self.link.close()
            self.local.close()

    def set_host(self, host):
        from remote_audio import AudioLink
        if self.closed or host == self.link.host:
            return
        # Po wybraniu PC od razu użyj rezerwy. Rozgrzewanie lokalnej karty
        # może potrwać, nie wysyłaj w tym czasie nowych zdań przez SSH.
        with self.lock:
            if self.closed:
                return
            self.link.close()
            self.link = AudioLink(host, "phonon")
            self.link.start()
        device = "cpu" if host else self.device
        if device != self.local.device:
            candidate = PhononEngine(device=device)
            with self.lock:
                if self.closed or self.link.host != host:
                    candidate.close()
                    return
                previous, self.local = self.local, candidate
                previous.close()

    def set_style(self, name):
        if name not in self.voices:
            raise ValueError("Nieznany głos Phonona")
        self.style_name = name

    def say(self, text):
        with self.lock:
            proc = self.link.session
            if proc:
                try:
                    reply, raw = self.link.request(proc, {"voice": self.style_name, "text": text},
                                                   timeout=min(90, 2.5 + len(text) * 0.06))
                    samples = np.frombuffer(raw, dtype="<f4")
                    if reply.get("sr") != self.sr or not samples.size or not np.isfinite(samples).all():
                        raise ValueError("Błędny dźwięk")
                    return samples
                except Exception as exc:
                    self.link.fail(proc, exc)
            if self.local.worker.poll() is not None:
                self.local.close()
                self.local = PhononEngine(device="cpu" if self.link.host else self.device)
            self.local.set_style(self.style_name)
            return self.local.say(text)

    def info(self):
        link = self.link
        remote = link.session is not None
        return dict(ok=True, engine="phonon", sr=self.sr, voices=self.voices, voice=self.style_name,
                    device="cuda" if remote else self.local.device,
                    remote_host=link.host if remote else None, remote_error=link.error,
                    fallback=self.local.fallback)
