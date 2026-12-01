"""Nakładka „Wigner steruje komputerem”: świecąca ramka dookoła ekranu + pigułka z informacją.

Odpala ją pc_tools przy pierwszym ruchu myszy/klawiatury wykonanym przez AI. Twój PRAWDZIWY klik
albo Esc kończy imprezę: hooki niskiego poziomu odróżniają człowieka od AI, bo zdarzenia wysłane
programowo (SendInput / mouse_event) Windows oznacza flagą INJECTED. Wtedy:
  - zapisuje data/takeover_stop (pc_tools odmawia kolejnych ruchów),
  - wysyła {"cmd": "stop_takeover"} do asystenta (przerywa mózg i mowę),
  - pokazuje „Zatrzymano” i znika.
Sama znika, gdy AI przez 15 s nic nie robi (data/takeover.json = bicie serca).
Okno jest przezroczyste dla myszy i wyłączone z przechwytywania ekranu, więc nie zasłania
zrzutów, które ogląda model.

Ramkę da się wyłączyć (preferencje widgetu → „ramka sterowania”, `takeover_overlay` w data/settings.json).
Wtedy pc_tools odpala `--headless`: bez okna, ale z tymi samymi hookami, więc klik/Esc dalej hamuje.

  python takeover.py          # ręczny podgląd (zniknie po 15 s bez bicia serca)
  python takeover.py --headless
"""
from __future__ import annotations

import ctypes
import json
import math
import os
import socket
import threading
import time
from ctypes import wintypes
from pathlib import Path

DATA = Path(__file__).parent / "data"
HEART = DATA / "takeover.json"
STOP = DATA / "takeover_stop"
PIDF = DATA / "takeover.pid"
IDLE_S = 15.0

user32 = ctypes.windll.user32
try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception:
    pass

TRANSPARENT = "#010203"
GLOW = [(0, "#6FE7FF"), (2, "#3FA9C9"), (4, "#2A6F8F"), (7, "#1A3E55"), (10, "#0E2030")]


def heartbeat_age() -> float:
    try:
        return time.time() - json.loads(HEART.read_text(encoding="utf-8"))["t"]
    except (OSError, ValueError, KeyError):
        return 0.0 if time.time() - START < IDLE_S else 999.0


START = time.time()


class Hooks(threading.Thread):
    """WH_KEYBOARD_LL + WH_MOUSE_LL w osobnym wątku z własną pętlą komunikatów."""

    def __init__(self, on_stop):
        super().__init__(daemon=True, name="hooks")
        self.on_stop = on_stop
        self.tid = None

    def run(self):
        self.tid = ctypes.windll.kernel32.GetCurrentThreadId()
        LRESULT = ctypes.c_ssize_t
        HOOKPROC = ctypes.WINFUNCTYPE(LRESULT, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM)
        user32.CallNextHookEx.argtypes = [ctypes.c_void_p, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM]
        user32.CallNextHookEx.restype = LRESULT
        user32.SetWindowsHookExW.argtypes = [ctypes.c_int, HOOKPROC, wintypes.HINSTANCE, wintypes.DWORD]
        user32.SetWindowsHookExW.restype = ctypes.c_void_p

        class KB(ctypes.Structure):
            _fields_ = [("vk", wintypes.DWORD), ("scan", wintypes.DWORD), ("flags", wintypes.DWORD),
                        ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]

        class MS(ctypes.Structure):
            _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long), ("data", wintypes.DWORD), ("flags", wintypes.DWORD),
                        ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]

        def kb(code, wp, lp):
            if code == 0 and wp in (0x0100, 0x0104):          # WM_KEYDOWN / WM_SYSKEYDOWN
                k = ctypes.cast(lp, ctypes.POINTER(KB)).contents
                if k.vk == 0x1B and not (k.flags & 0x10):     # Esc, nie wstrzyknięty
                    self.on_stop("Esc")
            return user32.CallNextHookEx(None, code, wp, lp)

        def ms(code, wp, lp):
            if code == 0 and wp in (0x0201, 0x0204, 0x0207):  # lewy / prawy / środkowy w dół
                m = ctypes.cast(lp, ctypes.POINTER(MS)).contents
                if not (m.flags & 0x01):                      # LLMHF_INJECTED — to nie AI
                    self.on_stop("klik")
            return user32.CallNextHookEx(None, code, wp, lp)

        self._kb, self._ms = HOOKPROC(kb), HOOKPROC(ms)   # referencje, żeby GC nie zjadł
        user32.SetWindowsHookExW(13, self._kb, None, 0)
        user32.SetWindowsHookExW(14, self._ms, None, 0)
        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            user32.TranslateMessage(ctypes.byref(msg))
            user32.DispatchMessageW(ctypes.byref(msg))


def tell_assistant(why: str):
    try:
        with socket.create_connection(("127.0.0.1", 47800), timeout=1) as s:
            s.sendall((json.dumps({"cmd": "stop_takeover", "why": why}) + "\n").encode())
            time.sleep(0.1)
    except OSError:
        pass


def headless():
    """Bez ramki i pigułki (preferencje: „ramka sterowania” wyłączona), ale hamulec zostaje:
    prawdziwy klik albo Esc dalej zatrzymuje AI. Kończy się tak samo: 15 s bez bicia serca albo stop."""
    DATA.mkdir(parents=True, exist_ok=True)
    PIDF.write_text(str(os.getpid()))
    stopped = threading.Event()

    def on_stop(why):
        if stopped.is_set():
            return
        stopped.set()
        STOP.write_text(json.dumps({"t": time.time(), "why": why}), encoding="utf-8")
        tell_assistant(why)

    hooks = Hooks(on_stop)
    hooks.start()
    try:
        while not stopped.is_set() and heartbeat_age() <= IDLE_S:
            time.sleep(0.2)
    finally:
        if hooks.tid:
            user32.PostThreadMessageW(hooks.tid, 0x0012, 0, 0)   # WM_QUIT
        try:
            if PIDF.read_text().strip() == str(os.getpid()):
                PIDF.unlink()
        except OSError:
            pass


