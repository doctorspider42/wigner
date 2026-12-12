"""Wymienne silniki rozpoznawania mowy (ASR): Whisper (faster-whisper) albo Cohere Transcribe.

Lista modeli siedzi w asr_models.json — nowy model to nowy wpis, nie zmiana w kodzie. Ten moduł:
  * mówi, co jest zainstalowane (wagi w cache HF, silnik w swoim venvie),
  * pobiera i usuwa modele (też silnik Cohere: osobny .venv-asr z PyTorchem na CUDA),
  * ładuje wybrany model za wspólnym interfejsem `Engine.segments(audio, ...)`.

Whisper chodzi w procesie asystenta. Cohere potrzebuje torcha z CUDA i świeżego transformers, więc
siedzi w osobnym venvie i serwerze (asr_server.py, 127.0.0.1:47803) — jak głos i mówcy.

CLI (instalator, testy):
  python asr.py list [--json]
  python asr.py install <id> [--json]       # JSON-lines z postępem
  python asr.py remove <id>
  python asr.py transcribe <id> plik.wav
"""
from __future__ import annotations

import argparse
import dataclasses
import json
import math
import os
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

import numpy as np

ROOT = Path(__file__).parent
MANIFEST = ROOT / "asr_models.json"
SR = 16000
SERVER_PORT = 47803   # pierwszy próbowany port serwera Cohere; każdy silnik ma własny proces i port
NO_WINDOW = 0x0800_0000 if sys.platform == "win32" else 0


# ---------------------------------------------------------------- manifest i stan na dysku
def manifest() -> dict:
    return json.loads(MANIFEST.read_text(encoding="utf-8"))


def find(model_id: str) -> dict:
    for m in manifest()["models"]:
        if m["id"] == model_id:
            return m
    raise KeyError(f"nie ma modelu „{model_id}” w asr_models.json")


def resolve(name: str | None) -> dict:
    """Id z manifestu albo stara nazwa Whispera („large-v3-turbo” z --whisper / settings)."""
    man = manifest()
    name = name or man["default"]
    for m in man["models"]:
        if name in (m["id"], m.get("model")):
            return m
    return {"id": name, "name": f"Whisper {name}", "engine": "faster-whisper", "model": name, "repo": "", "size_gb": 0, "vram_gb": 0}


def hub_dir() -> Path:
    if os.environ.get("HF_HUB_CACHE"):
        return Path(os.environ["HF_HUB_CACHE"])
    home = os.environ.get("HF_HOME") or Path.home() / ".cache" / "huggingface"
    return Path(home) / "hub"


def repo_dir(repo: str) -> Path:
    return hub_dir() / ("models--" + repo.replace("/", "--"))


def dir_gb(p: Path) -> float:
    total = 0
    for root, _, files in os.walk(p):
        for f in files:
            p = os.path.join(root, f)
            try:
                # cache HF: snapshots/* to dowiązania do blobs/* — liczymy raz, w blobs (tam też bywa dowiązanie
                # do wspólnego magazynu, wtedy liczy się jego cel)
                if not os.path.islink(p):
                    total += os.lstat(p).st_size
                elif os.path.basename(root) == "blobs":
                    total += os.stat(p).st_size
            except OSError:
                pass
    return total / 1e9


def model_installed(m: dict) -> bool:
    snaps = repo_dir(m["repo"]) / "snapshots" if m.get("repo") else None
    if not snaps or not snaps.is_dir():
        return False
    return any((s / m.get("weights", "")).is_file() for s in snaps.iterdir())


def engine_python(engine: str) -> Path:
    venv = manifest()["engines"][engine]["venv"]
    return ROOT / venv / ("Scripts/python.exe" if sys.platform == "win32" else "bin/python")


def engine_marker(engine: str) -> Path:
    return engine_python(engine).parent.parent / "wigner-engine.json"


def engine_installed(engine: str) -> bool:
    if engine == "faster-whisper":
        return True   # siedzi w głównym venvie (requirements.txt)
    return engine_python(engine).is_file() and engine_marker(engine).is_file()


