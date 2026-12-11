"""Polski Phonon Q8. Proces Rust trzyma model na CPU między zdaniami."""
import json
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
    def __init__(self, token=None):
        directory = model_dir(token)
        binary = ROOT / "ui/target/release/wigner-phonon.exe"
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        source = ROOT / "ui/crates/wigner-phonon/src/main.rs"
        if not binary.is_file() or (source.is_file() and source.stat().st_mtime > binary.stat().st_mtime):
            subprocess.run(["cargo", "build", "--locked", "--release", "-p", "wigner-phonon"],
                           cwd=ROOT / "ui", check=True, creationflags=flags, stdout=subprocess.DEVNULL)
        self.worker = subprocess.Popen([binary, directory], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                       creationflags=flags)
        self.lock = threading.Lock()
        weakref.finalize(self, self.worker.stdin.close)  # EOF kończy proces po ostatnim zapytaniu
        header = self.worker.stdout.readline()
        if not header:
            raise RuntimeError("Phonon nie wczytał modelu. Szczegóły w data/tts_server.err.")
        self.sr, registered = json.loads(header)
        self.voices = [name for name, key in VOICES.items() if key in registered]
        self.style_name = self.voices[0]

    def set_style(self, name):
        if name not in self.voices:
            raise ValueError("Nieznany głos Phonona")
        self.style_name = name

    def say(self, text):
        with self.lock:
            self.worker.stdin.write(json.dumps([text, VOICES[self.style_name]]).encode("ascii") + b"\n")
            self.worker.stdin.flush()
            header = self.worker.stdout.readline()
            if not header:
                raise RuntimeError("Proces Phonona zakończył pracę.")
            size = json.loads(header)
            if not isinstance(size, int):
                raise RuntimeError(str(size))
            pcm = self.worker.stdout.read(size)
            if len(pcm) != size or size == 0:
                raise RuntimeError("Phonon zwrócił niepełne audio.")
            return np.frombuffer(pcm, dtype="<f4")

    def info(self):
        return {"ok": True, "engine": "phonon", "device": "cpu", "sr": self.sr,
                "voice": self.style_name, "voices": self.voices}
