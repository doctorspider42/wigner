"""Szyna zdarzeń dla UI: serwer TCP na 127.0.0.1, jedna linia JSON = jedno zdarzenie.

Okno debug (Rust, ui/) łączy się tu i rysuje stan. Nowy klient dostaje najpierw `hello`
ze stanem bieżącym, a potem powtórkę ostatnich zdarzeń z `"replay": true`.
Bez podłączonych klientów emit() kosztuje tyle co dopisanie do deque — można wołać wszędzie.

Log sesji: KAŻDE zdarzenie (też te, których UI nie zna: prompt do Claude'a, surowa odpowiedź,
synteza zdanie po zdaniu…) ląduje w data/logs/<data>-<pid>.jsonl. Poziom mikrofonu i głosu
próbkujemy raz na sekundę, żeby log dał się czytać. Podgląd: python tools/show_log.py
"""
from __future__ import annotations

import collections
import json
import os
import socket
import sys
import threading
import time
from pathlib import Path

VERSION = "wigner-events/1"
BACKLOG = 500
NOISY = {"level", "voice"}  # nie trzymamy w powtórce — byłby to tylko szum
LIVE_ONLY = {"chat_dictation", "privacy_test_preview"}
SAMPLED = {"level": 1.0, "voice": 0.5}  # do pliku sesji: najwyżej raz na tyle sekund
STICKY = {"watchers", "devices", "name", "brain_config", "voice_config", "reminders", "mcp", "fast_config", "overlay_config", "voice_replies_config", "chat_mic", "listening_config", "operator_config", "brain_perms", "situation", "profile", "speakers"}  # ostatnia wersja zawsze leci nowemu klientowi, nawet jak wypadła z powtórki
STICKY.add("transcript_privacy")
STICKY.add("remote_config")
STICKY.add("audio_config")
STICKY.add("asr_models")
STICKY.add("interjections_config")


