"""Narzędzia „na kompie” dla mózgu asystenta — serwer MCP po stdio (JSON-RPC, linia = wiadomość).

Claude Code dostaje go przez --mcp-config, Codex przez config mcp_servers. Każde wywołanie trafia
do data/logs/tools.jsonl. Gotowe narzędzia na typowe rzeczy (szybko, bez pisania skryptów) +
pełny `powershell` na całą resztę.

  python pc_tools.py               # serwer MCP (stdin/stdout)
  python pc_tools.py call volume '{"change": -10}'   # ręczny test jednego narzędzia
"""
from __future__ import annotations

import ctypes
import difflib
import json
import os
import re
import subprocess
import sys
import time
import traceback
import unicodedata
from ctypes import wintypes
from pathlib import Path

ROOT = Path(__file__).parent
NOTES = ROOT / "data" / "notes"
TOOLS_LOG = ROOT / "data" / "logs" / "tools.jsonl"
HOME = Path.home()
user32 = ctypes.windll.user32 if sys.platform == "win32" else None
NOWIN = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def ps(command: str, input: str | None = None, timeout: float = 30) -> subprocess.CompletedProcess:
    """PowerShell z wymuszonym UTF-8 w obie strony — inaczej polskie znaki (cp1250) psują dekodowanie."""
    prefix = ("[Console]::OutputEncoding=[Text.Encoding]::UTF8; [Console]::InputEncoding=[Text.Encoding]::UTF8; "
              "$OutputEncoding=[Text.Encoding]::UTF8; ")
    return subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", prefix + command],
                          input=input, capture_output=True, text=True, encoding="utf-8", errors="replace",
                          timeout=timeout, creationflags=NOWIN)


def norm(t: str) -> str:
    t = unicodedata.normalize("NFKD", t.lower().replace("ł", "l"))
    return " ".join(re.findall(r"[a-z0-9]+", "".join(c for c in t if not unicodedata.combining(c))))


def best_match(query: str, items: list[tuple[str, object]], cutoff: float = 0.55):
    """(etykieta, wartość) najlepiej pasujące do zapytania: najpierw zawieranie, potem podobieństwo."""
    q = norm(query)
    scored = []
    for label, val in items:
        n = norm(label)
        if not n:
            continue
        if q == n:
            score = 2.0
        elif q in n or n in q:
            score = 1.0 + len(q) / max(len(n), 1) * 0.5
        else:
            score = difflib.SequenceMatcher(None, q, n).ratio()
        scored.append((score, label, val))
    scored.sort(key=lambda x: -x[0])
    return scored[0] if scored and scored[0][0] >= cutoff else None


# ---------------------------------------------------------------- media i dźwięk
VK = {"play_pause": 0xB3, "next": 0xB0, "previous": 0xB1, "stop": 0xB2}


def _key(vk: int):
    user32.keybd_event(vk, 0, 0, 0)
    user32.keybd_event(vk, 0, 2, 0)


def media(action: str) -> str:
    if action not in VK:
        raise ValueError(f"akcja: {', '.join(VK)}")
    _key(VK[action])
    return f"wysłano klawisz multimedialny: {action}"


def _endpoint():
    from pycaw.pycaw import AudioUtilities
    return AudioUtilities.GetSpeakers().EndpointVolume


def volume(set: int | None = None, change: int | None = None, mute: bool | None = None) -> str:
    ev = _endpoint()
    if set is not None:
        ev.SetMasterVolumeLevelScalar(max(0, min(100, int(set))) / 100, None)
    if change is not None:
        cur = ev.GetMasterVolumeLevelScalar() * 100
        ev.SetMasterVolumeLevelScalar(max(0, min(100, cur + int(change))) / 100, None)
    if mute is not None:
        ev.SetMute(bool(mute), None)
    return f"głośność {round(ev.GetMasterVolumeLevelScalar() * 100)}%, wyciszone: {'tak' if ev.GetMute() else 'nie'}"


