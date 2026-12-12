import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import brain
import integrations


class ZitterTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(TemporaryDirectory())) / "Local AppData"
        self.enterContext(patch.dict(os.environ, LOCALAPPDATA=str(root)))
        self.enterContext(patch.object(brain, "USER_MCP_FILE", root / "mcp_servers.json"))
        self.bridge = root / "ZitterBrowserBridge/venv/Scripts/zitter-browser-mcp.exe"
        self.form = {"name": "zitter-browser", "preset": "zitter"}

    def test_missing_bridge_leaves_config_untouched(self):
        integrations.save({"preset": "mem", "name": "pamiec"})
        before = brain.USER_MCP_FILE.read_bytes()
        with self.assertRaisesRegex(ValueError, "Zitter Browser Bridge"):
            integrations.save(self.form)
        self.assertEqual(brain.USER_MCP_FILE.read_bytes(), before)

    def test_both_engines_and_permissions(self):
        self.bridge.parent.mkdir(parents=True)
        self.bridge.touch()
        name = integrations.save(self.form)
        for servers in (brain.mcp_servers(), brain.codex_mcp_servers()):
            self.assertEqual(servers[name], {"command": str(self.bridge)})
        self.assertIn("read_page", brain.user_mcp_prompt())
        self.assertIn(name, brain.allowed_mcp())
        form = integrations.to_ui(name, brain.user_mcp_servers()[name])
        self.assertEqual(form["preset"], "zitter")
        integrations.save(dict(form, name=name, old_name=name, allow=False))
        self.assertNotIn(name, brain.allowed_mcp())
        brain.set_user_mcp_enabled(name, False)
        self.assertNotIn(name, brain.mcp_servers())
        self.assertNotIn("Zitter", brain.user_mcp_prompt())