class Bus:
    def __init__(self, port: int, config: dict | None = None, log_path: Path | None = None):
        self.port = port
        self._log = None
        self._last_sample: dict[str, float] = {}
        if log_path is not None:
            log_path.parent.mkdir(parents=True, exist_ok=True)
            self._log = open(log_path, "a", encoding="utf-8", buffering=1)  # liniowo — przeżyje crash
            self.log_path = log_path
        self.config = config or {}
        self.state = {"ready": False, "vad": False, "thinking": False, "speaking": False, "muted": False}
        self._clients: list[socket.socket] = []
        self._backlog: collections.deque[dict] = collections.deque(maxlen=BACKLOG)
        self._pending_perms: dict[str, dict] = {}
        self._sticky: dict[str, dict] = {}
        self._lock = threading.Lock()
        # Kanał zwrotny: klient przysyła linię JSON z komendą, np. {"cmd": "set_device", "index": 4}.
        # Trafia do on_command (ustawia asystent) w wątku czytającym danego klienta.
        self.on_command = None
        self._srv: socket.socket | None = None
        if port:
            self._srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            # Windows: SO_REUSEADDR pozwala DRUGIEMU procesowi podpiąć się pod ten sam port (tak
            # dwa asystenty chodziły naraz). EXCLUSIVEADDRUSE => drugi dostaje błąd.
            if sys.platform == "win32":
                self._srv.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            else:
                self._srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            self._srv.bind(("127.0.0.1", port))
            self._srv.listen(4)
            threading.Thread(target=self._accept, daemon=True, name="events-accept").start()

    def _accept(self):
        while True:
            try:
                c, _ = self._srv.accept()
            except OSError:
                return
            c.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            c.settimeout(0.5)  # zawieszony klient nie może zablokować asystenta
            hello = {"t": time.time(), "type": "hello", "pid": os.getpid(), "version": VERSION,
                     "config": self.config, "state": dict(self.state)}
            with self._lock:
                lines = [hello] + [dict(e, replay=True) for e in self._backlog] + list(self._sticky.values())
                lines.extend(dict(e, replay=True) for e in self._pending_perms.values())
                if self._send(c, "".join(json.dumps(e, ensure_ascii=False) + "\n" for e in lines)):
                    self._clients.append(c)
                    threading.Thread(target=self._reader, args=(c,), daemon=True, name="events-reader").start()

    def _reader(self, c: socket.socket):
        """Czyta komendy od klienta. Gniazdo ma timeout (dla sendall), więc timeouty tu ignorujemy."""
        buf = bytearray()
        requests: set[str] = set()
        owner = object()
        uses_dictation = False
        try:
            while True:
                try:
                    chunk = c.recv(4096)
                except TimeoutError:
                    continue
                except OSError:
                    return
                if not chunk:
                    return
                buf.extend(chunk)
                if len(buf) > 8_000_000:
                    self.emit("error", msg="Za duża komenda z UI")
                    return
                if b"\n" not in chunk:
                    continue
                while (end := buf.find(b"\n")) >= 0:
                    line = buf[:end]
                    del buf[:end + 1]
                    if line.strip():
                        rid = self._command(line, owner)
                        if rid is owner:
                            uses_dictation = True
                            continue
                        if rid:
                            requests.add(rid)
        finally:
            if uses_dictation and self.on_command:
                self.on_command({"cmd": "set_chat_mic", "armed": False, "_owner": owner})
            for rid in requests:
                if self.on_command:
                    self.on_command({"cmd": "perm_cancel", "id": rid})

    def _command(self, line: bytes, owner=None):
        try:
            cmd = json.loads(line)
        except ValueError as e:
            self.emit("error", msg=f"zła komenda z UI: {e}")
            return
        try:
            if self.on_command is None:
                raise RuntimeError("asystent jeszcze nie przyjmuje komend")
            if cmd.get("cmd") == "set_chat_mic":
                cmd["_owner"] = owner
                self.on_command(cmd)
                return owner
            self.on_command(cmd)
            if cmd.get("cmd") == "perm_ask":
                return str(cmd["id"])
        except Exception as e:  # komenda z UI nie może położyć asystenta
            self.emit("error", msg=f"komenda {cmd.get('cmd')}: {e}")
            if cmd.get("cmd") == "perm_ask":
                self.emit("perm_done", id=cmd.get("id"), decision="deny", message=str(e))

    @staticmethod
    def _send(c: socket.socket, data: str) -> bool:
        try:
            c.sendall(data.encode("utf-8"))
            return True
        except OSError:
            try:
                c.close()
            except OSError:
                pass
            return False

    def emit(self, type_: str, **fields):
        ev = {"t": time.time(), "type": type_, **fields}
        self._track(ev)
        self._write_log(ev)
        with self._lock:
            if type_ == "transcript_erased":
                since = ev["since"]
                for old in self._backlog:
                    if old["type"] == "chat_history":
                        old["items"] = [item for item in old["items"] if item["t"] < since]
                self._backlog = collections.deque(
                    (old for old in self._backlog if old.get("t", 0) < since or old["type"] not in
                     {"chat_line", "chat_mark", "asr", "gate", "speaker_turns", "latency", "brain_debug", "brain_end",
                      "tts_text", "tts_start", "standing_order", "speaker_tagging"}), maxlen=BACKLOG)
            if type_ == "perm_request":
                self._pending_perms[ev["id"]] = ev
            elif type_ == "perm_done":
                self._pending_perms.pop(ev["id"], None)
            if type_ in STICKY:
                self._sticky[type_] = dict(ev, replay=True)
            if type_ not in NOISY and type_ not in LIVE_ONLY:
                self._backlog.append(ev)
            if self._clients:
                line = json.dumps(ev, ensure_ascii=False) + "\n"
                self._clients = [c for c in self._clients if self._send(c, line)]

    def _write_log(self, ev: dict):
        if self._log is None or ev["type"] in LIVE_ONLY:
            return
        every = SAMPLED.get(ev["type"])
        if every is not None:
            if ev["t"] - self._last_sample.get(ev["type"], 0.0) < every:
                return
            self._last_sample[ev["type"]] = ev["t"]
        line = json.dumps(dict(ev, th=threading.current_thread().name), ensure_ascii=False)
        try:
            with self._lock:
                self._log.write(line + "\n")
        except (OSError, ValueError):
            pass

    def _track(self, ev: dict):
        t = ev["type"]
        if t == "ready":
            self.state["ready"] = True
        elif t == "vad":
            self.state["vad"] = ev["active"]
        elif t == "chat_mic":
            self.state["dictating"] = ev["armed"]
        elif t == "brain_start":
            self.state["thinking"] = True
        elif t == "brain_end":
            self.state["thinking"] = False
        elif t == "tts_start":
            self.state["speaking"] = True
        elif t == "tts_end":
            self.state["speaking"] = False
        elif t == "level":
            self.state["muted"] = ev.get("muted", False)


class _Null(Bus):
    def __init__(self):
        super().__init__(0)


bus: Bus = _Null()  # podmieniane w assistant.main(); do tego czasu emit() jest no-opem


def start(port: int, config: dict, log_path: Path | None = None) -> Bus:
    """port=0 => bez serwera dla UI, ale log sesji dalej się pisze."""
    global bus
    bus = Bus(port, config, log_path)
    return bus
