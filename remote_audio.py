"""Dwa niezależne kanały SSH. Jedno żądanie naraz na model, bez portów na węźle."""
from __future__ import annotations

import contextlib
import json
import re
import struct
import subprocess
import threading
import time
from pathlib import Path

CONFIG = Path(__file__).resolve().parent / "data" / "remote_audio.json"
LIMIT = 64 * 1024 * 1024
SERVICES = ("diar", "phonon")
_write_lock = threading.Lock()


def _valid(host):
    return isinstance(host, str) and re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}", host)


def config():
    try:
        data = json.loads(CONFIG.read_text(encoding="utf-8-sig"))
    except FileNotFoundError:
        data = {}
    if not isinstance(data, dict) or not isinstance(data.get("hosts", []), list):
        raise ValueError("Błędna konfiguracja audio")
    hosts = []
    for host in [*data.get("hosts", []), *(data.get(k) for k in SERVICES)]:
        if host is None or host == "":
            continue
        if not _valid(host):
            raise ValueError("Niepoprawny alias SSH audio")
        if host not in hosts:
            hosts.append(host)
    return dict(data, hosts=hosts)


def configure(action, host):
    if action not in (*SERVICES, "add", "remove") or not (_valid(host) or (host == "" and action in SERVICES)):
        raise ValueError("Błędny wybór komputera audio")
    with _write_lock:
        data = config()
        if action == "remove":
            if any(data.get(k) == host for k in SERVICES):
                raise ValueError("Najpierw przełącz audio na inny komputer")
            data["hosts"].remove(host)
        else:
            if host and host not in data["hosts"]:
                data["hosts"].append(host)
            if action in SERVICES:
                data[action] = host
        CONFIG.parent.mkdir(parents=True, exist_ok=True)
        temp = CONFIG.with_suffix(".tmp")
        temp.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        temp.replace(CONFIG)


def host_for(service):
    try:
        return config().get(service) or None
    except (OSError, ValueError) as exc:
        print(f"Zdalne audio wyłączone: {exc}", flush=True)
        return None


def watch(service, apply):
    def run():
        while True:
            try:
                apply(config().get(service) or None)
            except Exception as exc:
                print(f"Zmiana komputera {service}: {exc}", flush=True)
                time.sleep(5)
            time.sleep(1)

    threading.Thread(target=run, daemon=True, name=f"config-{service}").start()


def status(selected, health, inactive=False):
    state = "ready"
    if inactive:
        state = "inactive"
    elif not health or not health.get("ok"):
        state = "offline"
    elif health.get("mode", "low_latency") != "low_latency":
        state = "unsupported"
    elif health.get("remote_host") != (selected or None):
        state = "fallback" if selected and not health.get("remote_host") else "switching"
    return dict(selected=selected or "", active=(health or {}).get("remote_host") or "",
                device=(health or {}).get("device") or "", state=state)


def send(stream, header, body=b""):
    meta = json.dumps(header, allow_nan=False).encode("ascii")
    if len(meta) > 65536 or len(body) > LIMIT:
        raise ValueError("Za duża ramka audio")
    stream.write(struct.pack("<II", len(meta), len(body)))
    stream.write(meta)
    stream.write(body)
    stream.flush()


def receive(stream):
    def read(n):
        data = stream.read(n)
        if len(data) != n:
            raise EOFError("Przerwano kanał audio")
        return data

    h, n = struct.unpack("<II", read(8))
    if h > 65536 or n > LIMIT:
        raise ValueError("Błędny rozmiar ramki audio")
    header = json.loads(read(h))
    if not isinstance(header, dict):
        raise ValueError("Błędny nagłówek audio")
    return header, read(n)


class AudioLink:
    def __init__(self, host, service, on_ready=None):
        self.host, self.service = host, service
        self.on_ready = on_ready
        self.stop = threading.Event()
        self.lock = threading.Lock()
        self.proc = self.session = None
        self.error = "łączenie" if host else None

    def start(self):
        if self.host:
            threading.Thread(target=self._run, name=f"ssh-{self.service}", daemon=True).start()

    def close(self):
        self.stop.set()
        self.session = None
        if self.proc:
            self._kill(self.proc)

    @staticmethod
    def _kill(proc):
        with contextlib.suppress(OSError):
            proc.kill()

    def _exchange(self, proc, header, body, timeout):
        # Limit obejmuje też zapis do pełnej rury przy zerwanym Wi-Fi.
        timer = threading.Timer(timeout, self._kill, (proc,))
        timer.daemon = True
        timer.start()
        try:
            if header is not None:
                send(proc.stdin, header, body)
            return receive(proc.stdout)
        finally:
            timer.cancel()

    def fail(self, proc, exc):
        if self.session is proc:
            self.session = None
            self.error = type(exc).__name__
            self._kill(proc)
            print(f"{self.service}: {self.host} → lokalnie ({self.error})", flush=True)

    def request(self, proc, header, body=b"", timeout=4):
        with self.lock:
            if not proc or self.session is not proc:
                raise ConnectionError("Brak sesji audio")
            return self._exchange(proc, header, body, timeout)

    def _run(self):
        cmd = ["ssh", "-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes", "-oConnectTimeout=3",
               "-oServerAliveInterval=3", "-oServerAliveCountMax=2", self.host,
               rf".\.wigner\audio\env\Scripts\python.exe .\.wigner\audio\audio_worker.py {self.service}"]
        while not self.stop.is_set():
            try:
                with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as proc:
                    self.proc = proc
                    try:
                        if self.stop.is_set():
                            return
                        hello, _ = self._exchange(proc, None, b"", 120)
                        if hello != {"ready": self.service, "version": 1}:
                            raise ValueError("Nieznany worker audio")
                        self.session, self.error = proc, None
                        if self.on_ready:
                            self.on_ready()
                        print(f"{self.service}: gotowy {self.host}", flush=True)
                        while not self.stop.wait(2) and self.session is proc:
                            reply, _ = self.request(proc, {"ping": True}, timeout=2)
                            if reply != {"pong": True}:
                                raise ValueError("Brak potwierdzenia audio")
                    except Exception as exc:
                        self.fail(proc, exc)
                        self.error = type(exc).__name__
                    finally:
                        self.session = None
                        self._kill(proc)
            except OSError as exc:
                self.error = type(exc).__name__
            self.stop.wait(5)