VRAM_MARGIN_GB = 0.2   # zapas na bufory CUDA i skoki przy kompilacji
_gpu_cache: tuple[float, float | None] = (0.0, None)


def gpu_free_gb() -> float | None:
    """Wolny VRAM całej karty (wszystkie procesy) z nvidia-smi; None bez karty NVIDIA.
    Na Windows (WDDM) przepełniona karta nie zgłasza błędu, tylko po cichu wylewa się do RAM-u
    i model zwalnia kilkanaście razy, więc pilnujemy tego sami przed ładowaniem."""
    global _gpu_cache
    if time.time() - _gpu_cache[0] < 2.0:
        return _gpu_cache[1]
    free = None
    try:
        r = subprocess.run(["nvidia-smi", "--query-gpu=memory.free", "--format=csv,noheader,nounits"],
                           capture_output=True, text=True, timeout=5, creationflags=NO_WINDOW)
        if r.returncode == 0 and r.stdout.strip():
            free = int(r.stdout.split()[0]) / 1024
    except (OSError, subprocess.TimeoutExpired, ValueError):
        pass
    _gpu_cache = (time.time(), free)
    return free


def switch_plan(m: dict, active: dict | None = None, free: float | None = None) -> tuple[str, float | None]:
    """Jak przejść na `m` przy tym, co już siedzi na karcie:
    parallel   — nowy rozgrzewa się obok (przy starcie: obok tymczasowego serwera bez kompilacji),
                 słuchacz działa do podmiany i żadne zdanie nie czeka na kompilację;
    sequential — starczy dopiero po zwolnieniu starego: nowy słucha od razu bez kompilacji
                 i rozgrzewa się w przerwach między zdaniami (zdanie w trakcie kompilacji czeka);
    blocked    — nie wejdzie nawet po zwolnieniu starego; drugi element to brakujące GB."""
    free = gpu_free_gb() if free is None else free
    if free is None or (active and active["id"] == m["id"]):
        return "parallel", None
    need = m["vram_gb"] + VRAM_MARGIN_GB
    twin = m["vram_gb"] if (active is None and m["engine"] == "cohere") else 0.0
    if free >= need + twin:
        return "parallel", None
    freed = active["vram_gb"] if active else 0.0
    if free + freed >= need:
        return "sequential", None
    return "blocked", max(0.1, math.ceil((need - free - freed) * 10) / 10)


def vram_short(m: dict, active: dict | None = None, free: float | None = None) -> float | None:
    """Ile GB brakuje, żeby `m` w ogóle wstał (None = wejdzie, choćby po zwolnieniu obecnego)."""
    how, short = switch_plan(m, active, free)
    return short if how == "blocked" else None


def status(active: str | None = None) -> list[dict]:
    """Stan każdego modelu do UI."""
    man = manifest()
    out = []
    act = next((x for x in man["models"] if x["id"] == active), None)
    free = gpu_free_gb()
    for m in man["models"]:
        inst = model_installed(m)
        out.append({
            "id": m["id"], "name": m["name"], "engine": m["engine"], "size_gb": m["size_gb"], "vram_gb": m["vram_gb"],
            "license": m.get("license", ""), "note": m.get("note", ""), "recommended": bool(m.get("recommended")),
            "installed": inst and engine_installed(m["engine"]), "weights": inst,
            "engine_gb": 0.0 if engine_installed(m["engine"]) else man["engines"][m["engine"]]["size_gb"],
            "disk_gb": round(dir_gb(repo_dir(m["repo"])), 2) if inst else 0.0,
            "active": m["id"] == active,
            "vram_short": vram_short(m, act, free),
            "vram_free": round(free, 1) if free is not None else None,
        })
    return out


# ---------------------------------------------------------------- instalacja / usuwanie
class Cancelled(Exception):
    pass


def _clean_env() -> dict:
    """Bez śladów Condy i aktywnego venva — uv bierze je za „Pythona 3.12” nawet przy only-managed,
    a torch z pipa na Pythonie z Condy pada na DLL-ach (WinError 1114)."""
    env = {k: v for k, v in os.environ.items() if k not in ("CONDA_PREFIX", "CONDA_DEFAULT_ENV", "CONDA_SHLVL", "VIRTUAL_ENV", "PYTHONHOME", "PYTHONPATH")}
    return env