def now_playing() -> str:
    """Co gra — z tytułów okien odtwarzaczy (Spotify/TIDAL: „Artysta - Utwór”, przeglądarka: „… - YouTube”)."""
    out = []
    for w in _windows():
        p, t = w["process"].lower(), w["title"]
        if p in ("spotify.exe", "tidal.exe") and " - " in t:
            out.append(f"{w['process'][:-4]}: {t}")
        elif "youtube" in t.lower() or "music" in t.lower() and p in ("chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe"):
            out.append(f"przeglądarka: {t}")
    return "; ".join(out) or "nie widzę, żeby coś grało (Spotify/TIDAL/YouTube)"


# ---------------------------------------------------------------- okna
def _windows() -> list[dict]:
    import psutil
    res = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(h, _):
        if not user32.IsWindowVisible(h) or user32.GetWindowTextLengthW(h) == 0:
            return True
        buf = ctypes.create_unicode_buffer(512)
        user32.GetWindowTextW(h, buf, 512)
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        try:
            proc = psutil.Process(pid.value).name()
        except Exception:
            proc = "?"
        if buf.value and buf.value not in ("Program Manager", "Wigner"):
            res.append({"hwnd": h, "title": buf.value, "process": proc, "pid": pid.value})
        return True

    user32.EnumWindows(cb, 0)
    return res


def list_windows() -> str:
    ws = _windows()
    return "\n".join(f"- {w['title']}  [{w['process']}]" for w in ws[:40]) or "brak okien"


def _find_window(query: str) -> dict:
    ws = _windows()
    m = best_match(query, [(f"{w['title']} {w['process'][:-4]}", w) for w in ws], cutoff=0.4)
    if not m:
        raise ValueError(f"nie znalazłem okna „{query}”")
    return m[2]


def window(action: str, title: str) -> str:
    w = _find_window(title)
    h = w["hwnd"]
    if action == "focus":
        user32.ShowWindow(h, 9)                 # SW_RESTORE
        _key(0x12)                               # Alt — Windows pozwala wtedy zmienić okno na pierwszym planie
        user32.SetForegroundWindow(h)
    elif action == "minimize":
        user32.ShowWindow(h, 6)
    elif action == "maximize":
        user32.ShowWindow(h, 3)
    elif action == "close":
        user32.PostMessageW(h, 0x0010, 0, 0)     # WM_CLOSE — program może zapytać o zapis
    else:
        raise ValueError("akcja: focus / minimize / maximize / close")
    return f"{action}: {w['title']} [{w['process']}]"


def close_app(name: str, force: bool = False) -> str:
    import psutil
    procs = [p for p in psutil.process_iter(["name", "pid"])]
    m = best_match(name, [(p.info["name"][:-4] if p.info["name"].lower().endswith(".exe") else p.info["name"], p.info["name"])
                          for p in procs if p.info["name"]], cutoff=0.6)
    if not m:
        raise ValueError(f"nie widzę procesu „{name}”")
    exe = m[2]
    if force:
        n = 0
        for p in procs:
            if p.info["name"] == exe:
                p.kill()
                n += 1
        return f"ubito {n} proces(ów) {exe}"
    n = 0
    for w in _windows():
        if w["process"] == exe:
            user32.PostMessageW(w["hwnd"], 0x0010, 0, 0)
            n += 1
    return f"poproszono {exe} o zamknięcie ({n} okien) — jeśli ma niezapisane rzeczy, sam zapyta"


# ---------------------------------------------------------------- aplikacje i przeglądarka
_APPS: list[tuple[str, str]] | None = None


def _apps() -> list[tuple[str, str]]:
    """(nazwa, cel uruchomienia): skróty z Menu Start + aplikacje ze sklepu (Get-StartApps)."""
    global _APPS
    if _APPS is None:
        apps = []
        for base in (Path(os.environ.get("ProgramData", "C:/ProgramData")) / "Microsoft/Windows/Start Menu/Programs",
                     Path(os.environ.get("APPDATA", "")) / "Microsoft/Windows/Start Menu/Programs"):
            for lnk in base.rglob("*.lnk"):
                if not re.search(r"(?i)uninstall|odinstaluj|readme|help|pomoc", lnk.stem):
                    apps.append((lnk.stem, str(lnk)))
        try:
            r = ps("Get-StartApps | ConvertTo-Json -Compress", timeout=15)
            for a in json.loads(r.stdout or "[]"):
                apps.append((a["Name"], f"shell:AppsFolder\\{a['AppID']}"))
        except Exception:
            pass
        _APPS = apps
    return _APPS


