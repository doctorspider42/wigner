import json
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import assistant
import brain
import speakers


class AgentPermissions(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.settings = self.folder / "settings.json"
        self.enterContext(patch.object(brain, "SETTINGS_FILE", self.settings))
        self.enterContext(patch.object(assistant, "SETTINGS", self.settings))
        self.enterContext(patch.object(assistant.events.bus, "emit"))
        self.app = assistant.Assistant.__new__(assistant.Assistant)
        self.app.speakers = Mock(epoch="one")
        self.app.last_voice = ""
        self.app.refresh_brain_soon = Mock()

    def test_modes(self):
        for mode, flag, sandbox in (("ask", None, "read-only"), ("auto", "auto", "workspace-write"),
                                    ("full", "bypassPermissions", "danger-full-access")):
            self.app.on_command(dict(cmd="set_brain_perms", agent=True, mode=mode, dir=str(self.folder)))
            p = brain.session_access()
            self.assertEqual(p["mode"], mode)
            flags = brain.claude_flags(self.folder, p)
            self.assertEqual(brain.PERM_TOOL in flags, mode != "full")
            if flag:
                self.assertEqual(flags[flags.index("--permission-mode") + 1], flag)
            else:
                self.assertNotIn("--permission-mode", flags)
            with patch.object(brain, "mcp_servers", return_value={}):
                cfg = json.loads(brain.mcp_config_path(self.folder, p).read_text(encoding="utf-8"))
                self.assertEqual("zgoda" in cfg["mcpServers"], mode != "full")
            access = brain.codex_access(p, self.folder / "data")
            self.assertEqual(access["sandbox"], sandbox)
            self.assertEqual(access["approvalPolicy"] == "never", mode != "ask")
            self.assertEqual(access["cwd"], str(self.folder / "data" if mode == "ask" else self.folder))

    def test_disabled_and_invalid_mode(self):
        self.assertEqual(brain.session_access()["mode"], "ask")
        assistant.save_settings(agent_mode="full", brain_agent=False)
        self.assertNotIn("bypassPermissions", brain.claude_flags(self.folder))
        self.assertEqual(brain.codex_access(brain.session_access(), self.folder)["sandbox"], "read-only")
        with self.assertRaises(ValueError):
            self.app.on_command(dict(cmd="set_brain_perms", mode="other"))
        assistant.save_settings(agent_mode="other")
        self.assertEqual(brain.session_access()["mode"], "ask")

    def test_session_reloads_permissions(self):
        for cls in (brain.Session, brain.CodexSession):
            assistant.save_settings(brain_agent=True, agent_mode="full")
            session = cls(self.folder)
            session.proc = Mock()
            session.proc.poll.return_value = None
            session.thread_id = "thread"
            session.started_at = time.time()
            session.name = brain.gate.ASSISTANT_NAME
            session.access = brain.session_access()
            self.assertIsNone(session._needs_restart())
            assistant.save_settings(agent_mode="ask")
            self.assertEqual(session._needs_restart(), "zmiana uprawnień")

    def test_voice_is_pinned_by_epoch_and_slot(self):
        app = self.app
        first, second = speakers.Turn(0, 1, 0), speakers.Turn(1, 2, 1)
        voice = app.last_voice = app.single_voice([first])
        self.assertFalse(app.is_boss(voice))
        with self.assertRaises(ValueError):
            app.on_command(dict(cmd="set_brain_perms", boss=app.single_voice([second])))
        app.on_command(dict(cmd="set_brain_perms", boss=voice))
        self.assertTrue(app.is_boss(app.single_voice([first, first])))
        turn = assistant.UserTurn("test", "", {"voice_id": voice}, [], 1.0)
        self.assertIn("głos szefa", app.turn_source(turn))
        self.assertIn("czat użytkownika", app.turn_source(assistant.UserTurn("test", "", None, [], 2.0)))
        for turns in (None, [], [second], [first, second]):
            self.assertFalse(app.is_boss(app.single_voice(turns)))
        app.speakers.epoch = "two"
        self.assertFalse(app.is_boss(voice))
        self.assertIn("niezweryfikowany", app.turn_source(turn))
        self.assertFalse(app.is_boss(app.single_voice([first])))
        app.on_command(dict(cmd="set_brain_perms", boss=""))
        self.assertEqual(brain.brain_perms()["boss"], "")