def _run(cmd: list, log, cwd=ROOT):
    log(f"$ {' '.join(map(str, cmd))}")
    p = subprocess.Popen([str(c) for c in cmd], cwd=cwd, env=_clean_env(), stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         stdin=subprocess.DEVNULL, creationflags=NO_WINDOW, text=True, encoding="utf-8", errors="replace")
    tail = []
    for line in p.stdout:
        tail = (tail + [line.rstrip()])[-15:]
    if p.wait() != 0:
        raise RuntimeError(f"{Path(str(cmd[0])).name} zwrócił {p.returncode}: " + " | ".join(tail[-4:]))


def _uv(log) -> list:
    if shutil.which("uv"):
        return [shutil.which("uv")]
    # sama binarka, nie `python -m uv`: inaczej uv bierze Pythona-rodzica (np. z Condy) za bazę venva
    find_bin = ["-c", "import uv; print(uv.find_uv_bin())"]
    for py in (["py", "-3.12"], [sys.executable]):
        try:
            r = subprocess.run(py + find_bin, capture_output=True, text=True, creationflags=NO_WINDOW)
            if r.returncode == 0 and r.stdout.strip():
                return [r.stdout.strip().splitlines()[-1]]
        except OSError:
            continue
    _run(["py", "-3.12", "-m", "pip", "install", "--user", "uv"], log)
    r = subprocess.run(["py", "-3.12", *find_bin], capture_output=True, text=True, creationflags=NO_WINDOW)
    return [r.stdout.strip().splitlines()[-1]] if r.returncode == 0 and r.stdout.strip() else ["py", "-3.12", "-m", "uv"]


def _watch(path, base_gb: float, total_gb: float, emit, stage: str, start: float, span: float, stop: threading.Event):
    """Postęp z przyrostu katalogów — działa z każdym narzędziem (uv, hf)."""
    paths = path if isinstance(path, (list, tuple)) else [path]
    while not stop.wait(1.0):
        done = max(0.0, sum(dir_gb(p) for p in paths if p.exists()) - base_gb)
        emit(stage=stage, frac=start + span * min(0.99, done / max(total_gb, 0.01)), done_gb=round(done, 2), total_gb=total_gb)


def install_engine(engine: str, emit, log, start=0.0, span=1.0):
    spec = manifest()["engines"][engine]
    py = engine_python(engine)
    venv = py.parent.parent
    uv = _uv(log)
    if not py.is_file():
        # Python od uv, nie systemowy: torch z pipa na Pythonie z Condy pada na DLL-ach (WinError 1114).
        # Szukamy go poza repo — w katalogu repo uv bierze .venv projektu za „Pythona 3.12”.
        _run(uv + ["python", "install", "3.12"], log)
        tmp = Path(os.environ.get("TEMP", str(Path.home())))
        found = subprocess.run(uv + ["python", "find", "3.12", "--python-preference", "only-managed"], cwd=tmp, env=_clean_env(),
                               capture_output=True, text=True, creationflags=NO_WINDOW)
        base = found.stdout.strip().splitlines()[-1] if found.returncode == 0 and found.stdout.strip() else "3.12"
        _run(uv + ["venv", str(venv), "--python", base], log)
    stop = threading.Event()
    t = threading.Thread(target=_watch, args=(venv, dir_gb(venv), spec["size_gb"], emit, "engine", start, span, stop), daemon=True)
    t.start()
    try:
        _run(uv + ["pip", "install", "--python", py, *spec["torch"], "--index-url", spec["torch_index"]], log)
        _run(uv + ["pip", "install", "--python", py, *spec["packages"]], log)
        if spec.get("check"):
            _run([py, "-c", spec["check"]], log)
    finally:
        stop.set()
    engine_marker(engine).write_text(json.dumps({"engine": engine, "at": time.strftime("%Y-%m-%dT%H:%M:%S")}), encoding="utf-8")