def open_target(target: str) -> str:
    """Strona WWW, plik/folder albo program po nazwie („spotify”, „kalkulator”, „visual studio code”)."""
    t = target.strip()
    if re.match(r"(?i)^(https?://|www\.)", t) or re.fullmatch(r"(?i)[a-z0-9-]+(\.[a-z0-9-]+)+(/\S*)?", t):
        url = t if t.lower().startswith("http") else "https://" + t
        os.startfile(url)
        return f"otwarto stronę {url}"
    p = Path(os.path.expandvars(os.path.expanduser(t)))
    if p.exists():
        os.startfile(str(p))
        return f"otwarto {p}"
    aliases = {"kalkulator": "calculator", "notatnik": "notepad", "przegladarka": "chrome", "eksplorator": "explorer",
               "ustawienia": "settings", "terminal": "terminal", "menedzer zadan": "task manager", "paint": "paint"}
    q = aliases.get(norm(t), t)
    m = best_match(q, _apps(), cutoff=0.6)
    if not m:
        raise ValueError(f"nie znalazłem programu „{target}”")
    target_path = m[2]
    if target_path.startswith("shell:"):
        subprocess.Popen(["explorer.exe", target_path], creationflags=NOWIN)
    else:
        os.startfile(target_path)
    return f"uruchomiono {m[1]}"


def search_web(query: str, where: str = "google") -> str:
    from urllib.parse import quote_plus
    urls = {"google": "https://www.google.com/search?q=", "youtube": "https://www.youtube.com/results?search_query=",
            "mapy": "https://www.google.com/maps/search/", "wikipedia": "https://pl.wikipedia.org/w/index.php?search=",
            "allegro": "https://allegro.pl/listing?string="}
    base = urls.get(norm(where), urls["google"])
    os.startfile(base + quote_plus(query))
    return f"otwarto wyszukiwanie „{query}” w {where}"


def open_folder(name: str) -> str:
    known = {"pobrane": "Downloads", "downloads": "Downloads", "dokumenty": "Documents", "pulpit": "Desktop",
             "obrazy": "Pictures", "zdjecia": "Pictures", "muzyka": "Music", "wideo": "Videos", "filmy": "Videos",
             "domowy": "", "projekty": "F:/Projects"}
    k = norm(name)
    if k in known:
        p = Path(known[k]) if ":" in known[k] else HOME / known[k]
    else:
        p = Path(os.path.expandvars(os.path.expanduser(name)))
    if not p.exists():
        raise ValueError(f"nie ma folderu {p}")
    os.startfile(str(p))
    return f"otwarto folder {p}"


def find_files(query: str, where: str | None = None, limit: int = 20) -> str:
    """Pliki po nazwie (fragment, bez wielkości liter) w folderach użytkownika albo w `where`. Max ~6 s."""
    roots = [Path(where)] if where else [HOME / d for d in ("Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music")]
    q = norm(query)
    found, t0 = [], time.time()
    for root in roots:
        for dirpath, dirs, files in os.walk(root):
            dirs[:] = [d for d in dirs if not d.startswith((".", "node_modules", "$")) and d not in ("AppData", "venv", ".venv")]
            for f in files:
                if q in norm(f):
                    found.append(os.path.join(dirpath, f))
                    if len(found) >= limit:
                        break
            if len(found) >= limit or time.time() - t0 > 6:
                break
    return "\n".join(found) or f"nie znalazłem plików pasujących do „{query}”"


