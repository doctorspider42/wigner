import io
import json
import os
import tempfile
import unittest
from contextlib import nullcontext
from pathlib import Path
from unittest.mock import Mock, patch

import agent_sessions as agents
from claude_desktop import Composer, claude_options, _matches
import pc_tools


SID = "c643c5e0-fe03-46e7-9e45-049c3071efb5"


class AgentSessionsTest(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for name, path in (("DATA", self.root), ("STATE", self.root / "state"), ("CLAUDE", self.root / ".claude")):
            self.enterContext(patch.object(agents, name, path))

    def test_project_and_default_engine(self):
        folder = self.root / "Microchasm"
        folder.mkdir()
        self.enterContext(patch.object(agents, "PROJECT_ROOTS", {self.root}))
        agents._save(self.root / "settings.json", {"brain": "claude"})
        with patch.object(agents, "_authorize", return_value="auto"), patch.object(agents, "_launch") as launch, \
                patch.object(agents, "_desktop_claude", return_value=dict(session_id=SID, status="started")) as gui:
            result = json.loads(agents.agent_start("Micro chasm", notify=True))
        self.assertEqual(result["engine"], "claude")
        self.assertEqual(result["mode"], "desktop")
        self.assertEqual(gui.call_args.args[0], folder.resolve())
        launch.assert_not_called()
        self.assertTrue(list(agents.STATE.glob("*.watch")))
        self.assertEqual(agents._project("Microchasm", [("Microchasm", folder, "p")])[1], "p")
        with self.assertRaisesRegex(ValueError, "Kilka"):
            agents._project("Microchasm", [("Microchasm", self.root, "p")])
        with self.assertRaises(ValueError):
            agents._project("../unknown", [])

    def test_explicit_background_only_and_no_hidden_retry(self):
        with patch.object(agents, "_authorize", return_value="auto"), \
                patch.object(agents, "_launch", return_value=SID) as launch, \
                patch.object(agents, "_desktop_claude", side_effect=RuntimeError("busy")):
            with self.assertRaisesRegex(RuntimeError, "busy"):
                agents.agent_start(str(self.root), "claude")
            launch.assert_not_called()
            result = json.loads(agents.agent_start(str(self.root), "claude", show=False))
            launch.assert_called_once()
            self.assertEqual(result["mode"], "background")

    def test_codex_creates_then_releases_and_shows_before_queue(self):
        from contextlib import contextmanager
        order = []

        def request(method, params):
            order.append(method)
            if method == "thread/start":
                self.assertNotIn("input", params)
                return {"thread": {"id": SID}}
            if method == "thread/queue/add":
                self.client_id = params["clientUserMessageId"]
            if method == "thread/queue/list":
                return {"data": []}
            if method == "thread/turns/list":
                return {"data": [{"items": [{"clientId": self.client_id}]}]}

        @contextmanager
        def server():
            yield Mock(_request=request)
            order.append("close")

        with patch.object(agents, "_codex", server), patch.object(agents, "_projects", return_value=[]), \
                patch.object(agents, "_authorize"), patch("time.sleep"), \
                patch.object(os, "startfile", create=True, side_effect=order.append):
            result = json.loads(agents.agent_start(str(self.root), "codex", "Start"))
        self.assertEqual(result["status"], "started")
        self.assertEqual(order, ["close", "thread/start", "thread/name/set", "close", "codex://threads/" + SID,
                                 "thread/queue/add", "thread/queue/list", "thread/turns/list", "close"])

    def test_codex_model_resolution(self):
        def model(version, **kwargs):
            return dict(model=f"gpt-{version}-astra", displayName=f"GPT-{version} Astra",
                        supportedReasoningEfforts=[{"reasoningEffort": "xhigh"}], **kwargs)

        server = Mock()
        server._request.side_effect = lambda method, params: (
            dict(data=[model("6.10"), model("7", hidden=True)]) if params["cursor"]
            else dict(data=[model("6.2", isDefault=True)], nextCursor="next"))
        for alias in ("astra", "Astrze", "Astrą"):
            self.assertEqual(agents._codex_options(server, alias, "xhigh"),
                             dict(model="gpt-6.10-astra", effort="xhigh"))
        for alias in ("GPT-6.2 Astra", "astra 6.2", "gpt-6.2-astra"):
            self.assertEqual(agents._codex_options(server, alias, ""), dict(model="gpt-6.2-astra"))
        self.assertEqual(agents._codex_options(server, "", "xhigh")["model"], "gpt-6.2-astra")
        for name, effort in (("astro", ""), ("gpt-7-astra", ""), ("astra", "max")):
            with self.assertRaises(ValueError):
                agents._codex_options(server, name, effort)

    def test_codex_never_sends_after_settings_mismatch(self):
        options = dict(model="gpt-6.2-astra", effort="xhigh")
        for model, level in (("gpt-6.2-astra", "low"), ("gpt-6-astra", "xhigh")):
            server = Mock()
            server._request.side_effect = [{"thread": {"id": SID}}, {}, {},
                                           {"thread": {"model": model, "reasoningEffort": level}}]
            with patch.object(agents, "_codex", return_value=nullcontext(server)), \
                    patch.object(os, "startfile", create=True):
                result = agents._desktop_codex(self.root, None, "Title", "Start", **options)
            self.assertEqual(result["status"], "created")
            self.assertIn("error", result)
            self.assertEqual([c.args[0] for c in server._request.call_args_list],
                             ["thread/start", "thread/name/set", "thread/settings/update", "thread/read"])
            self.assertEqual(server._request.call_args_list[2].args[1], dict(threadId=SID, **options))

    def test_claude_options_and_background(self):
        self.assertEqual(claude_options("Claude Fable 5.2", "xhigh"),
                         dict(model="claude-fable-5-2", effort="xhigh"))
        self.assertTrue(_matches("Fable 5.2", "fable"))
        self.assertFalse(_matches("Fable 5.2", "claude-fable-5-1"))
        with patch.object(agents, "_authorize", return_value="auto"), \
                patch.object(agents, "_launch", return_value=SID) as launch:
            for name, effort in (("astra", ""), ("fable", "ultra")):
                with self.assertRaises(ValueError):
                    agents.agent_start(str(self.root), "claude", show=False, model=name, effort=effort)
            launch.assert_not_called()
            agents.agent_start(str(self.root), "claude", show=False, model="Fable", effort="X high")
            self.assertEqual(launch.call_args.kwargs["options"], dict(model="fable", effort="xhigh"))

    def test_claude_rechecks_selection_before_send(self):
        editor = Composer.__new__(Composer)
        editor.selected = dict(model="Fable 5.2", effort="medium")
        editor.inspect = Mock(return_value=(123, Mock(), Mock(CurrentValue="test")))
        button = Mock(CurrentIsEnabled=True, CurrentIsOffscreen=False)
        editor._named = Mock(return_value=button)
        editor._picker = Mock(return_value=(Mock(), dict(model="Sonnet 5.5", effort="medium")))
        with self.assertRaisesRegex(RuntimeError, "Model"):
            editor.send(123, "test")
        button.GetCurrentPattern.assert_not_called()

    def test_claude_desktop_maps_different_host_and_session_ids(self):
        row = dict(entrypoint="claude-desktop", sessionId=SID, hostSessionId="local_other",
                   cwd=str(self.root), name="abc")
        editor = Mock()
        editor.session_id.return_value = row["hostSessionId"]
        with patch("claude_desktop.Composer", return_value=editor), patch.object(agents, "_open_claude"), \
                patch("time.sleep"), patch.object(agents, "_live", side_effect=[[], [row]]), \
                patch.object(agents, "_log_path"), patch.object(agents, "_claude_text",
                return_value=[dict(role="user", text="test")]):
            result = agents._desktop_claude(self.root.resolve(), "test")
        self.assertEqual(result["session_id"], SID)
        self.assertEqual(result["desktop_id"], "local_other")
        editor.send.assert_called_once_with(editor.fill.return_value, "test")

    def test_composer_protects_existing_draft_and_changed_window(self):
        editor = Composer.__new__(Composer)
        value = Mock(CurrentValue="własny szkic")
        editor.inspect = Mock(return_value=(123, Mock(), value))
        with patch("time.monotonic", side_effect=[0, 0, 0, 3]), self.assertRaises(ValueError):
            editor.fill("test")
        value.SetValue.assert_not_called()
        with self.assertRaisesRegex(RuntimeError, "zmieniło"):
            editor.send(234, "test")

    @patch("time.sleep")
    def test_claude_stale_documents_and_delayed_empty_form(self, sleep):
        editor = Composer.__new__(Composer)
        old = Mock(CurrentValue="poprzednia sesja")
        new = Mock(CurrentValue="")
        view = (123, Mock(), new)
        editor.inspect = Mock(side_effect=[ValueError("NULL COM pointer access"),
                                           (123, Mock(), old), view, None, view, view])
        self.assertEqual(editor.fill("test"), 123)
        old.SetValue.assert_not_called()
        new.SetValue.assert_called_once_with("test")

    @patch("time.sleep")
    def test_claude_retries_reads_but_never_repeats_a_write_or_click(self, sleep):
        editor = Composer.__new__(Composer)
        editor.selected = {}
        value = Mock(CurrentValue="")
        def delayed_write(text):
            value.CurrentValue = text
            raise ValueError("NULL COM pointer access")
        value.SetValue.side_effect = delayed_write
        view = (123, Mock(), value)
        editor.inspect = Mock(side_effect=[view, view, None, ValueError("NULL COM pointer access"), view])
        editor._named = Mock(return_value=Mock(CurrentIsEnabled=True, CurrentIsOffscreen=False))
        editor._action = Mock()
        editor._action.return_value.Invoke.side_effect = ValueError("NULL COM pointer access")
        hwnd = editor.fill("test")
        editor.foreground = Mock(return_value=456)
        editor.send(hwnd, "test")
        value.SetValue.assert_called_once_with("test")
        editor._action.return_value.Invoke.assert_called_once_with()

    def test_claude_rejects_modified_draft_even_in_pinned_window(self):
        editor = Composer.__new__(Composer)
        editor._hwnd, editor.selected = 123, {}
        editor.inspect = Mock(return_value=(123, Mock(), Mock(CurrentValue="inna treść")))
        editor._named = Mock(return_value=Mock(CurrentIsEnabled=True, CurrentIsOffscreen=False))
        editor._action = Mock()
        with self.assertRaisesRegex(RuntimeError, "Treść"):
            editor.send(123, "test")
        editor._action.assert_not_called()

    def test_claude_failure_diagnostic_has_no_prompt(self):
        error = OSError("prywatny tekst")
        error.hresult = -123
        editor = Mock(stage="model")
        editor.fill.side_effect = error
        with patch("claude_desktop.Composer", return_value=editor), patch.object(agents, "_open_claude"), \
                patch.object(agents, "_live", return_value=[]), self.assertRaises(OSError):
            agents._desktop_claude(self.root, "prywatny tekst")
        diagnostic = agents._load(agents.STATE / "last_claude_ui_error.json")
        self.assertEqual(diagnostic["stage"], "model")
        self.assertEqual(diagnostic["hresult"], -123)
        self.assertNotIn("prywatny", str(diagnostic))
        editor.send.assert_not_called()

    def test_handoff_waits_for_worker_and_checks_desktop(self):
        key = "claude-" + SID
        job = agents.STATE / (key + ".json")
        agents._save(job, dict(status="running", pid=os.getpid(), cwd=str(self.root)))
        def finish(_):
            agents._save(job, dict(status="completed", cwd=str(self.root)))
        with patch.object(agents, "_live", return_value=[]), patch("time.sleep", side_effect=finish), \
                patch.object(agents, "_handoff") as opening:
            agents._wait_for_handoff(SID)
        opening.assert_called_once_with(SID)
        self.assertEqual(agents._load(agents.STATE / (key + ".handoff"))["status"], "opened")

    def test_history_across_large_attachments(self):
        path = self.root / (SID + ".jsonl")
        msg = dict(type="assistant", sessionId=SID, message={"content": "OK"})
        path.write_text(json.dumps(msg) + "\n" + json.dumps({"blob": "a" * 4_500_000}), encoding="utf-8")
        self.assertEqual(agents._claude_text(path, 1)[0]["text"], "OK")

    def test_no_send_without_permissions(self):
        import brain
        with patch.object(brain, "brain_perms", return_value={"agent": False}), patch.object(agents, "_send_codex") as send:
            with self.assertRaises(PermissionError):
                agents.agent_send("codex", SID, "message")
            send.assert_not_called()
        with patch.object(brain, "brain_perms", return_value={"agent": True, "mode": "ask"}), \
                patch("perm_server.ask", return_value={"behavior": "deny", "message": "no"}):
            with self.assertRaises(PermissionError):
                agents.agent_send("claude", SID, "message")

    def test_mcp_no_logging_and_bad_ids(self):
        log = self.root / "tools.jsonl"
        with patch.object(pc_tools, "TOOLS_LOG", log):
            ok, _, _ = pc_tools.call("agent_read", {"engine": "claude", "session_id": "../*"})
            self.assertFalse(ok)
            self.assertFalse(log.exists())
        self.assertTrue(all(f"agent_{action}" in pc_tools.TOOLS for action in
                            ("list", "read", "send", "start", "watch", "open", "stop")))

    def test_claude_text_filters_tools_subagents_and_meta(self):
        path = agents.CLAUDE / "projects" / "repo" / (SID + ".jsonl")
        path.parent.mkdir(parents=True)
        def row(role, content, **fields):
            return json.dumps(dict(type=role, sessionId=SID, cwd="repo", message={"content": content}, **fields))
        path.write_text("\n".join([row("user", "question"), row("user", "meta", isMeta=True),
                                   row("assistant", "other", isSidechain=True),
                                   row("user", [{"type": "tool_result", "text": "secret"}]),
                                   row("assistant", [{"type": "thinking", "text": "secret"},
                                                     {"type": "text", "text": "answer"}]), "{"]), encoding="utf-8")
        data = json.loads(agents.agent_read("claude", SID))
        self.assertEqual([m["text"] for m in data["messages"]], ["question", "answer"])

    def test_claude_spare_and_ambiguous_are_not_relayed(self):
        row = dict(sessionId=SID, name="Test", entrypoint="claude-desktop")
        for rows in ([], [dict(row, spare=True)], [row, dict(row, sessionId="other")]):
            with patch.object(agents, "_live", return_value=rows), self.assertRaises(ValueError):
                agents._send_claude(SID, "message")

    def test_claude_exact_payload_one_use(self):
        path = self.root / "msg.json"
        agents._save(path, dict(id=SID, message="literal"))
        def hook():
            with patch("sys.stdin", io.StringIO('{"tool_name":"SendMessage"}')), \
                    patch("sys.stdout", new_callable=io.StringIO) as out:
                agents._relay_hook()
            return json.loads(out.getvalue())["hookSpecificOutput"]
        with patch.dict(os.environ, WIGNER_RELAY=str(path)), patch.object(agents, "_peer", return_value="target"):
            first = hook()["updatedInput"]
            self.assertEqual((first["to"], first["message"]), ("target", "literal"))
            self.assertEqual(hook()["permissionDecision"], "deny")

    def test_existing_codex_uses_queue_without_resume(self):
        server = Mock()
        server._request.side_effect = [{"thread": {"id": SID, "ephemeral": False}}, {"queuedSubmission": {"id": "q"}}]
        with patch.object(agents, "_codex", return_value=nullcontext(server)):
            self.assertEqual(agents._send_codex(SID, "polecenie"), "queued")
        self.assertEqual([c.args[0] for c in server._request.call_args_list], ["thread/read", "thread/queue/add"])
        self.assertEqual(server._request.call_args.args[1]["input"][0]["text"], "polecenie")

    def test_watch_waits_for_new_answer_then_announces_once(self):
        announce = Mock()
        agents._watch("codex", SID, "old")
        data = {"messages": [{"role": "assistant", "id": "old"}], "last_turn": "completed"}
        with patch.object(agents, "_read", return_value=data):
            agents.deliver_results(announce)
            data["messages"][0]["id"] = "new"
            data["queued"] = True
            agents.deliver_results(announce)
            data.update(queued=False, last_turn="inProgress")
            agents.deliver_results(announce)
            announce.assert_not_called()
            data["last_turn"] = "completed"
            agents.deliver_results(announce)
            agents.deliver_results(announce)
        announce.assert_called_once()

    def test_stop_only_own_worker(self):
        with self.assertRaises(ValueError):
            agents.agent_stop("claude", SID)
        agents._save(agents.STATE / ("claude-" + SID + ".json"),
                     dict(status="running", pid=os.getpid(), token="test"))
        with patch.object(agents, "_authorize"):
            agents.agent_stop("claude", SID)
        self.assertTrue((agents.STATE / "test.stop").exists())
