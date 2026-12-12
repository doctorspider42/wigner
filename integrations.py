"""Integracje z okna preferencji: gotowce (Pamięć, Pliki, Home Assistant) i własne serwery MCP.

Wszystko ląduje w data/mcp_servers.json (format Claude Code + nasze pola: preset, description,
allow, disabled). UI nigdy nie dostaje sekretów: tokeny i wartości zmiennych idą jako „••••”,
a puste pole w formularzu przy edycji znaczy „zostaw, jak było”.
"""
from __future__ import annotations

import json
import os
import re
import shlex
from pathlib import Path

import brain

MASK = "••••"
PRESETS = {
    "zitter": {
        "description": "Sterowanie przeglądarką Zitter. Do pracy na kartach używaj list_tabs i read_page, "
                       "do nowych stron open_tab. Klikaj i wypełniaj pola według ID z ostatniego read_page. "
                       "Po nawigacji lub wygaśnięciu ID odczytaj stronę ponownie. Sprawdzaj efekt akcji. "
                       "Gdy profil jest odłączony, poproś o włączenie Zitter Browser Bridge w tym profilu.",
    },
    "mem": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-memory"],
            "description": "trwała pamięć o domownikach i ich preferencjach"},
    "files": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem"],
              "description": "czytanie i zapis plików w wybranym folderze"},
}
NAME_RE = re.compile(r"^[a-z0-9][a-z0-9_-]{0,39}$")


def preset_of(cfg: dict) -> str:
    if cfg.get("preset"):
        return cfg["preset"]
    args = " ".join(cfg.get("args") or [])
    if "server-memory" in args:
        return "mem"
    if "server-filesystem" in args:
        return "files"
    if cfg.get("url") and ("homeassistant" in cfg["url"] or "/api/mcp" in cfg["url"]):
        return "ha"
    return "custom"


def to_ui(name: str, cfg: dict) -> dict:
    """Pola formularza dla UI — bez sekretów."""
    p = preset_of(cfg)
    args = list(cfg.get("args") or [])
    out = {"preset": p, "allow": cfg.get("allow", True), "url": cfg.get("url", ""),
           "has_secret": bool(cfg.get("headers") or cfg.get("env"))}
    if p == "files":
        base = PRESETS["files"]["args"]
        out["folder"] = " ".join(args[len(base):]) if args[:len(base)] == base else ""
    if p == "custom" and not cfg.get("url"):
        out["command"] = " ".join([cfg.get("command", "")] + [f'"{a}"' if " " in a else a for a in args]).strip()
        out["env"] = " ".join(f"{k}={MASK}" for k in (cfg.get("env") or {}))
    return out


def _parse_env(text: str, old: dict) -> dict:
    env = {}
    for part in shlex.split(text or "", posix=False):
        if "=" not in part:
            raise ValueError(f"zmienna „{part}”: format NAZWA=wartość")
        k, v = part.split("=", 1)
        v = v.strip('"')
        env[k.strip()] = old.get(k.strip(), "") if v == MASK else v
    return env


def save(form: dict) -> str:
    """Dodaj albo zmień integrację. Zwraca nazwę zapisanego serwera."""
    servers = brain.user_mcp_servers()
    name = str(form.get("name") or "").strip().lower()
    old_name = form.get("old_name")
    preset = form.get("preset") or "custom"
    if not NAME_RE.match(name) or name == "pc":
        raise ValueError("nazwa: małe litery, cyfry, - albo _ (do 40 znaków), nie „pc”")
    if name != old_name and name in servers:
        raise ValueError(f"integracja „{name}” już jest")
    old = servers.get(old_name or name, {}) if (old_name or name) in servers else {}
    cfg: dict = {}
    if preset == "zitter":
        local = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
        bridge = local / "ZitterBrowserBridge" / "venv" / "Scripts" / "zitter-browser-mcp.exe"
        if not bridge.is_file():
            raise ValueError("Brak Zitter Browser Bridge. W Zitterze otwórz Ustawienia → Asystent AI "
                             "i dodaj mostek do Codexa lub Claude Code.")
        cfg = {"command": str(bridge)}
    elif preset in PRESETS:
        cfg = {"command": PRESETS[preset]["command"], "args": list(PRESETS[preset]["args"])}
        if preset == "files":
            folder = str(form.get("folder") or "").strip()
            if not folder or not Path(folder).expanduser().is_dir():
                raise ValueError(f"nie ma folderu „{folder}”")
            cfg["args"].append(str(Path(folder).expanduser()))
    elif preset == "ha" or (preset == "custom" and form.get("url")):
        url = str(form.get("url") or "").strip()
        if not re.match(r"^https?://", url):
            raise ValueError("adres musi zaczynać się od http:// albo https://")
        cfg = {"type": "http", "url": url}
        token = str(form.get("token") or "").strip()
        if token and token != MASK:
            cfg["headers"] = {"Authorization": f"Bearer {token}"}
        elif old.get("headers"):
            cfg["headers"] = old["headers"]
        elif preset == "ha":
            raise ValueError("Home Assistant potrzebuje tokenu (Profil → Tokeny długoterminowe)")
    else:
        parts = shlex.split(str(form.get("command") or ""), posix=False)
        if not parts:
            raise ValueError("podaj polecenie, np. npx -y @modelcontextprotocol/server-github")
        cfg = {"command": parts[0], "args": [a.strip('"') for a in parts[1:]]}
        env = _parse_env(str(form.get("env") or ""), old.get("env") or {})
        if env:
            cfg["env"] = env
    desc = str(form.get("description") or "").strip() or PRESETS.get(preset, {}).get("description") or (
        "Home Assistant: czujniki, światła, rolety, ogrzewanie" if preset == "ha" else "")
    cfg.update({"preset": preset, "description": desc})
    if not form.get("allow", True):
        cfg["allow"] = False
    if old.get("disabled") and old_name == name:
        cfg["disabled"] = True
    new = {}
    for n, c in servers.items():          # zachowaj kolejność; zmiana nazwy w miejscu
        if n == old_name:
            new[name] = cfg
        elif n != name:
            new[n] = c
    if name not in new:
        new[name] = cfg
    _write(new)
    return name


def remove(name: str):
    servers = brain.user_mcp_servers()
    if name not in servers:
        raise ValueError(f"nie ma integracji „{name}”")
    del servers[name]
    _write(servers)


def _write(servers: dict):
    brain.USER_MCP_FILE.parent.mkdir(parents=True, exist_ok=True)
    tmp = brain.USER_MCP_FILE.with_suffix(".tmp")
    tmp.write_text(json.dumps({"mcpServers": servers}, ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(brain.USER_MCP_FILE)