# ---------------------------------------------------------------- system
def system_action(action: str) -> str:
    """Nieodwracalne rzeczy — model ma najpierw zapytać człowieka o potwierdzenie (patrz prompt)."""
    if action == "lock":
        user32.LockWorkStation()
        return "ekran zablokowany"
    cmds = {
        "shutdown": ["shutdown", "/s", "/hybrid", "/t", "0"],   # /hybrid — żeby działało szybkie uruchamianie
        "restart": ["shutdown", "/r", "/t", "0"],
        "logout": ["shutdown", "/l"],
        "cancel": ["shutdown", "/a"],
        "sleep": ["rundll32.exe", "powrprof.dll,SetSuspendState", "0,1,0"],
    }
    if action not in cmds:
        raise ValueError(f"akcja: lock, {', '.join(cmds)}")
    subprocess.Popen(cmds[action], creationflags=NOWIN)
    return f"wykonano: {action}"


def system_info() -> str:
    import psutil
    vm = psutil.virtual_memory()
    du = psutil.disk_usage(str(Path(os.environ.get("SystemDrive", "C:")) / "/"))
    top = sorted(psutil.process_iter(["name", "memory_info"]), key=lambda p: -(p.info["memory_info"].rss if p.info["memory_info"] else 0))[:5]
    bat = psutil.sensors_battery()
    up = time.time() - psutil.boot_time()
    return (f"CPU {psutil.cpu_percent(interval=0.5)}%, RAM {vm.percent}% ({vm.used / 2**30:.1f}/{vm.total / 2**30:.1f} GB), "
            f"dysk systemowy wolne {du.free / 2**30:.0f} GB, działa od {up / 3600:.1f} h"
            + (f", bateria {bat.percent}% {'(ładuje)' if bat.power_plugged else ''}" if bat else ", bez baterii")
            + ". Najwięcej RAM: " + ", ".join(f"{p.info['name']} {p.info['memory_info'].rss / 2**30:.1f} GB" for p in top))


def screenshot() -> str:
    d = HOME / "Pictures" / "Wigner"
    d.mkdir(parents=True, exist_ok=True)
    path = d / f"zrzut-{time.strftime('%Y%m%d-%H%M%S')}.png"
    cmd = ("Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[System.Windows.Forms.SystemInformation]::VirtualScreen; "
          "$i=New-Object System.Drawing.Bitmap $b.Width,$b.Height; $g=[System.Drawing.Graphics]::FromImage($i); "
          f"$g.CopyFromScreen($b.Left,$b.Top,0,0,$i.Size); $i.Save('{path}')")
    ps(cmd, timeout=20)
    return f"zapisano zrzut ekranu: {path}"


def clipboard(action: str = "get", text: str | None = None) -> str:
    if action == "set":
        ps("Set-Clipboard -Value ([Console]::In.ReadToEnd())", input=text or "", timeout=10)
        return "skopiowano do schowka"
    r = ps("Get-Clipboard -Raw", timeout=10)
    return (r.stdout or "").strip()[:4000] or "schowek jest pusty"


def type_text(text: str) -> str:
    """Wpisuje tekst w aktywne okno (SendInput, Unicode — polskie znaki działają)."""
    class KI(ctypes.Structure):
        _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                    ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]

    class INP(ctypes.Structure):
        class U(ctypes.Union):
            _fields_ = [("ki", KI), ("pad", ctypes.c_byte * 32)]
        _anonymous_ = ("u",)
        _fields_ = [("type", wintypes.DWORD), ("u", U)]

    for ch in text:
        for flags in (0x0004, 0x0004 | 0x0002):   # KEYEVENTF_UNICODE, + KEYUP
            i = INP(type=1)
            i.ki = KI(0, ord(ch), flags, 0, 0)
            user32.SendInput(1, ctypes.byref(i), ctypes.sizeof(INP))
    return f"wpisano {len(text)} znaków"


