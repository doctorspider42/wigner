"""Czytelny podgląd logu sesji asystenta (data/logs/*.jsonl).

  python tools/show_log.py                 # ostatnia sesja
  python tools/show_log.py --full          # z pełnymi promptami i odpowiedziami Claude'a
  python tools/show_log.py --last 15       # tylko ostatnie 15 minut
  python tools/show_log.py -f              # na żywo (jak tail -f)
  python tools/show_log.py data/logs/20261127-235959-1234.jsonl
"""
from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

LOGS = Path(__file__).resolve().parent.parent / "data" / "logs"
SKIP = {"level", "voice"}


def fmt(e: dict, full: bool) -> str | None:
    t = time.strftime("%H:%M:%S", time.localtime(e["t"])) + f".{int(e['t'] % 1 * 1000):03d}"
    k = e["type"]
    if k in SKIP:
        return None
    g = e.get
    s = {
        "session": lambda: f"🚀 START pid={g('pid')} argv={' '.join(g('argv', []))} ustawienia={g('settings')}",
        "log": lambda: f"{g('icon')} {g('msg')}",
        "status": lambda: f"⏳ {g('msg')}",
        "ready": lambda: "🟢 gotowy",
        "vad": lambda: "🎤 ▶ mowa" if g("active") else "🎤 ■ koniec mowy",
        "segment": lambda: (f"✂️ segment {g('dur_s')} s → Whisper"
                            + (f"  [tryb rozmowy: {g('conversation_s')} s po odpowiedzi]" if g("conversation_s") is not None else "")
                            + (f"  🎧 data/segments/{g('wav')}" if g("wav") else "")),
        "segment_dropped": lambda: f"🗑️ segment {g('dur_s')} s odrzucony: {g('why')}",
        "asr": lambda: f"📝 Whisper ({g('ms'):.0f} ms): {g('text')!r}",
        "asr_dropped": lambda: f"🗑️ Whisper odrzucony ({g('why')}): {g('raw')!r} no_speech={g('no_speech')}",
        "gate": lambda: f"🚦 {'DO MNIE' if g('directed') else 'nie do mnie'} p={g('p'):.2f} {g('signals')} ({g('ms'):.0f} ms)",
        "respond_queued": lambda: f"⏸️ odpowiedź w kolejce: {g('why')}",
        "brain_start": lambda: f"🧠 Claude start (runda {g('round')})",
        "tool_call": lambda: f"🛠️ {g('brain')} woła {g('tool')} {g('input') or ''}",
        "tool_result": lambda: f"🛠️ {'💥 ' if g('error') else ''}wynik: {str(g('result'))[:200]!r}",
        "codex_server_request": lambda: f"🛂 Codex prosi o zgodę: {g('method')}",
        "hue": lambda: (f"💡 {g('target')}: {g('command')} → {g('state')} ({g('ms')} ms)" if g("ok")
                        else f"💡💥 {g('target')}: {g('command')} — {g('error')}"),
        "interrupted": lambda: f"✋ PRZERWANE: {g('why')} | zdążył powiedzieć: {g('played')!r}",
        "barge_check": lambda: f"👂 w trakcie mówienia usłyszał {g('heard')!r} → własne {g('own')} → {'PRZERWIJ' if g('hit') else 'nic'}",
        "brain_config": lambda: f"🧠 mózg: {g('brain')} / {g('model')} / effort {g('effort')} / myślenie {'tak' if g('thinking') else 'nie'}",
        "brain_session": lambda: f"🧠 nowy proces Claude'a pid={g('pid')} ({g('why')})",
        "brain_warm": lambda: f"🧠 rozgrzany w {g('secs')} s",
        "brain_tag": lambda: f"🏷️ tag od Claude'a: {g('tag')}",
        "tts_text": lambda: f"🔊   napisy: {g('text')!r}",
        "tts_first_audio": lambda: f"⏱️ PIERWSZY DŹWIĘK: {g('since_speech_end_s')} s od końca twojej wypowiedzi "
                                   f"({g('since_brain_start_s')} s od startu Claude'a)",
        "brain_debug": lambda: (f"🧠 Claude [{g('mode', '?')}] 1. słowo {g('ttft_s')} s, całość {g('secs')} s, api {g('api_ms')} ms, "
                                f"tura {g('turn')}, model={g('model')}, imię={g('name')}"
                                + (f", narzędzia {g('tools')}" if g("tools") else "")
                                + (f"\n      PROMPT:\n{indent(g('prompt', ''))}\n      ODPOWIEDŹ:\n{indent(g('stdout', ''))}" if full else
                                   f" → {(g('stdout') or '').strip()[:140]!r}")
                                + (f"\n      STDERR: {g('stderr')[-400:]}" if g("stderr") else "")
                                + (f"\n      BŁĄD: {g('error')}" if g("error") else "")),
        "brain_end": lambda: f"🤖 {'[CISZA]' if g('silent') else g('reply')}  ({g('secs')} s)",
        "tts_engine": lambda: f"🔈 silnik: {g('engine')}" + (f" ({g('why')})" if g("why") else ""),
        "tts_start": lambda: f"🔊 ▶ mówi: {g('text')!r}",
        "tts_chunk": lambda: f"🔊   zdanie {g('i')}: synteza {g('synth_s')} s → {g('audio_s')} s audio: {g('text')!r}",
        "tts_end": lambda: "🔊 ■ koniec mówienia",
        "timer": lambda: f"⏲️ minutnik {g('secs')} s: {g('what')}",
        "timer_ring": lambda: f"⏰ {g('what')}" + (f"  (spóźnione {g('late_s')} s)" if (g("late_s") or 0) > 5 else ""),
        "operator_start": lambda: f"🖱️ OPERATOR {g('brain')}/{g('model')} przejmuje pulpit: {g('task')}",
        "operator_end": lambda: f"🖱️ operator skończył po {g('secs')} s" + (" (ZATRZYMANY)" if g("interrupted") else ""),
        "reminders": lambda: f"📅 przypomnienia ({len(g('items') or [])}): " + "; ".join(r.get("label", r.get("text", "")) for r in g("items") or []),
        "mcp_status": lambda: f"🔌 MCP w sesji {g('brain')}: " + ", ".join(f"{s['name']}={s['status']}" for s in g("servers") or [])
                              + f" ({len(g('tools') or [])} narzędzi)" + (f" BŁĄD: {g('error')}" if g("error") else ""),
        "mcp": lambda: "🔌 serwery MCP: " + ", ".join(f"{s['name']}{'' if s.get('enabled') else ' (wył.)'}" for s in g("servers") or []),
        "devices": lambda: f"🎙️ mikrofon: {g('current')}",
        "name": lambda: f"🏷️ imię: {g('name')}",
        "error": lambda: f"💥 BŁĄD: {g('msg')}",
        "crash": lambda: f"💀 CRASH w wątku {g('thread')}: {g('error')}\n{g('traceback')}",
    }.get(k, lambda: f"{k} {json.dumps({x: y for x, y in e.items() if x not in ('t', 'type', 'th')}, ensure_ascii=False)[:200]}")
    th = e.get("th", "")
    th = f" [{th}]" if th and th != "MainThread" else ""
    return f"{t}{th} {s()}"


def indent(s: str) -> str:
    return "\n".join("        " + line for line in s.splitlines())


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("file", nargs="?")
    ap.add_argument("--full", action="store_true")
    ap.add_argument("--last", type=float, help="tylko ostatnie N minut")
    ap.add_argument("-f", "--follow", action="store_true")
    a = ap.parse_args()
    path = Path(a.file) if a.file else max(LOGS.glob("*.jsonl"), key=lambda p: p.stat().st_mtime, default=None)
    if not path:
        raise SystemExit(f"brak logów w {LOGS}")
    print(f"── {path}")
    since = time.time() - a.last * 60 if a.last else 0
    with open(path, encoding="utf-8") as f:
        while True:
            line = f.readline()
            if not line:
                if not a.follow:
                    break
                time.sleep(0.3)
                continue
            try:
                e = json.loads(line)
            except ValueError:
                continue
            if e.get("t", 0) >= since and (out := fmt(e, a.full)):
                print(out, flush=True)


if __name__ == "__main__":
    main()