def install(model_id: str, emit=lambda **k: None, log=lambda s: None):
    """Pobiera silnik (jeśli trzeba) i wagi. `emit(stage, frac, done_gb, total_gb)`."""
    m = find(model_id)
    man = manifest()
    need_engine = not engine_installed(m["engine"])
    eng_gb = man["engines"][m["engine"]]["size_gb"] if need_engine else 0.0
    total = eng_gb + m["size_gb"]
    split = eng_gb / total if total else 0.0
    if need_engine:
        emit(stage="engine", frac=0.0, done_gb=0, total_gb=eng_gb)
        install_engine(m["engine"], emit, log, 0.0, split)
    if not model_installed(m):
        from huggingface_hub import snapshot_download
        rd = repo_dir(m["repo"])
        # hf_xet ściąga kawałki do własnego cache (HF_HOME/xet) i dopiero na końcu składa plik w repo
        xet = Path(os.environ.get("HF_XET_CACHE") or Path(os.environ.get("HF_HOME") or Path.home() / ".cache" / "huggingface") / "xet")
        watch = [rd, xet]
        stop = threading.Event()
        threading.Thread(target=_watch, args=(watch, sum(dir_gb(p) for p in watch if p.exists()), m["size_gb"], emit, "model", split, 1 - split, stop),
                         daemon=True).start()
        try:
            log(f"pobieram {m['repo']}")
            snapshot_download(m["repo"])
        finally:
            stop.set()
    emit(stage="done", frac=1.0, done_gb=total, total_gb=total)


def remove(model_id: str, log=lambda s: None):
    """Usuwa wagi; ostatni model danego silnika zabiera ze sobą jego venv (Cohere: ~2,6 GB)."""
    m = find(model_id)
    rd = repo_dir(m["repo"])
    if rd.exists():
        shutil.rmtree(rd, ignore_errors=True)
        log(f"usunięto {rd}")
    eng = m["engine"]
    if eng != "faster-whisper" and not any(o["engine"] == eng and model_installed(o) for o in manifest()["models"]):
        venv = engine_python(eng).parent.parent
        if venv.exists():
            shutil.rmtree(venv, ignore_errors=True)
            log(f"usunięto silnik {venv}")


# ---------------------------------------------------------------- silniki
@dataclasses.dataclass
class Word:
    start: float
    end: float
    word: str


@dataclasses.dataclass
class Segment:
    """Kształt jak segment faster-whispera — reszta asystenta nie musi wiedzieć, kto słucha."""
    start: float
    end: float
    text: str
    no_speech_prob: float = 0.0
    avg_logprob: float = 0.0
    words: list | None = None


class Engine:
    id = ""
    name = ""
    supports_context = False
    supports_words = False

    def segments(self, audio: np.ndarray, *, language="pl", context=None, word_times=False, quick=False) -> list:
        raise NotImplementedError

    def close(self):
        pass

    def warmup(self) -> tuple[int, int] | None:
        """Postęp rozgrzewki w tle (gotowe, wszystkie) albo None, gdy silnik działa już pełną parą."""
        return None


def _add_cuda_dlls():
    """cuBLAS/cuDNN z pakietów nvidia-* w venvie — bez nich CTranslate2 na Windows nie widzi GPU."""
    if sys.platform != "win32":
        return
    import site
    for sp in site.getsitepackages():
        for sub in ("cublas", "cudnn", "cuda_nvrtc"):
            d = Path(sp) / "nvidia" / sub / "bin"
            if d.is_dir():
                os.add_dll_directory(str(d))
                os.environ["PATH"] = str(d) + os.pathsep + os.environ["PATH"]