# ---------------------------------------------------------------- notatki
def note(action: str, list: str = "notatki", text: str | None = None) -> str:
    """Listy w data/notes/<lista>.md: add / read / remove (fragment tekstu) / clear."""
    NOTES.mkdir(parents=True, exist_ok=True)
    f = NOTES / f"{norm(list).replace(' ', '-') or 'notatki'}.md"
    lines = f.read_text(encoding="utf-8").splitlines() if f.exists() else []
    if action == "add":
        if not text:
            raise ValueError("brak tekstu")
        lines.append(f"- {text.strip()}  ({time.strftime('%d.%m %H:%M')})")
    elif action == "remove":
        q = norm(text or "")
        before = len(lines)
        lines = [ln for ln in lines if q not in norm(ln)]
        if len(lines) == before:
            return f"nie ma na liście „{list}” nic z „{text}”"
    elif action == "clear":
        lines = []
    elif action != "read":
        raise ValueError("akcja: add / read / remove / clear")
    if action != "read":
        f.write_text("\n".join(lines) + ("\n" if lines else ""), encoding="utf-8")
    items = [re.sub(r"\s+\(\d\d\.\d\d \d\d:\d\d\)$", "", ln[2:]) for ln in lines]
    return f"lista „{list}” ({len(items)}): " + ("; ".join(items) if items else "pusta")


# ---------------------------------------------------------------- PowerShell — pełna władza
def powershell(command: str, timeout_s: int = 30) -> str:
    r = ps(command, timeout=max(1, min(int(timeout_s), 300)))
    out = (r.stdout or "").strip()
    err = (r.stderr or "").strip()
    return (f"kod wyjścia {r.returncode}\n" + (f"STDOUT:\n{out[-3500:]}\n" if out else "")
            + (f"STDERR:\n{err[-1500:]}" if err else "")).strip()


# ---------------------------------------------------------------- definicje dla MCP
def S(props: dict, required: list[str] | None = None) -> dict:
    return {"type": "object", "properties": props, "required": required or [], "additionalProperties": False}


TOOLS = {
    "media": (media, "Sterowanie odtwarzaniem (cokolwiek gra: Spotify, YouTube, TIDAL…).",
              S({"action": {"type": "string", "enum": list(VK)}}, ["action"])),
    "volume": (volume, "Głośność systemu: ustaw (set 0-100), zmień o (change ±N), wycisz (mute). Bez argumentów — odczyt.",
               S({"set": {"type": "integer"}, "change": {"type": "integer"}, "mute": {"type": "boolean"}})),
    "now_playing": (now_playing, "Co teraz gra (z tytułów okien odtwarzaczy).", S({})),
    "open": (open_target, "Otwórz program po nazwie, stronę WWW albo plik/folder.",
             S({"target": {"type": "string"}}, ["target"])),
    "search_web": (search_web, "Otwórz wyszukiwanie w przeglądarce: google, youtube, mapy, wikipedia, allegro.",
                   S({"query": {"type": "string"}, "where": {"type": "string"}}, ["query"])),
    "list_windows": (list_windows, "Lista otwartych okien (tytuł + proces).", S({})),
    "window": (window, "Okno: focus / minimize / maximize / close (close = grzeczne zamknięcie, program może pytać o zapis).",
               S({"action": {"type": "string", "enum": ["focus", "minimize", "maximize", "close"]},
                  "title": {"type": "string"}}, ["action", "title"])),
    "close_app": (close_app, "Zamknij program (grzecznie; force=true ubija bez pytania o zapis).",
                  S({"name": {"type": "string"}, "force": {"type": "boolean"}}, ["name"])),
    "open_folder": (open_folder, "Otwórz folder: pobrane, dokumenty, pulpit, obrazy, muzyka, wideo, projekty albo ścieżkę.",
                    S({"name": {"type": "string"}}, ["name"])),
    "find_files": (find_files, "Znajdź pliki po fragmencie nazwy w folderach użytkownika (albo w `where`).",
                   S({"query": {"type": "string"}, "where": {"type": "string"}}, ["query"])),
    "system_action": (system_action, "lock / sleep / shutdown / restart / logout / cancel (anuluj zaplanowane wyłączenie). "
                                     "NIEODWRACALNE (poza lock/cancel) — najpierw zapytaj człowieka.",
                      S({"action": {"type": "string", "enum": ["lock", "sleep", "shutdown", "restart", "logout", "cancel"]}},
                        ["action"])),
    "system_info": (system_info, "CPU, RAM, dysk, czas działania, bateria, co zjada najwięcej pamięci.", S({})),
    "screenshot": (screenshot, "Zrób zrzut ekranu (zapis w Obrazy/Wigner).", S({})),
    "clipboard": (clipboard, "Schowek: get (odczyt) albo set (wstaw tekst).",
                  S({"action": {"type": "string", "enum": ["get", "set"]}, "text": {"type": "string"}})),
    "type_text": (type_text, "Wpisz tekst w aktywne okno (jak z klawiatury).", S({"text": {"type": "string"}}, ["text"])),
    "note": (note, "Notatki i listy (np. 'zakupy', 'notatki', 'do zrobienia'): add / read / remove / clear.",
             S({"action": {"type": "string", "enum": ["add", "read", "remove", "clear"]}, "list": {"type": "string"},
                "text": {"type": "string"}}, ["action"])),
    "powershell": (powershell, "Dowolne polecenie PowerShell na komputerze użytkownika (Windows). Do wszystkiego, czego nie ma "
                               "w innych narzędziach. Zwraca kod wyjścia, stdout i stderr. Niczego nie kasuj ani nie zmieniaj "
                               "w systemie bez wyraźnej zgody człowieka.",
                   S({"command": {"type": "string"}, "timeout_s": {"type": "integer"}}, ["command"])),
}