def main():
    import tkinter as tk

    DATA.mkdir(parents=True, exist_ok=True)
    PIDF.write_text(str(os.getpid()))
    x0, y0 = user32.GetSystemMetrics(76), user32.GetSystemMetrics(77)
    W, H = user32.GetSystemMetrics(78), user32.GetSystemMetrics(79)

    root = tk.Tk()
    root.overrideredirect(True)
    root.geometry(f"{W}x{H}+{x0}+{y0}")
    root.configure(bg=TRANSPARENT)
    root.attributes("-transparentcolor", TRANSPARENT)
    root.attributes("-topmost", True)
    cv = tk.Canvas(root, width=W, height=H, bg=TRANSPARENT, highlightthickness=0)
    cv.pack()
    root.update_idletasks()

    hwnd = user32.GetParent(root.winfo_id()) or root.winfo_id()
    GWL_EXSTYLE = -20
    ex = user32.GetWindowLongW(hwnd, GWL_EXSTYLE)
    user32.SetWindowLongW(hwnd, GWL_EXSTYLE, ex | 0x80000 | 0x20 | 0x80 | 0x08000000)  # layered, transparent, toolwindow, noactivate
    try:
        user32.SetWindowDisplayAffinity(hwnd, 0x11)    # WDA_EXCLUDEFROMCAPTURE — model nie widzi nakładki
    except Exception:
        pass

    # ramka z „poświatą”: kilka linii od jasnej do ciemnej
    for inset, col in GLOW[::-1]:
        cv.create_rectangle(inset + 1, inset + 1, W - inset - 2, H - inset - 2, outline=col, width=2)
    # wędrujący błysk po obwodzie
    comet = [cv.create_line(0, 0, 0, 0, fill=c, width=w, capstyle="round") for c, w in (("#1E6E8C", 9), ("#6FE7FF", 5), ("#E6FBFF", 2))]
    # pigułka u góry
    pw, ph = 470, 40
    px, py = (W - pw) // 2, 18
    r = ph // 2
    pts = []
    for i in range(0, 181, 15):
        a = math.radians(90 + i)
        pts += [px + r + r * math.cos(a), py + r - r * math.sin(a)]
    for i in range(0, 181, 15):
        a = math.radians(270 + i)
        pts += [px + pw - r + r * math.cos(a), py + r - r * math.sin(a)]
    pill = cv.create_polygon(pts, fill="#0B0E17", outline="#2A6F8F", width=1.5, smooth=False)
    dot = cv.create_oval(px + 18, py + ph / 2 - 5, px + 28, py + ph / 2 + 5, fill="#6FE7FF", outline="")
    label = cv.create_text(px + 40, py + ph / 2, anchor="w", fill="#ECEFF7", font=("Segoe UI", 11),
                           text="Wigner steruje komputerem")
    hint = cv.create_text(px + pw - 18, py + ph / 2, anchor="e", fill="#7A8297", font=("Segoe UI", 10),
                          text="Esc albo klik = stop")

    state = {"stopped": None, "t_stop": 0.0}

    def on_stop(why):
        if state["stopped"]:
            return
        state["stopped"] = why
        state["t_stop"] = time.time()
        STOP.write_text(json.dumps({"t": time.time(), "why": why}), encoding="utf-8")
        threading.Thread(target=tell_assistant, args=(why,), daemon=True).start()

    hooks = Hooks(on_stop)
    hooks.start()

    def perimeter(t):
        L = 2 * (W + H)
        d = (t % 1.0) * L
        if d < W:
            return d, 3
        d -= W
        if d < H:
            return W - 3, d
        d -= H
        if d < W:
            return W - d, H - 3
        return 3, H - (d - W)

    def tick():
        now = time.time()
        if state["stopped"]:
            cv.itemconfigure(label, text="Zatrzymano — przejmujesz stery", fill="#FF8A9C")
            cv.itemconfigure(hint, text="")
            cv.itemconfigure(dot, fill="#FF6B81")
            cv.itemconfigure(pill, outline="#FF6B81")
            for c in comet:
                cv.coords(c, 0, 0, 0, 0)
            if now - state["t_stop"] > 1.4:
                root.destroy()
                return
        else:
            if heartbeat_age() > IDLE_S:
                root.destroy()
                return
            t = (now - START) / 6.0
            pts = [perimeter(t - k * 0.004) for k in range(0, 14)]
            for c in comet:
                cv.coords(c, *[v for p in pts for v in p])
            pulse = 0.5 + 0.5 * math.sin(now * 4)
            cv.itemconfigure(dot, fill="#6FE7FF" if pulse > 0.5 else "#2A6F8F")
        root.after(33, tick)

    tick()
    try:
        root.mainloop()
    finally:
        if hooks.tid:
            user32.PostThreadMessageW(hooks.tid, 0x0012, 0, 0)   # WM_QUIT
        try:
            if PIDF.read_text().strip() == str(os.getpid()):
                PIDF.unlink()
        except OSError:
            pass


if __name__ == "__main__":
    import sys
    headless() if "--headless" in sys.argv else main()
