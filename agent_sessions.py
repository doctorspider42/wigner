"""Lokalne rozmowy z kodem. ID aplikacji są jedynymi adresami zapisu."""
from __future__ import annotations

import json
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from contextlib import contextmanager
from pathlib import Path

import psutil

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
STATE = DATA / "agent_sessions"
CLAUDE = Path(os.environ.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude")
NOWIN = getattr(subprocess, "CREATE_NO_WINDOW", 0)
ENGINES = ("claude", "codex")
PROJECT_ROOTS = {ROOT.parent, Path.home() / "Projects", Path("F:/Projects"), Path("G:/Projects")}


def _json(obj):
    return json.dumps(obj, ensure_ascii=False)


def _load(path):
    try:
        return json.loads(path.read_bytes())
    except (OSError, ValueError):
        return {}


def _save(path, obj):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(f".{uuid.uuid4().hex}.tmp")
    tmp.write_text(_json(obj), encoding="utf-8")
    tmp.replace(path)


def _key(engine, session_id):
    if engine not in ENGINES or str(uuid.UUID(session_id)) != session_id:
        raise ValueError("Podaj silnik i pełne ID z agent_list.")
    return f"{engine}-{session_id}"


def _authorize(action, **args):
    import brain
    p = brain.brain_perms()
    if not p["agent"]:
        raise PermissionError("Włącz tryb agenta w ustawieniach Wignera.")
    if p["mode"] == "ask":
        import perm_server
        result = perm_server.ask(action, args, threading.Event(), lambda: None)
        if result["behavior"] != "allow":
            raise PermissionError(result["message"])
    return p["mode"]


@contextmanager
def _codex():
    import brain

    class ProjectServer(brain.CodexSession):
        def _answer_server_request(self, msg):
            # Nowy wątek projektu nie dziedziczy automatycznych zgód na MCP mózgu.
            return {"id": msg["id"], "error": {"code": -32601, "message": "Wymaga zgody w aplikacji"}}

    server = ProjectServer(ROOT)
    try:
        server.connect(experimental=True, timeout=12)
        yield server
    finally:
        server.stop()


def _projects(server):
    cursor = None
    while True:
        page = server._request("project/list", {"limit": 100, "cursor": cursor})
        for item in page["data"]:
            if item.get("roots"):
                yield item["name"], Path(item["roots"][0]["path"]), item["id"]
        cursor = page.get("nextCursor")
        if not cursor:
            return


def _norm(name):
    return re.sub(r"[\W_]", "", name.casefold())


def _project(project, projects):
    """Dopasowanie dokładne. F: i G: mogą wskazywać na ten sam katalog."""
    given = Path(project)
    candidates = {}
    if given.is_absolute():
        candidates[given.resolve()] = None
    elif given.name != project or not _norm(project):
        raise ValueError("Podaj nazwę projektu albo pełną ścieżkę.")
    else:
        for root in PROJECT_ROOTS:
            if root.is_dir():
                for path in root.iterdir():
                    if _norm(path.name) == _norm(project) and path.is_dir():
                        candidates[path.resolve()] = None
    for name, folder, project_id in projects:
        if (given.is_absolute() and folder.resolve() == given.resolve()) or (
                not given.is_absolute() and _norm(name) == _norm(project)):
            if folder.is_dir():
                resolved = folder.resolve()
                if candidates.get(resolved) not in (None, project_id):
                    raise ValueError("Dwa projekty Codexa mają ten sam katalog. Doprecyzuj nazwę.")
                candidates[resolved] = project_id
    if not candidates or not all(p.is_dir() for p in candidates):
        raise ValueError("Nie znalazłam projektu. Poproś o pełną ścieżkę.")
    if len(candidates) != 1:
        raise ValueError("Kilka projektów, dopytaj o ścieżkę: " + ", ".join(map(str, candidates)))
    return next(iter(candidates.items()))


def _live():
    rows = []
    for path in (CLAUDE / "sessions").glob("*.json"):
        row = _load(path)
        if row.get("sessionId") and row.get("pid") and psutil.pid_exists(row["pid"]):
            rows.append(row)
    return rows


def _log_path(sid):
    paths = list((CLAUDE / "projects").glob(f"*/{sid}.jsonl"))
    if len(paths) != 1:
        raise ValueError("Brak jednoznacznego zapisu sesji Claude Code.")
    return paths[0]


def _reverse_lines(f):
    """Duże serie zrzutów ekranu potrafią oddzielać teksty o wiele MB."""
    end = f.seek(0, 2)
    tail = b""
    while end:
        start = max(0, end - 512 * 1024)
        f.seek(start)
        lines = f.read(end - start).split(b"\n")
        lines[-1] += tail
        tail = lines[0]
        yield from reversed(lines[1:])
        end = start
    yield tail


def _claude_text(path, limit):
    messages = []
    with path.open("rb") as f:
        for line in _reverse_lines(f):
            if b'"assistant"' not in line and b'"user"' not in line:
                continue
            try:
                row = json.loads(line)
            except ValueError:
                continue
            role = row.get("type")
            if role not in ("assistant", "user") or row.get("isSidechain"):
                continue
            if row.get("sessionId") != path.stem:
                continue
            body = row["message"].get("content", "")
            if row.get("isMeta"):
                # Wytnij kopertę adresową z wiadomości między sesjami.
                match = re.search(r"<cross-session-message [^>]+>\s*(.*?)\s*</cross-session-message>",
                                  body, re.S) if isinstance(body, str) else None
                if not match:
                    continue
                role, body = "peer", match.group(1)
            if isinstance(body, list):
                body = "\n".join(b.get("text", "") for b in body if b.get("type") == "text")
            if body:
                messages.append(dict(role=role, text=body[:4000], id=row.get("uuid"), cwd=row.get("cwd")))
                if role == "assistant" and row["message"].get("model"):
                    messages[-1]["model"] = row["message"]["model"]
                if len(messages) == limit:
                    break
    return messages[::-1]


def _claude_sessions(project, limit):
    live = {s["sessionId"]: s for s in _live() if s.get("entrypoint") == "claude-desktop"}
    paths = {}
    for path in (CLAUDE / "projects").glob("*/*.jsonl"):
        if path.stem not in live and re.fullmatch(r"[a-f0-9-]{36}", path.stem):
            try:
                paths[path.stem] = (path.stat().st_mtime, path)
            except OSError:
                continue
    for sid in [*sorted(live, key=lambda k: live[k].get("updatedAt", 0), reverse=True),
                *sorted(paths, key=paths.get, reverse=True)]:
        row = live.get(sid, {})
        if row:
            cwd, title = row.get("cwd"), row.get("name")
        else:
            path = paths[sid][1]
            if project and _norm(Path(project).name) not in _norm(path.parent.name):
                continue
            try:
                messages = _claude_text(path, 2)
            except OSError:
                continue
            if not messages:
                continue
            job = _load(STATE / f"claude-{sid}.json")
            cwd, title = messages[-1]["cwd"], job.get("title") or messages[0]["text"][:96]
        if not cwd or (project and _norm(Path(cwd).name) != _norm(Path(project).name)):
            continue
        if Path(project).is_absolute() and Path(cwd).resolve() != Path(project).resolve():
            continue
        yield dict(engine="claude", session_id=sid, cwd=cwd, title=title,
                   status="spare" if row.get("spare") else row.get("status", "history"))
        limit -= 1
        if not limit:
            break


def agent_list(engine=None, project="", limit=10):
    if engine and engine not in ENGINES:
        raise ValueError("Silnik: claude lub codex.")
    limit = min(30, max(1, limit))
    result, errors = [], {}
    for kind in (engine,) if engine else ENGINES:
        try:
            if kind == "claude":
                result.extend(_claude_sessions(project, limit))
            else:
                with _codex() as s:
                    params = dict(limit=limit, sortKey="updated_at", archived=False)
                    if project:
                        folder, _ = _project(project, _projects(s))
                        params["cwd"] = str(folder)
                    for t in s._request("thread/list", params)["data"]:
                        result.append(dict(engine=kind, session_id=t["id"], cwd=t["cwd"],
                                           title=t.get("name") or t["preview"][:96],
                                           status=t["status"]["type"], updated=t["updatedAt"]))
        except Exception as e:
            errors[kind] = str(e)
    return _json(dict(sessions=result, errors=errors))


def _codex_text(server, sid, limit):
    turns = server._request("thread/turns/list", dict(threadId=sid, limit=limit, sortDirection="desc"))["data"]
    messages = []
    for turn in reversed(turns):
        for item in turn.get("items", []):
            if item["type"] == "agentMessage":
                messages.append(dict(role="assistant", text=item["text"][:4000], id=item["id"],
                                     phase=item.get("phase")))
            elif item["type"] == "userMessage":
                body = "\n".join(x["text"] for x in item["content"] if x["type"] == "text")
                messages.append(dict(role="user", text=body[:4000], id=item["id"]))
    thread = server._request("thread/read", {"threadId": sid})["thread"]
    return {"model": thread.get("model"), "effort": thread.get("reasoningEffort"),
            "messages": messages[-limit:], "last_turn": turns[0]["status"] if turns else None,
            "queued": bool(server._request("thread/queue/list", {"threadId": sid})["data"])}


def _job(key):
    job = _load(STATE / (key + ".json"))
    if job.get("status") == "running" and not psutil.pid_exists(job["pid"]):
        job["status"] = "interrupted"
    return job


def _read(engine, sid, limit=5):
    key = _key(engine, sid)
    job = _job(key)
    if engine == "claude":
        row = next((s for s in _live() if s["sessionId"] == sid), {})
        try:
            messages = _claude_text(_log_path(sid), limit)
        except ValueError:
            if not job:
                raise
            messages = []
        data = {"messages": messages,
                "status": "spare" if row.get("spare") else row.get("status", "history")}
    else:
        with _codex() as s:
            data = _codex_text(s, sid, limit)
    if job:
        data.update(wigner_job=job["status"], cwd=job["cwd"])
    if engine == "claude" and (handoff := _load(STATE / (key + ".handoff"))):
        data["handoff"] = handoff["status"]
        if handoff.get("error"):
            data["handoff_error"] = handoff["error"]
    return dict(engine=engine, session_id=sid, **data)


def agent_read(engine, session_id, limit=5):
    return _json(_read(engine, session_id, min(12, max(1, limit))))


def _peer(sid):
    rows = _live()
    target = [s for s in rows if s["sessionId"] == sid]
    if len(target) != 1 or target[0].get("entrypoint") != "claude-desktop":
        raise ValueError("Otwórz tę sesję w Claude Desktop. Nie uruchamiam drugiego procesu na tej samej historii.")
    if target[0].get("spare"):
        raise ValueError("Claude Desktop czeka na pierwszą wiadomość w oknie rozmowy.")
    name = target[0].get("name")
    if not name or sum((s.get("name") or "").casefold() == name.casefold() for s in rows) != 1:
        raise ValueError("Nadaj sesji unikalną nazwę w Claude Desktop.")
    return name


def _relay_hook():
    """PreToolUse. Tylko jedna wysyłka, adres i treść pochodzą z żądania MCP."""
    event = json.load(sys.stdin)
    decision = {"hookEventName": "PreToolUse", "permissionDecision": "deny"}
    path = Path(os.environ["WIGNER_RELAY"])
    if event.get("tool_name") == "SendMessage" and path.exists():
        payload = _load(path)
        path.unlink()
        name = _peer(payload["id"])
        decision.update(permissionDecision="allow", updatedInput={
            "to": name, "message": payload["message"], "summary": "Wigner"})
    print(json.dumps({"hookSpecificOutput": decision}))


def _send_claude(sid, message):
    import shlex
    _peer(sid)
    cmd = shlex.join([Path(sys.executable).as_posix(), Path(__file__).as_posix(), "relay-hook"])
    settings = {"hooks": {"PreToolUse": [{"matcher": "SendMessage", "hooks": [
        {"type": "command", "command": cmd}]}]}}
    # Model pośredniczący nie dostaje treści ani nazwy sesji. Hak podstawia je przed wysyłką.
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "relay.json"
        _save(path, {"id": sid, "message": message})
        marker = "wigner-" + uuid.uuid4().hex
        result = subprocess.run([shutil.which("claude") or "claude", "-p", "--model", "sonnet",
            "--no-session-persistence", "--tools", "SendMessage", "--strict-mcp-config",
            "--setting-sources", "", "--settings", json.dumps(settings), "--max-turns", "1",
            "--output-format", "stream-json", "--verbose", "--system-prompt",
            "Call SendMessage exactly once using the provided peer name, message and summary. No other actions."],
            input=f'SendMessage to "{marker}" with message "Wigner" and summary "Wigner".',
            cwd=tmp, env=dict(os.environ, WIGNER_RELAY=str(path)), capture_output=True,
            encoding="utf-8", timeout=45, creationflags=NOWIN)
        for line in result.stdout.splitlines():
            obj = json.loads(line)
            if obj.get("type") != "user" or path.exists():
                continue
            for block in obj["message"]["content"]:
                if block.get("type") != "tool_result" or block.get("is_error"):
                    continue
                content = block["content"]
                if isinstance(content, list):
                    content = content[0]["text"]
                if json.loads(content).get("success") is True:
                    return "sent"
        raise RuntimeError("Brak potwierdzenia SendMessage. Sprawdź rozmowę przed ponowną wysyłką.")


def _input(text):
    return [{"type": "text", "text": text}]


def _send_codex(sid, message):
    with _codex() as s:
        thread = s._request("thread/read", {"threadId": sid})["thread"]
        if thread["id"] != sid or thread["ephemeral"]:
            raise ValueError("Wymagany trwały wątek Codexa.")
        result = s._request("thread/queue/add", {"threadId": sid, "input": _input(message),
                                                "clientUserMessageId": str(uuid.uuid4())})
        return "queued" if result.get("queuedSubmission") else "unknown"


def _codex_options(server, model, effort):
    if not (model or effort):
        return {}
    models, cursor = [], None
    while True:
        page = server._request("model/list", {"cursor": cursor})
        models.extend(m for m in page["data"] if not m.get("hidden"))
        cursor = page.get("nextCursor")
        if not cursor:
            break
    if model:
        def name(value):
            return re.sub(r"[\s_-]+", "", value.casefold())

        key = name(model)
        matches = [m for m in models if key in {name(m["model"]), name(m["displayName"])}]
        if not matches and (version := re.fullmatch(r"([a-z]+)(\d+(?:\.\d+)*)", key)):
            matches = [m for m in models if m["model"] == f"gpt-{version[2]}-{version[1]}"]
        if not matches:
            # „Astra” oznacza najnowszą dostępną wersję z tej rodziny.
            if key in {"astrze", "astrą", "astrę", "astry"}:
                key = "astra"
            versions = {}
            for m in models:
                parts = re.fullmatch(r"gpt-(\d+(?:\.\d+)*)-([a-z]+)", m["model"])
                if parts and key == parts[2]:
                    versions[tuple(map(int, parts[1].split(".")))] = m
            if versions:
                matches = [versions[max(versions)]]
    else:
        matches = [m for m in models if m.get("isDefault")]
    if len(matches) != 1:
        raise ValueError(f"Nie rozpoznaję modelu {model!r}. Dostępne w Codexie: " +
                         ", ".join(m["model"] for m in models))
    chosen = matches[0]
    options = {"model": chosen["model"]}
    if effort:
        levels = [v["reasoningEffort"] for v in chosen["supportedReasoningEfforts"]]
        if effort not in levels:
            raise ValueError(f"{chosen['model']} nie obsługuje {effort}. Dostępne: {', '.join(levels)}")
        options["effort"] = effort
    return options


def _desktop_codex(cwd, project_id, title, message, **options):
    # Desktop musi być jedynym właścicielem pierwszej tury. Dodanie do kolejki na
    # serwerze tworzącym wątek uruchomiłoby zadanie w tymczasowym procesie.
    with _codex() as s:
        params = dict(cwd=str(cwd), projectId=project_id, ephemeral=False)
        if options:
            params["model"] = options["model"]
        thread = s._request("thread/start", params)["thread"]
        sid = thread["id"]
        _key("codex", sid)
        s._request("thread/name/set", dict(threadId=sid, name=title))
        if options:
            # Sam thread/start nie utrwala wyboru po przekazaniu wątku do Desktop.
            s._request("thread/settings/update", dict(threadId=sid, **options))
    result = dict(session_id=sid, title=title, status="created")
    try:
        os.startfile(f"codex://threads/{sid}")
    except OSError:
        return dict(result, error="Nie udało się otworzyć Desktop. Zadanie nie zostało wysłane.")
    client_id = str(uuid.uuid4())
    try:
        with _codex() as s:
            if options:
                saved = s._request("thread/read", dict(threadId=sid))["thread"]
                if (saved.get("model") != options["model"] or
                        "effort" in options and saved.get("reasoningEffort") != options["effort"]):
                    return dict(result, error="Codex nie zachował wyboru modelu lub myślenia. Nie wysłałam zadania.")
                result.update(options)
            s._request("thread/queue/add", dict(threadId=sid, input=_input(message), clientUserMessageId=client_id))
            result["status"] = "queued"
            for _ in range(32):
                time.sleep(.4)
                if s._request("thread/queue/list", dict(threadId=sid))["data"]:
                    continue
                turns = s._request("thread/turns/list", dict(threadId=sid, limit=2))["data"]
                if any(i.get("clientId") == client_id for turn in turns for i in turn["items"]):
                    result["status"] = "started"
                    break
    except (RuntimeError, TimeoutError, OSError):
        return dict(result, status="unknown", error="Sprawdź otwarty wątek. Nie ponawiaj wysyłki.")
    return result


def _desktop_claude(cwd, message, **options):
    editor = None
    try:
        from claude_desktop import Composer
        editor = Composer(cwd)
        return _start_claude_form(editor, cwd, message, options)
    except Exception as exc:
        # Bez ścieżki projektu, treści szkicu ani komunikatu mogącego ją zawierać.
        cause = exc.__cause__ or exc
        try:
            _save(STATE / "last_claude_ui_error.json", dict(
                time=time.time(), stage=editor.stage if editor else "init",
                error=type(cause).__name__, hresult=getattr(cause, "hresult", None)))
        except OSError:
            pass
        raise


def _start_claude_form(editor, cwd, message, options):
    from claude_desktop import _text
    before = {s["sessionId"] for s in _live() if not s.get("spare")}
    _open_claude(None, cwd)
    hwnd = editor.fill(message, **options)
    editor.send(hwnd, message)
    editor.stage = "history"
    # Nowa sesja Desktop ma dwa różne ID. Narzędzia historii potrzebują sessionId,
    # a adres otwartego okna daje hostSessionId. Sprawdź również folder i treść.
    host_id = None
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        time.sleep(.35)
        if not host_id:
            host_id = editor.session_id(hwnd)
        matches = []
        for row in _live():
            sid = row["sessionId"]
            if sid in before or row.get("entrypoint") != "claude-desktop" or row.get("spare"):
                continue
            if host_id and host_id != row.get("hostSessionId"):
                continue
            if not row.get("cwd") or Path(row["cwd"]).resolve() != cwd:
                continue
            try:
                entries = _claude_text(_log_path(sid), 8)
            except (ValueError, OSError):
                continue
            if any(m["role"] == "user" and _text(m["text"]) == _text(message)[:4000] for m in entries):
                matches.append(row)
        if len(matches) == 1:
            row = matches[0]
            return dict(session_id=row["sessionId"], desktop_id=row.get("hostSessionId"),
                        title=row.get("name"), automatic_title=True, status="started",
                        **(editor.selected if options else {}))
    raise RuntimeError("Nie udało się potwierdzić wysyłki do Claude. Sprawdź agent_list i szkic. Nie powtarzaj zadania.")


def _run_claude(args, ready, stop):
    sid = args.get("sid") or str(uuid.uuid4())
    flags = ["--resume", sid] if args.get("sid") else ["--session-id", sid, "--name", args["title"]]
    for key, value in args.get("options", {}).items():
        flags.extend(["--" + key, value])
    env = os.environ.copy()
    if "effort" in args.get("options", {}):
        # MCP może dziedziczyć wyłączenie myślenia ustawione dla głosu Wignera.
        env.pop("MAX_THINKING_TOKENS", None)
    if args.get("sid") and any(r["sessionId"] == sid for r in _live()):
        raise RuntimeError("Sesja jest już otwarta.")
    with subprocess.Popen([shutil.which("claude") or "claude", "-p", *flags, "--output-format", "json",
                           "--permission-mode", "auto" if args["mode"] == "auto" else "default"],
                          cwd=args["cwd"], env=env, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL, creationflags=NOWIN) as proc:
        proc.stdin.write(args["message"].encode("utf-8"))
        proc.stdin.close()
        ready(sid)
        while proc.poll() is None:
            if stop():
                proc.terminate()
                return "stopped"
            time.sleep(.5)
        if proc.returncode:
            return "failed"
    return "completed"


def _open_claude(sid, cwd):
    # --desktop odrzuca przekierowane wyjście, więc tworzymy ukrytą konsolę.
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = subprocess.SW_HIDE
    flags = ["--resume", sid] if sid else []
    subprocess.run([shutil.which("claude") or "claude", "--desktop", *flags],
                   startupinfo=startup, creationflags=subprocess.CREATE_NEW_CONSOLE,
                   cwd=cwd, timeout=30, check=True)


def _handoff(sid):
    """Przekaż zapis dopiero po zwolnieniu go przez CLI. Nie zamykaj procesu zadania."""
    key = _key("claude", sid)
    if any(s["sessionId"] == sid for s in _live()):
        raise ValueError("Sesja Claude jest już uruchomiona. Nie wznawiam jej drugi raz.")
    history = _claude_text(_log_path(sid), 1)
    cwd = _job(key).get("cwd") or (history and history[0]["cwd"])
    if not cwd or not Path(cwd).is_dir():
        raise ValueError("Brak folderu rozmowy.")
    _open_claude(sid, cwd)
    for _ in range(60):
        if any(s["sessionId"] == sid and s.get("entrypoint") == "claude-desktop" for s in _live()):
            return
        time.sleep(.5)
    raise RuntimeError("Desktop nie potwierdził otwarcia. Sprawdź okno aplikacji.")


def _wait_for_handoff(sid):
    key = _key("claude", sid)
    path = STATE / (key + ".handoff")
    try:
        deadline = time.monotonic() + 86400
        while time.monotonic() < deadline:
            rows = [s for s in _live() if s["sessionId"] == sid]
            if any(s.get("entrypoint") == "claude-desktop" for s in rows):
                break
            if not rows and _job(key).get("status") != "running":
                _handoff(sid)
                break
            time.sleep(3)
        else:
            raise TimeoutError("Po dobie sesja nadal zajęta.")
        _save(path, {"status": "opened"})
    except Exception as e:
        _save(path, {"status": "failed", "error": str(e)[:250]})


def _defer_open(sid):
    path = STATE / (_key("claude", sid) + ".handoff")
    pending = _load(path)
    if pending.get("status") != "waiting" or not psutil.pid_exists(pending["pid"]):
        proc = subprocess.Popen([sys.executable, str(Path(__file__).resolve()), "handoff", sid],
                                cwd=ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                stderr=subprocess.DEVNULL, creationflags=NOWIN)
        _save(path, {"status": "waiting", "pid": proc.pid})
    return "Claude nadal pracuje w tle. Zleciłam przeniesienie tej samej sesji do Desktop po zakończeniu."


def agent_open(engine, session_id):
    key = _key(engine, session_id)
    if engine == "codex":
        with _codex() as s:
            s._request("thread/read", {"threadId": session_id})
        os.startfile(f"codex://threads/{session_id}")
    else:
        if _job(key).get("status") == "running":
            return _defer_open(session_id)
        _handoff(session_id)
        return "Claude Desktop otworzył tę samą rozmowę."
    return "Zleciłam otwarcie rozmowy."


def _run_codex(args, ready, stop):
    with _codex() as s:
        params = dict(cwd=args["cwd"], ephemeral=False, approvalPolicy="on-request",
                      sandbox="workspace-write", projectId=args.get("project_id"))
        options = args.get("options", {})
        if options:
            params["model"] = options["model"]
        sid = s._request("thread/start", params)["thread"]["id"]
        turn = s._request("turn/start", dict(threadId=sid, input=_input(args["message"]), **options))["turn"]
        ready(sid)
        if args.get("title"):
            try:
                s._request("thread/name/set", {"threadId": sid, "name": args["title"]})
            except (RuntimeError, TimeoutError):
                pass  # Tura już ruszyła. Awaria zmiany tytułu nie powinna jej przerwać.
        while True:
            if stop():
                s._request("turn/interrupt", {"threadId": sid, "turnId": turn["id"]})
                return "stopped"
            try:
                event = s.inbox.get(timeout=.5)
            except queue.Empty:
                continue
            if event is None:
                return "failed"
            if event["method"] == "turn/completed":
                completed = event["params"]["turn"]
                if completed["id"] == turn["id"]:
                    return completed["status"]


def _worker(args):
    """Przeżywa rotację MCP i mózgu. Zapisuje tylko stan i adres, bez promptu."""
    job = None
    status = "failed"
    token = args["token"]
    handshake = STATE / (token + ".start")

    def ready(sid):
        nonlocal job
        job = STATE / (_key(args["engine"], sid) + ".json")
        _save(job, dict(status="running", token=token, cwd=args["cwd"], title=args["title"], pid=os.getpid()))
        _save(handshake, {"session_id": sid})

    def stop():
        return (STATE / (token + ".stop")).exists()

    try:
        run = _run_claude if args["engine"] == "claude" else _run_codex
        status = run(args, ready, stop)
    except Exception as e:
        if not job:
            _save(handshake, {"error": str(e)[:300]})
    finally:
        if job:
            _save(job, dict(status=status, cwd=args["cwd"], title=args["title"]))
        (STATE / (token + ".stop")).unlink(missing_ok=True)


def _launch(**args):
    token = uuid.uuid4().hex
    path = STATE / (token + ".start")
    proc = subprocess.Popen([sys.executable, str(Path(__file__).resolve()), "worker"],
                            cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL, creationflags=NOWIN)
    proc.stdin.write(json.dumps(dict(args, token=token)).encode())
    proc.stdin.close()
    deadline = time.monotonic() + 40
    while not path.exists():
        if proc.poll() is not None or time.monotonic() > deadline:
            raise RuntimeError("Niepotwierdzony start. Sprawdź listę sesji przed ponowieniem.")
        time.sleep(.1)
    result = _load(path)
    path.unlink(missing_ok=True)
    if "error" in result:
        raise RuntimeError(result["error"])
    return result["session_id"]


def agent_start(project, engine=None, message="", title="", notify=False, show=True, model="", effort=""):
    engine = engine or _load(DATA / "settings.json").get("brain", "claude")
    if engine not in ENGINES:
        raise ValueError("Nieznany silnik.")
    model = model.strip()
    effort = re.sub(r"[\s_-]+", "", effort.casefold())
    if effort in ("extrahigh", "ikshaj"):
        effort = "xhigh"
    if engine == "codex":
        with _codex() as s:
            cwd, project_id = _project(project, _projects(s))
            options = _codex_options(s, model, effort)
    else:
        from claude_desktop import claude_options
        cwd, project_id = _project(project, [])
        options = claude_options(model, effort)
    message = message.strip() or "Odpowiedz tylko „Gotowe”. Czekaj na zadanie, bez narzędzi i zmian."
    mode = _authorize("agent_start", engine=engine, cwd=str(cwd), message=message, show=show, **options)
    title = title.strip()[:100] or f"{cwd.name} · Wigner {uuid.uuid4().hex[:6]}"
    if show:
        if engine == "codex":
            result = _desktop_codex(cwd, project_id, title, message, **options)
        else:
            result = _desktop_claude(cwd, message, **options)
    else:
        sid = _launch(engine=engine, message=message, cwd=str(cwd), project_id=project_id,
                      title=title, mode=mode, options=options)
        result = dict(session_id=sid, title=title, status="started", **options)
    if notify and result["status"] in ("started", "queued"):
        _watch(engine, result["session_id"], None)
    return _json(dict(engine=engine, cwd=str(cwd), mode="desktop" if show else "background", **result))


def agent_send(engine, session_id, message, notify=False):
    key = _key(engine, session_id)
    if not message.strip():
        raise ValueError("Pusta wiadomość.")
    before = _last(_read(engine, session_id)) if notify else None
    mode = _authorize("agent_send", engine=engine, session_id=session_id, message=message)
    if engine == "codex":
        status = _send_codex(session_id, message)
    else:
        job = _job(key)
        if job.get("status") in ("completed", "completed_open_failed") and not any(
                s["sessionId"] == session_id for s in _live()):
            _log_path(session_id)
            _launch(engine=engine, sid=session_id, message=message, cwd=job["cwd"], mode=mode,
                    title=job.get("title", "Wigner"))
            status = "started"
        else:
            status = _send_claude(session_id, message)
    if notify:
        _watch(engine, session_id, before)
    return _json(dict(engine=engine, session_id=session_id, status=status))


def agent_stop(engine, session_id):
    job = _load(STATE / (_key(engine, session_id) + ".json"))
    if job.get("status") != "running" or not psutil.pid_exists(job["pid"]):
        raise ValueError("Mogę zatrzymać tylko trwające zadanie uruchomione przez Wignera.")
    _authorize("agent_stop", engine=engine, session_id=session_id)
    (STATE / (job["token"] + ".stop")).touch()
    return "Zleciłam przerwanie zadania. Sprawdź stan przez agent_read."


def _last(data):
    return next((m["id"] for m in reversed(data["messages"]) if m["role"] == "assistant"), None)


def _watch(engine, sid, after):
    _save(STATE / (_key(engine, sid) + ".watch"), dict(engine=engine, session_id=sid,
                                                      after=after, expires=time.time() + 86400))


def agent_watch(engine, session_id, cancel=False):
    key = _key(engine, session_id)
    if cancel:
        (STATE / (key + ".watch")).unlink(missing_ok=True)
        return "Wyłączono obserwację."
    data = _read(engine, session_id)
    _watch(engine, session_id, _last(data))
    return "Powiadomię o odpowiedzi. Obserwacja wygasa po dobie."


def deliver_results(announce):
    for path in STATE.glob("*.watch"):
        item = _load(path)
        if not item:
            continue
        engine, sid = item["engine"], item["session_id"]
        label = "Claude" if engine == "claude" else "Codex"
        # Nie uruchamiaj przez całą dobę app-servera co osiem sekund dla zamkniętego wątku.
        remaining = item["expires"] - time.time()
        if 0 < remaining < 86400 - 300:
            if time.time() - path.stat().st_mtime < (30 if remaining > 82800 else 120):
                continue
            os.utime(path, None)
        if item["expires"] < time.time():
            spoken = f"{label}. Po dobie nie udało się potwierdzić odpowiedzi."
        else:
            try:
                data = _read(engine, sid)
            except Exception:
                continue
            if data.get("wigner_job") == "running" or data.get("status") == "busy" or data.get("queued"):
                continue
            if data.get("wigner_job") in ("failed", "stopped", "interrupted"):
                spoken = f"{label} zakończył zadanie bez potwierdzenia wyniku."
            elif (_last(data) and _last(data) != item["after"] and data["messages"][-1]["role"] == "assistant"
                  and data.get("last_turn", "completed") == "completed"
                  and data["messages"][-1].get("phase") != "commentary"):
                folder = data.get("cwd") or data["messages"][-1].get("cwd")
                project = f" w projekcie {Path(folder).name}" if folder else ""
                spoken = f"{label} ma nową odpowiedź{project}."
            else:
                continue
        if _load(path) == item:
            announce(spoken, f"{spoken} Sesja {engine} {sid}.")
            path.unlink(missing_ok=True)


if __name__ == "__main__":
    if sys.argv[1:] == ["worker"]:
        _worker(json.load(sys.stdin))
    elif sys.argv[1:] == ["relay-hook"]:
        _relay_hook()
    elif sys.argv[1:2] == ["handoff"]:
        _wait_for_handoff(sys.argv[2])
