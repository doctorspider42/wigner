"""Węzeł Windows uruchamiany przez SSH. Nie otwiera portu i nie utrwala nagrań ani głosów."""
import os
import sys
import threading
import time
from pathlib import Path

from remote_audio import receive, send

ROOT = Path(__file__).resolve().parent
DISABLED = ROOT / "disabled"


def load_diar():
    import numpy as np
    import torch
    from diar_server import Diarizer, pack_cache, unpack_cache
    torch.set_num_threads(3)
    model = Diarizer("cuda", "low_latency", fp16=False, memory_path=None, model_path=ROOT / "nemotron")

    def run(header, body):
        if "restore" in header:
            model.reset()
            model.epoch = header["epoch"]
            n = header["size"]
            if n:
                model.cache = model.restore_cache(unpack_cache(header["restore"], body[:n]))
            body = body[n:]
        if header["epoch"] != model.epoch:
            raise ValueError("Niezgodna epoka")
        turns = model.diarize(np.frombuffer(body, dtype="<f4"), remember=False)
        meta, raw = pack_cache(model.cache)
        return dict(epoch=model.epoch, turns=turns, cache=meta), raw
    return run, lambda: True


def load_phonon():
    from phonon import PhononEngine
    engine = PhononEngine(node=True)

    def run(header, body):
        engine.set_style(header["voice"])
        # Błąd CUDA kończy sesję. Rezerwę uruchamia główny PC.
        return {"sr": engine.sr}, engine._say(header["text"]).tobytes()
    return run, lambda: engine.worker.poll() is None


def main(service):
    if DISABLED.exists():
        return
    os.chdir(ROOT)
    os.environ.update(HF_HUB_OFFLINE="1", HF_HUB_DISABLE_PROGRESS_BARS="1", PTTS_CUDA_GRAPHS="0",
                      PATH=str(ROOT / "env/Lib/site-packages/torch/lib") + os.pathsep + os.environ["PATH"])
    output = sys.stdout.buffer
    sys.stdout = sys.stderr  # wyłącznie ramki binarne na stdout
    sys.stderr.reconfigure(encoding="utf-8")
    run, healthy = {"diar": load_diar, "phonon": load_phonon}[service]()
    last = time.monotonic()

    def watchdog():
        while time.monotonic() - last < 120 and not DISABLED.exists():
            time.sleep(1)
        os._exit(0)  # także gdy SSH nie przysłał EOF albo sterownik utknął

    threading.Thread(target=watchdog, daemon=True).start()
    send(output, {"ready": service, "version": 1})
    while True:
        try:
            header, body = receive(sys.stdin.buffer)
        except EOFError:
            return
        last = time.monotonic()
        if header.get("ping"):
            if not healthy():
                return
            send(output, {"pong": True})
        else:
            send(output, *run(header, body))


if __name__ == "__main__":
    main(sys.argv[1])
