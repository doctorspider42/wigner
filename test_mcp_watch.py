import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

import brain


class McpWatchTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.file = self.root / "mcp_servers.json"
        self.enterContext(patch.object(brain, "USER_MCP_FILE", self.file))
        self.enterContext(patch.object(brain, "PC_TOOLS", False))
        self.clock = self.enterContext(patch.object(brain.time, "monotonic", return_value=0))
        self.servers = {"a": {"url": "http://localhost:9000", "headers": {"Authorization": "old"}},
                        "b": {"command": "example"}, "off": {"disabled": True}}
        self.save()

    def save(self):
        self.file.write_text(json.dumps({"mcpServers": self.servers}), encoding="utf-8")

    def test_reload_only_after_two_matching_reads_and_idle(self):
        session = brain.Session(self.root)
        session.proc = Mock()
        session.proc.poll.return_value = None
        session.mcp_watch = brain.McpWatch()
        session.start = Mock()
        session.warm = Mock()
        self.servers["a"]["headers"]["Authorization"] = "new"
        self.save()
        brain.refresh_mcp(session, lambda: True)
        self.file.write_text("{", encoding="utf-8")
        brain.refresh_mcp(session, lambda: True)
        self.save()
        brain.refresh_mcp(session, lambda: True)
        brain.refresh_mcp(session, lambda: False)
        with session.lock:
            brain.refresh_mcp(session, lambda: True)
        session.start.assert_not_called()
        brain.refresh_mcp(session, lambda: True)
        session.start.assert_called_once_with("zmiana konfiguracji MCP")
        session.warm.assert_called_once()
        data = json.loads(brain.mcp_config_path(self.root).read_text("utf-8"))
        self.assertEqual(data["mcpServers"]["a"]["headers"]["Authorization"], "new")
        self.assertEqual(brain.codex_mcp_servers()["a"]["http_headers"]["Authorization"], "new")

    def test_disabled_and_formatting_ignored_then_enable_and_remove(self):
        watch = brain.McpWatch()
        self.servers["off"]["command"] = "different"
        self.file.write_text(json.dumps({"mcpServers": self.servers}, indent=4, sort_keys=True))
        for _ in range(3):
            self.assertIsNone(watch.reason())
        self.servers["off"]["disabled"] = False
        self.save()
        self.assertIsNone(watch.reason())
        self.assertTrue(watch.reason())
        watch = brain.McpWatch()
        self.file.unlink()
        self.assertIsNone(watch.reason())
        self.assertTrue(watch.reason())

    def test_backoff_per_server_survives_rotation_and_resets_after_success(self):
        watch = brain.McpWatch()
        status = [{"name": "a", "status": "connected"}, {"name": "b", "status": "failed"}]
        for delay in (10, 30, 120):
            watch.observe(status)
            self.clock.return_value += delay - 1
            watch.observe(status)
            self.assertIsNone(watch.reason())
            self.clock.return_value += 1
            self.assertEqual(watch.reason(), watch.retry_reason)
            watch = brain.McpWatch(watch)
        watch.observe(status)
        self.clock.return_value += 1000
        self.assertIsNone(watch.reason())
        watch.observe([])  # a disappeared, b still exhausted
        self.clock.return_value += 10
        self.assertEqual(watch.reason(), watch.retry_reason)
        watch.observe(status)
        self.assertIsNone(watch.reason())
        watch.observe([{"name": n, "status": "connected"} for n in ("a", "b")])
        watch.observe(status)
        self.clock.return_value += 10
        self.assertEqual(watch.reason(), watch.retry_reason)

    def test_claude_init_filters_unmanaged_and_disabled(self):
        session = brain.Session(self.root)
        session.proc = Mock()
        session.mcp_watch = brain.McpWatch()
        servers = [{"name": n, "status": "failed"} for n in ("a", "off", "global")]
        servers.append({"name": "b", "status": "connected"})
        session.lines.put(json.dumps({"type": "system", "subtype": "init", "mcp_servers": servers}))
        session.lines.put(json.dumps({"type": "result"}))
        with patch.object(session, "_needs_restart", return_value=None):
            session.ask_stream("hello", lambda _: None)
        self.assertEqual(session.mcp_watch.failed, {"a"})

    @patch("brain.time.sleep")
    def test_codex_slow_start_and_stale_status(self, sleep):
        session = brain.CodexSession(self.root)
        session.thread_id = "live"
        session.mcp_watch = brain.McpWatch()
        session._request = Mock(side_effect=[
            {"data": [{"name": "a", "runtimeStatus": {"type": "starting"}}]},
            {"data": [{"name": n, "tools": {"foo": {}}} for n in ("a", "b")]}])
        session._mcp_status("old")
        session._request.assert_not_called()
        session._mcp_status("live")
        self.assertEqual(session._request.call_count, 2)
        self.clock.return_value += 100
        self.assertIsNone(session.mcp_watch.reason())

    def test_missing_local_root_does_not_restart_the_whole_conversation(self):
        folder = self.root / "offline"
        self.servers["b"] = {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", str(folder)]}
        self.save()
        watch = brain.McpWatch()
        status = [{"name": "a", "status": "connected"}, {"name": "b", "status": "failed"}]
        for _ in range(5):
            watch.observe(status)
            self.clock.return_value += 150
            self.assertIsNone(watch.reason())
            watch = brain.McpWatch(watch)
        watch.observe(status)
        self.clock.return_value += 150
        folder.mkdir()
        self.assertEqual(watch.reason(), watch.retry_reason)
