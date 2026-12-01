"""Zgody dla mózgu w trybie agenta: opis prośby dla człowieka, reguły „zawsze”, odpowiedź głosem.

Prośba przychodzi od perm_server.py (Claude Code → --permission-prompt-tool) jako (narzędzie, wejście).
Reguła „zawsze” jest wąska: konkretne polecenie (np. „git status”) albo folder dla zmian w plikach.
Polecenia złożone (; && | > ` $( ) i niebezpieczne (rm, del, format, powershell…) nigdy nie dostają „zawsze”.
"""
from __future__ import annotations

import json
import re
from pathlib import Path, PurePath

import fast

# pierwsze słowo, przy którym „zawsze” jest za szerokie (kasowanie, system, powłoki w powłoce, pobieranie)
DANGEROUS = {"rm", "del", "erase", "rmdir", "rd", "format", "remove-item", "ri", "shutdown", "restart-computer",
             "stop-computer", "reg", "diskpart", "dd", "mkfs", "sudo", "chmod", "chown", "schtasks", "taskkill",
             "stop-process", "kill", "set-executionpolicy", "powershell", "pwsh", "powershell.exe", "bash", "sh", "cmd",
             "cmd.exe", "curl", "wget", "iwr", "invoke-webrequest", "invoke-expression", "iex", "start-process", "mv",
             "move", "move-item", "cp", "copy", "copy-item", "git-push", "npx", "pip", "winget", "choco"}
# narzędzia, przy których „zawsze” obejmuje też drugie słowo („git status”, a nie każde „git …”)
MULTI = {"git", "npm", "pnpm", "yarn", "cargo", "dotnet", "docker", "python", "py", "uv", "node", "go", "gh"}
COMPOSITE = re.compile(r"[;&|`<>]|\$\(|\n")
FILE_TOOLS = ("Write", "Edit", "MultiEdit", "NotebookEdit")

YES = {"tak", "dawaj", "pozwalam", "zgoda", "zgadzam", "ok", "okej", "jasne", "rob", "pewnie", "mozesz", "lec", "dobra"}
NO = {"nie", "odmawiam", "stop", "anuluj", "zostaw", "czekaj", "nigdy"}
ALWAYS = {"zawsze"}


def summary(tool: str, inp: dict) -> dict:
    """Co pokazać i co powiedzieć: title, detail (kod / ścieżka), note, spoken."""
    if tool == "Bash":
        cmd = str(inp.get("command") or "").strip()
        desc = " ".join(str(inp.get("description") or "").split())
        return {"title": "Uruchomić polecenie?", "detail": cmd, "note": desc,
                "spoken": desc or f"polecenie {cmd.split()[0] if cmd.split() else ''}"}
    if tool in FILE_TOOLS:
        path = str(inp.get("file_path") or inp.get("notebook_path") or "?")
        name = PurePath(path).name
        if tool == "Write":
            body = str(inp.get("content") or "")
            return {"title": "Zapisać plik?", "detail": path, "note": f"{len(body.splitlines())} linii · {body[:160]!r}"[:220],
                    "spoken": f"zapisać plik {name}"}
        old, new = str(inp.get("old_string") or ""), str(inp.get("new_string") or "")
        note = f"„{old[:70]}” → „{new[:70]}”" if old or new else f"{len(inp.get('edits') or [])} zmian"
        return {"title": "Zmienić plik?", "detail": path, "note": note, "spoken": f"zmienić plik {name}"}
    raw = json.dumps(inp, ensure_ascii=False)
    return {"title": f"Użyć narzędzia {tool}?", "detail": raw[:400], "note": "", "spoken": f"użyć narzędzia {tool}"}


def rule_for(tool: str, inp: dict) -> dict | None:
    """Wąska reguła „zawsze” dla tej prośby albo None, gdy byłaby za szeroka."""
    if tool == "Bash":
        cmd = str(inp.get("command") or "").strip()
        toks = cmd.split()
        if not toks or COMPOSITE.search(cmd):
            return None
        first = toks[0].lower()
        if first in DANGEROUS:
            return None
        if first in MULTI:
            if len(toks) < 2 or toks[1].startswith("-") or (first == "git" and toks[1] in ("push", "reset", "clean", "rebase")):
                return None
            return {"tool": "Bash", "prefix": f"{toks[0]} {toks[1]}"}
        return {"tool": "Bash", "prefix": toks[0]}
    if tool in FILE_TOOLS:
        path = str(inp.get("file_path") or inp.get("notebook_path") or "")
        if not path:
            return None
        return {"tool": "Pliki", "dir": str(Path(path).parent)}
    return None


def rule_label(r: dict) -> str:
    if r.get("tool") == "Bash":
        return f"polecenie „{r.get('prefix')} …”"
    if r.get("tool") == "Pliki":
        return f"zmiany plików w {r.get('dir')}"
    return str(r.get("tool"))


def matches(r: dict, tool: str, inp: dict) -> bool:
    if r.get("tool") == "Bash" and tool == "Bash":
        cmd = " ".join(str(inp.get("command") or "").split())
        pre = str(r.get("prefix") or "")
        return bool(pre) and not COMPOSITE.search(cmd) and (cmd == pre or cmd.startswith(pre + " "))
    if r.get("tool") == "Pliki" and tool in FILE_TOOLS:
        path = str(inp.get("file_path") or inp.get("notebook_path") or "")
        d = str(r.get("dir") or "")
        try:
            return bool(d) and Path(path).resolve().is_relative_to(Path(d).resolve())
        except (OSError, ValueError):
            return False
    return False


def voice_decision(text: str) -> str | None:
    """Krótka odpowiedź głosem na prośbę o zgodę: allow / always / deny albo None (to nie odpowiedź)."""
    w = fast.norm_words(text)
    if not w or len(w) > 6:
        return None
    if ALWAYS & set(w) and not NO & set(w):
        return "always"
    if NO & set(w):
        return "deny"
    if YES & set(w):
        return "allow"
    return None
