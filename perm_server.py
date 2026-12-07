"""Serwer zgód dla mózgu w trybie „pełny agent” (MCP po stdio, `--permission-prompt-tool mcp__zgoda__pytaj`).

Claude Code woła go przed każdym narzędziem spoza listy automatycznie dozwolonych (Bash, Write, Edit…).
Pytamy człowieka przez asystenta: wysyłamy {"cmd": "perm_ask", …} na szynę zdarzeń (127.0.0.1:47800),
asystent pokazuje okienko w widgecie i pyta głosem, a my czekamy na zdarzenie `perm_done` z naszym id.
Czekamy do decyzji lub anulowania. Utrata połączenia oznacza odmowę. Nigdy nie zgadzamy się sami.

Odpowiedź dla Claude Code (tekst JSON): {"behavior": "allow", "updatedInput": …} albo {"behavior": "deny", "message": …}.
"""
from __future__ import annotations

import json
import os
import socket
import sys
import threading
import time
import uuid

BUS = ("127.0.0.1", int(os.environ.get("WIGNER_BUS_PORT", "47800")))


TOOL = {
    "name": "pytaj",
    "description": "Pyta człowieka o zgodę na narzędzie (wewnętrzne — woła je Claude Code, nie model).",
    "inputSchema": {"type": "object", "properties": {"tool_name": {"type": "string"}, "input": {"type": "object"},
                                                     "tool_use_id": {"type": "string"}},
                    "required": ["tool_name", "input"]},
}


def deny(msg: str) -> dict:
    return {"behavior": "deny", "message": msg}


def ask(tool: str, inp: dict, cancelled: threading.Event, progress) -> dict:
    rid = uuid.uuid4().hex[:12]
    try:
        s = socket.create_connection(BUS, timeout=3)
    except OSError:
        return deny("Nie ma jak zapytać człowieka (asystent nie odpowiada) — nie robię tego.")
    s.settimeout(1.0)
    try:
        s.sendall((json.dumps({"cmd": "perm_ask", "id": rid, "tool": tool, "input": inp}, ensure_ascii=False) + "\n").encode())
        buf = b""
        heartbeat = time.monotonic()
        while not cancelled.is_set():
            if time.monotonic() - heartbeat >= 10:
                progress()
                heartbeat = time.monotonic()
            try:
                chunk = s.recv(65536)
            except socket.timeout:
                continue
            if not chunk:
                break
            buf += chunk
            *lines, buf = buf.split(b"\n")
            for line in lines:
                if b'"perm_done"' not in line or rid.encode() not in line:
                    continue   # szybki filtr — szyna leci też poziomem mikrofonu itp.
                try:
                    ev = json.loads(line)
                except ValueError:
                    continue
                if ev.get("type") == "perm_done" and ev.get("id") == rid:
                    if ev.get("decision") in ("allow", "always"):
                        return {"behavior": "allow", "updatedInput": inp}
                    return deny(ev.get("message") or "Człowiek nie zgodził się na to. Nie próbuj obejść — zapytaj, co zrobić inaczej.")
        return deny("Anulowano żądanie lub utracono połączenie z asystentem.")
    finally:
        s.close()


def serve():
    stdin = open(sys.stdin.fileno(), encoding="utf-8", closefd=False)
    out = open(sys.stdout.fileno(), "w", encoding="utf-8", closefd=False, buffering=1)

    write_lock = threading.Lock()
    pending = {}

    def send(msg):
        with write_lock:
            out.write(json.dumps(msg, ensure_ascii=False) + "\n")
            out.flush()

    def reply(mid, result=None, error=None):
        msg = {"jsonrpc": "2.0", "id": mid}
        msg.update({"error": error} if error else {"result": result})
        send(msg)

    def wait_for_answer(mid, params, cancelled):
        token = (params.get("_meta") or {}).get("progressToken")
        count = 0

        def progress():
            nonlocal count
            count += 1
            if token is not None:
                send({"jsonrpc": "2.0", "method": "notifications/progress",
                      "params": {"progressToken": token, "progress": count, "message": "Czekam na decyzję"}})

        try:
            a = params.get("arguments") or {}
            res = ask(str(a.get("tool_name") or "?"), a.get("input") or {}, cancelled, progress)
        except Exception as e:
            res = deny(f"błąd zgody: {e}")
        finally:
            pending.pop(mid, None)
        if not cancelled.is_set():
            reply(mid, {"content": [{"type": "text", "text": json.dumps(res, ensure_ascii=False)}]})

    for line in stdin:
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        mid, method, params = msg.get("id"), msg.get("method"), msg.get("params") or {}
        if method == "notifications/cancelled":
            if event := pending.get(params.get("requestId")):
                event.set()
            continue
        if mid is None:
            continue
        try:
            if method == "initialize":
                reply(mid, {"protocolVersion": params.get("protocolVersion", "2025-06-18"),
                            "capabilities": {"tools": {}}, "serverInfo": {"name": "wigner-zgoda", "version": "0.1"}})
            elif method == "tools/list":
                reply(mid, {"tools": [TOOL]})
            elif method == "tools/call":
                cancelled = pending[mid] = threading.Event()
                threading.Thread(target=wait_for_answer, args=(mid, params, cancelled), daemon=True).start()
            elif method == "ping":
                reply(mid, {})
            else:
                reply(mid, error={"code": -32601, "message": f"nieznana metoda {method}"})
        except Exception as e:  # noqa: BLE001
            reply(mid, {"content": [{"type": "text", "text": json.dumps(deny(f"błąd zgody: {e}"), ensure_ascii=False)}]})


if __name__ == "__main__":
    serve()
