"""Połączenia z silnikami Wignera przez SSH i lokalna rezerwa."""
import contextlib
import re
import socket
import subprocess
import threading
import time

import httpx

import gate


class Tunnel:
    port: int
    script: str
    env: str

    def __init__(self, host, publish, windows=False):
        self.windows = windows
        self.host, self.publish = host, publish
        self.enabled = False
        self.url = None
        self.proc = None
        self.thread = None
        self.stop = threading.Event()
        self.client = httpx.Client(trust_env=False, timeout=2)

    def configure(self, enabled, active=True):
        self.enabled = enabled
        if enabled and active and re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]*", self.host):
            if self.stop.is_set() or not self.thread or not self.thread.is_alive():
                self.stop = threading.Event()
                self.thread = threading.Thread(target=self._run, args=(self.stop,), daemon=True,
                                               name=f"{self.script}-{self.host}")
                self.thread.start()
        else:
            self.stop.set()
            self.url = None
            if self.proc:
                with contextlib.suppress(OSError):
                    self.proc.terminate()
        self.publish()

    def _run(self, stop):
        while not stop.is_set():
            try:
                self._connect(stop)
            except (OSError, subprocess.SubprocessError, httpx.HTTPError, ValueError, KeyError, TypeError, AttributeError):
                pass
            finally:
                if not stop.is_set():
                    self.url = None
                    self.publish()
            stop.wait(10)

    def _connect(self, stop):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        args = ["ssh", "-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes", "-oConnectTimeout=3",
                "-oExitOnForwardFailure=yes", "-oServerAliveInterval=4", "-oServerAliveCountMax=2",
                "-L", f"127.0.0.1:{port}:127.0.0.1:{self.port}", self.host,
                (fr".\.wigner\{self.env}\Scripts\python.exe .\.wigner\{self.script}" if self.windows else
                 f"cd ~/.wigner && exec {self.env}/bin/python {self.script}")]
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                              creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as proc:
            try:
                if stop.is_set():
                    return
                self.proc = proc
                if proc.stdout.readline().strip() != b"ready":
                    return
                url = f"http://127.0.0.1:{port}"
                deadline = time.monotonic() + 180  # zimny start Pythona i torch na Windows
                while not stop.is_set() and proc.poll() is None:
                    proc.stdin.write(b".")
                    proc.stdin.flush()
                    try:
                        self.client.get(url + "/health").raise_for_status()
                    except httpx.HTTPError:
                        if self.url or time.monotonic() > deadline:
                            return
                        stop.wait(1)
                        continue
                    if not self.url:
                        self.probe(url)
                        if stop.is_set():
                            return
                        self.url = url
                        self.publish()
                        self.on_ready()
                    if stop.wait(4) or self.url != url:
                        return
            finally:
                if proc.poll() is None:
                    proc.terminate()

    def probe(self, url):
        pass

    def on_ready(self):
        pass


class RemoteGate(Tunnel):
    port = 47810
    script = "basal_worker.py"
    env = ".venv"

    def probe(self, url):
        self._gate(url, {"state": "Test", "questions": gate.QUESTIONS, "lang": "pl"}, 25)

    def on_ready(self):
        with contextlib.suppress(Exception):
            gate.unload_ollama_model(self.client)

    def _gate(self, url, payload, timeout):
        r = self.client.post(url + "/v1/systemone", json=payload, timeout=timeout).raise_for_status()
        answers = r.json()["answers"]
        for key, q in payload["questions"].items():
            answer = answers[key]
            if q["type"] == "noul":
                if not 0 <= float(answer["noul"]) <= 1:
                    raise ValueError("noul")
            else:
                probs = answer["probabilities"]
                if (answer["choice"] not in q["criteria"] or set(probs) != set(q["criteria"])
                        or not all(isinstance(p, (float, int)) and 0 <= p <= 1 for p in probs.values())):
                    raise ValueError("probabilities")
        return r

    def request(self, payload, timeout=2):
        url = self.url
        if not url:
            return None
        try:
            return self._gate(url, payload, timeout)
        except (httpx.HTTPError, ValueError, KeyError, TypeError, AttributeError):
            if self.url == url:
                self.url = None
                self.publish()
            return None


def validate_hosts(hosts):
    if not isinstance(hosts, list):
        raise ValueError("Oczekiwano listy komputerów")
    seen = set()
    for item in hosts:
        host = item.get("host") if isinstance(item, dict) else None
        if not isinstance(host, str) or not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}", host):
            raise ValueError("Podaj alias SSH bez spacji i parametrów")
        if host.lower() in seen:
            raise ValueError("Ten komputer już jest na liście")
        if not isinstance(item.get("windows"), bool):
            raise ValueError("Wybierz system komputera")
        seen.add(host.lower())
    return [dict(host=h["host"], windows=h["windows"]) for h in hosts]


def settings(config, data):
    if "basal_hosts" in config:
        try:
            return validate_hosts(config["basal_hosts"]), bool(config.get("remote_basal", False))
        except ValueError:
            return [], False
    # Starsze instalacje miały jeden host z powłoką POSIX.
    try:
        host = (data / "mac_host").read_text(encoding="utf-8-sig").strip()
        return validate_hosts([dict(host=host, windows=False)]), bool(config.get("mac_basal", True))
    except (OSError, ValueError):
        return [], False


class GatePool:
    """Kolejność z ustawień, niezależne tunele i wspólny budżet czasu na sieć."""
    def __init__(self, publish):
        self.publish = publish
        self.workers = ()
        self.enabled = False
        self.lock = threading.RLock()

    def configure(self, enabled, active=True, hosts=None):
        with self.lock:
            if hosts is not None:
                hosts = validate_hosts(hosts)
                previous = {(w.host, w.windows): w for w in self.workers}
                workers = []
                for item in hosts:
                    key = item["host"], item["windows"]
                    workers.append(previous.pop(key, None) or RemoteGate(publish=self.publish, **item))
                self.workers = tuple(workers)
                for worker in previous.values():
                    worker.configure(False)
            self.enabled = enabled
            for worker in self.workers:
                worker.configure(enabled, active)
            self.publish()

    def status(self):
        with self.lock:
            return dict(enabled=self.enabled, hosts=[
                dict(host=w.host, windows=w.windows, ready=bool(w.url)) for w in self.workers])

    def request(self, payload):
        deadline = time.monotonic() + 2
        for worker in self.workers:
            remaining = deadline - time.monotonic()
            if remaining < 0.1:
                break
            if self.enabled and worker.url:
                result = worker.request(payload, remaining)
                if result is not None:
                    return result
        return None


class GateClient(httpx.Client):
    """Ponawiamy tylko klasyfikację, nigdy akcji wykonanej na jej podstawie."""
    def __init__(self, worker, **kwargs):
        super().__init__(**kwargs)
        self.worker = worker

    def post(self, url, **kwargs):
        if url == gate.BASAL_URL:
            response = self.worker.request(kwargs["json"])
            if response is not None:
                return response
        return super().post(url, **kwargs)