class WhisperEngine(Engine):
    supports_context = True
    supports_words = True

    def __init__(self, m: dict, device="auto", log=print):
        _add_cuda_dlls()
        from faster_whisper import WhisperModel
        self.id, self.name = m["id"], m["name"]
        name = m.get("model") or m["id"]
        tries = [("cuda", "int8_float16"), ("cpu", "int8")] if device == "auto" else \
                [(device, "int8_float16" if device == "cuda" else "int8")]
        for dev, ct in tries:
            try:
                t0 = time.perf_counter()
                self.model = WhisperModel(name, device=dev, compute_type=ct, cpu_threads=8)
                list(self.model.transcribe(np.zeros(SR, dtype=np.float32), language="pl")[0])   # czy naprawdę działa
                self.device = f"{dev}/{ct}"
                log(f"{self.name} na {self.device} (załadowany w {time.perf_counter() - t0:.1f} s)")
                return
            except Exception as e:   # np. brak cuBLAS/cuDNN na Windows
                log(f"{self.name} na {dev} nie wstał: {str(e)[:120]}")
        raise RuntimeError(f"{self.name} nie wstał nigdzie")

    def segments(self, audio, *, language="pl", context=None, word_times=False, quick=False):
        # Nasłuch przerwań zaraz dostanie kolejny fragment. Nie blokuj pełnej wypowiedzi
        # wieloma próbami dekodowania tego samego szumu.
        kw = {"temperature": 0.0} if quick else {
            "no_speech_threshold": 0.6, "initial_prompt": context or None, "word_timestamps": word_times}
        segs, _ = self.model.transcribe(audio, language=language, beam_size=1, condition_on_previous_text=False, **kw)
        return list(segs)

    def close(self):
        self.model = None


def _free_port() -> int:
    import socket
    for port in range(SERVER_PORT, SERVER_PORT + 20):
        with socket.socket() as sk:
            try:
                sk.bind(("127.0.0.1", port))
                return port
            except OSError:
                continue
    with socket.socket() as sk:
        sk.bind(("127.0.0.1", 0))
        return sk.getsockname()[1]