def call(name: str, args: dict) -> tuple[bool, str]:
    t0 = time.perf_counter()
    try:
        fn = TOOLS[name][0]
        res, ok = str(fn(**(args or {}))), True
    except Exception as e:
        res, ok = f"błąd: {e}", False
    try:
        TOOLS_LOG.parent.mkdir(parents=True, exist_ok=True)
        with open(TOOLS_LOG, "a", encoding="utf-8") as f:
            f.write(json.dumps({"t": time.time(), "tool": name, "args": args, "ok": ok, "result": res[:1000],
                                "ms": round((time.perf_counter() - t0) * 1000)}, ensure_ascii=False) + "\n")
    except OSError:
        pass
    return ok, res


def serve():
    """MCP po stdio: initialize, tools/list, tools/call."""
    stdin = open(sys.stdin.fileno(), encoding="utf-8", closefd=False)
    out = open(sys.stdout.fileno(), "w", encoding="utf-8", closefd=False, buffering=1)

    def reply(mid, result=None, error=None):
        msg = {"jsonrpc": "2.0", "id": mid}
        msg.update({"error": error} if error else {"result": result})
        out.write(json.dumps(msg, ensure_ascii=False) + "\n")
        out.flush()

    for line in stdin:
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        mid, method, params = msg.get("id"), msg.get("method"), msg.get("params") or {}
        if mid is None:
            continue   # notyfikacje (notifications/initialized itp.)
        try:
            if method == "initialize":
                reply(mid, {"protocolVersion": params.get("protocolVersion", "2025-06-18"),
                            "capabilities": {"tools": {}}, "serverInfo": {"name": "wigner-pc", "version": "0.1"}})
            elif method == "tools/list":
                reply(mid, {"tools": [{"name": n, "description": d, "inputSchema": sch} for n, (_, d, sch) in TOOLS.items()]})
            elif method == "tools/call":
                ok, res = call(params.get("name"), params.get("arguments") or {})
                reply(mid, {"content": [{"type": "text", "text": res}], "isError": not ok})
            elif method == "ping":
                reply(mid, {})
            else:
                reply(mid, error={"code": -32601, "message": f"nieznana metoda {method}"})
        except Exception as e:
            reply(mid, error={"code": -32603, "message": f"{e}\n{traceback.format_exc()[-500:]}"})


if __name__ == "__main__":
    if sys.argv[1:2] == ["call"]:
        sys.stdout.reconfigure(encoding="utf-8")
        print(call(sys.argv[2], json.loads(sys.argv[3]) if len(sys.argv) > 3 else {}))
    else:
        serve()
