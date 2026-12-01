"""Serwer zgód dla mózgu w trybie „pełny agent” (MCP po stdio, `--permission-prompt-tool mcp__zgoda__pytaj`).

Claude Code woła go przed każdym narzędziem spoza listy automatycznie dozwolonych (Bash, Write, Edit…).
Pytamy człowieka przez asystenta: wysyłamy {"cmd": "perm_ask", …} na szynę zdarzeń (127.0.0.1:47800),
asystent pokazuje okienko w widgecie i pyta głosem, a my czekamy na zdarzenie `perm_done` z naszym id.
Brak odpowiedzi w PERM_TIMEOUT_S, brak asystenta albo błąd = odmowa. Nigdy nie zgadzamy się sami.

Odpowiedź dla Claude Code (tekst JSON): {"behavior": "allow", "updatedInput": …} albo {"behavior": "deny", "message": …}.
"""
from __future__ import annotations

import json
import os
import socket
import sys
import time
import uuid

BUS = ("127.0.0.1", int(os.environ.get("WIGNER_BUS_PORT", "47800")))
PERM_TIMEOUT_S = 75   # asystent sam zamyka prośbę po 60 s; tu tylko zapas na wypadek jego śmierci

TOOL = {
    "name": "pytaj",
    "description": "Pyta człowieka o zgodę na narzędzie (wewnętrzne — woła je Claude Code, nie model).",
    "inputSchema": {"type": "object", "properties": {"tool_name": {"type": "string"}, "input": {"type": "object"},
                                                     "tool_use_id": {"type": "string"}},
                    "required": ["tool_name", "input"]},
}


def deny(msg: str) -> dict:
    return {"behavior": "deny", "message": msg}


def ask(tool: str, inp: dict) -> dict:
    rid = uuid.uuid4().hex[:12]
    try:
        s = socket.create_connection(BUS, timeout=3)
    except OSError:
        return deny("Nie ma jak zapytać człowieka (asystent nie odpowiada) — nie robię tego.")
    s.settimeout(1.0)
    try:
        s.sendall((json.dumps({"cmd": "perm_ask", "id": rid, "tool": tool, "input": inp}, ensure_ascii=False) + "\n").encode())
        buf, end = b"", time.time() + PERM_TIMEOUT_S
        while time.time() < end:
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
        return deny("Brak odpowiedzi człowieka — nie robię tego.")
    finally:
        s.close()


def serve():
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
            continue
        try:
            if method == "initialize":
                reply(mid, {"protocolVersion": params.get("protocolVersion", "2025-06-18"),
                            "capabilities": {"tools": {}}, "serverInfo": {"name": "wigner-zgoda", "version": "0.1"}})
            elif method == "tools/list":
                reply(mid, {"tools": [TOOL]})
            elif method == "tools/call":
                a = params.get("arguments") or {}
                res = ask(str(a.get("tool_name") or "?"), a.get("input") or {})
                reply(mid, {"content": [{"type": "text", "text": json.dumps(res, ensure_ascii=False)}]})
            elif method == "ping":
                reply(mid, {})
            else:
                reply(mid, error={"code": -32601, "message": f"nieznana metoda {method}"})
        except Exception as e:  # noqa: BLE001
            reply(mid, {"content": [{"type": "text", "text": json.dumps(deny(f"błąd zgody: {e}"), ensure_ascii=False)}]})


if __name__ == "__main__":
    serve()
