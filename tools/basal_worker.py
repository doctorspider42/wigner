"""Uruchamiany przez SSH z ~/.wigner. Serwery żyją do zamknięcia stdin."""
import os
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path


def ollama_path():
    candidates = [shutil.which("ollama"),
                  Path(os.getenv("LOCALAPPDATA", ".")) / "Programs/Ollama/ollama.exe",
                  Path("/Applications/Ollama.app/Contents/Resources/ollama"),
                  Path("/usr/local/bin/ollama"), Path("/opt/homebrew/bin/ollama")]
    for path in candidates:
        if path and Path(path).is_file():
            return str(path)
    raise FileNotFoundError("Ollama")


def main():
    os.chdir(Path(__file__).resolve().parent)
    if Path("disabled").exists():
        return
    children = []
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)

    def start(*args, **env):
        children.append(subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                         stderr=subprocess.DEVNULL, env={**os.environ, **env}, creationflags=flags))

    def stop(*_):
        raise SystemExit

    if hasattr(signal, "SIGHUP"):
        signal.signal(signal.SIGHUP, stop)
    signal.signal(signal.SIGTERM, stop)
    try:
        host = "127.0.0.1:47814"
        start(ollama_path(), "serve", OLLAMA_HOST=host,
              OLLAMA_NO_CLOUD="1")
        start(sys.executable, "-m", "basal.server", "--model", "basal-2.0-4.5B-GGUF", "--mode", "ollama",
              "--ollama-model", "basal-2.0-4.5b:q5_k_m", "--ollama-url", "http://" + host,
              "--host", "127.0.0.1", "--port", "47810", HF_HUB_OFFLINE="1")
        print("ready", flush=True)
        # Heartbeat z PC. Sprzątaj też po utracie Wi-Fi bez TCP FIN.
        # Windows nie obsługuje select() na stdin.
        closed = threading.Event()
        last = time.monotonic()

        def watch():
            nonlocal last
            try:
                while os.read(0, 1):
                    last = time.monotonic()
            finally:
                closed.set()

        threading.Thread(target=watch, daemon=True).start()
        while not closed.wait(1):
            if Path("disabled").exists() or time.monotonic() - last > 45 or any(p.poll() is not None for p in children):
                break
    finally:
        for p in children:
            if p.poll() is None:
                if os.name == "nt":
                    subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"],
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=flags)
                else:
                    p.terminate()
        for p in children:
            try:
                p.wait(timeout=4)
            except subprocess.TimeoutExpired:
                p.kill()


if __name__ == "__main__":
    main()