class CohereEngine(Engine):
    """Klient asr_server.py (osobny proces w .venv-asr, własny port). Każdy silnik ma swój proces:
    przy przełączaniu nowy rozgrzewa się obok, a stary słucha do chwili podmiany.
    `compile_=False` to serwer tymczasowy — od razu 1–2 s na zdanie, bez kompilacji, która blokuje GPU."""

    def __init__(self, m: dict, device="auto", log=print, clean=False, compile_=True):
        import httpx
        self.id, self.name, self.repo = m["id"], m["name"], m["repo"]
        self.clean = clean
        self.compiled = compile_
        self.http = httpx.Client(timeout=httpx.Timeout(60.0, connect=2.0))
        py = engine_python("cohere")
        if not py.is_file():
            raise RuntimeError("silnik Cohere nie jest zainstalowany (.venv-asr) — pobierz model w ustawieniach")
        logs = ROOT / "data"
        logs.mkdir(exist_ok=True)
        # skompilowane grafy trzymamy obok silnika, nie w %TEMP% (sprzątanie dysku by je zjadło):
        # kolejny start nie kompiluje od zera, a usunięcie silnika czyści je razem z venvem
        cache = py.parent.parent / "compile-cache"
        env = dict(os.environ, PYTHONIOENCODING="utf-8", TQDM_DISABLE="1",
                   TORCHINDUCTOR_CACHE_DIR=str(cache / "inductor"), TRITON_CACHE_DIR=str(cache / "triton"))
        port = _free_port()
        self.url = f"http://127.0.0.1:{port}"
        cmd = [str(py), str(ROOT / "asr_server.py"), "--port", str(port), "--parent", str(os.getpid())]
        if not compile_:
            cmd.append("--no-compile")
        self.proc = subprocess.Popen(cmd, cwd=ROOT, env=env, stdout=open(logs / "asr_server.log", "ab"),
                                     stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
        try:
            t0 = time.time()
            while not self._health():
                if self.proc.poll() is not None:
                    raise RuntimeError(f"asr_server.py padł przy starcie (kod {self.proc.returncode}) — patrz data/asr_server.log")
                if time.time() - t0 > 180:
                    raise RuntimeError("asr_server.py nie wstał w 3 min")
                time.sleep(0.5)
            t0 = time.perf_counter()
            r = self.http.post(f"{self.url}/load", json={"repo": self.repo, "device": device}, timeout=900)
            if r.status_code != 200:
                raise RuntimeError(f"Cohere nie wstał: {r.text[:200]}")
        except BaseException:
            self.close()
            raise
        h = r.json()
        self.device = h.get("device", "?")
        kind = "rozgrzewka w tle" if compile_ else "bez kompilacji, tymczasowo"
        log(f"{self.name} na {self.device} (załadowany w {time.perf_counter() - t0:.1f} s, {kind})")

    def warmup(self) -> tuple[int, int] | None:
        """(gotowe, wszystkie) kubełki rozgrzewki albo None, gdy już po wszystkim."""
        h = self._health() or {}
        return (h.get("warm", 0), h.get("warm_total", 0)) if h.get("warming") else None

    def _health(self) -> dict | None:
        try:
            r = self.http.get(f"{self.url}/health", timeout=1.0)
            return r.json() if r.status_code == 200 else None
        except Exception:
            return None

    def segments(self, audio, *, language="pl", context=None, word_times=False, quick=False):
        audio = np.ascontiguousarray(audio, dtype=np.float32)
        r = self.http.post(f"{self.url}/transcribe", content=audio.tobytes(),
                           params={"lang": language, "mode": "clean" if self.clean else "verbatim"})
        r.raise_for_status()
        j = r.json()
        text = (j.get("text") or "").strip()
        if not text:
            return []
        return [Segment(0.0, len(audio) / SR, text, 0.0, float(j.get("lp", 0.0)), [])]

    def close(self):
        try:
            self.http.post(f"{self.url}/shutdown", timeout=5)   # zwalnia VRAM
        except Exception:
            pass
        if self.proc is not None:
            try:
                self.proc.wait(10)
            except subprocess.TimeoutExpired:
                self.proc.kill()
        self.http.close()


def load(model: str | None, device="auto", log=print, clean=False, compile_=True) -> Engine:
    m = resolve(model)
    if m["engine"] == "cohere":
        return CohereEngine(m, device, log, clean=clean, compile_=compile_)
    return WhisperEngine(m, device, log)


# ---------------------------------------------------------------- CLI
def _read_wav(path: str) -> np.ndarray:
    import av
    out = []
    with av.open(path) as f:
        rs = av.AudioResampler(format="flt", layout="mono", rate=SR)
        for frame in f.decode(audio=0):
            for r in rs.resample(frame):
                out.append(r.to_ndarray().reshape(-1))
    return np.concatenate(out).astype(np.float32)


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("list")
    p.add_argument("--json", action="store_true")
    for c in ("install", "remove"):
        p = sub.add_parser(c)
        p.add_argument("id")
        p.add_argument("--json", action="store_true")
    p = sub.add_parser("transcribe")
    p.add_argument("id")
    p.add_argument("files", nargs="+")
    p.add_argument("--clean", action="store_true")
    a = ap.parse_args()

    def out(**k):
        print(json.dumps(k, ensure_ascii=False) if getattr(a, "json", False) else " ".join(f"{x}={y}" for x, y in k.items()), flush=True)

    if a.cmd == "list":
        st = status()
        if a.json:
            print(json.dumps(st, ensure_ascii=False))
        else:
            for m in st:
                print(f"{m['id']:<28} {'jest' if m['installed'] else 'BRAK':<5} {m['size_gb']:>4} GB  VRAM {m['vram_gb']} GB  {m['name']}")
    elif a.cmd == "install":
        try:
            install(a.id, emit=lambda **k: out(event="progress", id=a.id, **k), log=lambda s: out(event="log", msg=s))
        except Exception as e:
            out(event="error", id=a.id, msg=str(e))
            sys.exit(1)
    elif a.cmd == "remove":
        remove(a.id, log=lambda s: out(event="log", msg=s))
        out(event="removed", id=a.id)
    elif a.cmd == "transcribe":
        eng = load(a.id, clean=a.clean)
        try:
            for f in a.files:
                y = _read_wav(f)
                for _ in range(2):   # drugi przebieg = po rozgrzaniu
                    t = time.perf_counter()
                    segs = eng.segments(y)
                    ms = (time.perf_counter() - t) * 1000
                print(f"[{f}] {len(y) / SR:.1f} s audio w {ms:.0f} ms ({eng.name})", file=sys.stderr)
                print(" ".join(s.text.strip() for s in segs))
        finally:
            eng.close()


if __name__ == "__main__":
    main()
