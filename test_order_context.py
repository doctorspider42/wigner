import json
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import assistant
import pc_tools
import standing
from transcript import Transcript


class OrderContextTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(standing, "ORDERS", self.root / "orders.json"))
        self.enterContext(patch("assistant.events.bus.emit"))
        self.enterContext(patch("assistant.log"))
        self.app = a = assistant.Assistant.__new__(assistant.Assistant)
        a.store = Transcript(":memory:")
        self.addCleanup(a.store.db.close)
        a.session = Mock(kind="claude", model="opus", effort=None, thinking=False)
        a.transcript_erased_at = 0
        a.situations = Mock()
        a.situations.get.return_value = None
        a.writer = Mock()
        self.worker = Mock()
        self.worker.ask_stream.return_value = {"text": '"nowy wpis"', "is_error": False}
        a._new_session = Mock(return_value=self.worker)
        self.t = time.time() - 10
        self.path = self.root / "report.md"

    def add(self, **options):
        with patch("standing.time.time", return_value=self.t - 1800):
            pc_tools.standing_order("add", task="Pisz kronikę", name="kronika", file=str(self.path), **options)
        order, = standing.load_orders()
        standing.finish_order(order, last_t=self.t)
        return standing.load_orders()[0]

    def test_only_new_lines_advance_the_cursor(self):
        order = self.add(thinking=True, context_min=3, previous_entry=True)
        self.path.write_text("Zakończenie starego wpisu.", encoding="utf-8")
        for offset, text in [(-200, "za stare"), (-170, "tło rozmowy"), (0, "na granicy"), (5, "nowy wątek")]:
            self.app.store.add(text, t=self.t + offset)
        self.app.run_order(order)
        self.app._new_session.assert_called_once_with("claude", "opus", None, True)
        self.assertFalse(self.app.session.thinking)
        prompt = self.worker.ask_stream.call_args.args[0]
        before, current = prompt.split("Koniec tła.")
        self.assertIn("Zakończenie starego wpisu.", before)
        self.assertNotIn("za stare", prompt)
        self.assertIn("tło rozmowy", before)
        self.assertIn("na granicy", before)
        self.assertNotIn("na granicy", current)
        self.assertNotIn("nowy wątek", before)
        self.assertIn("nowy wątek", current)
        saved, = standing.load_orders()
        self.assertEqual(saved["last_t"], self.t + 5)
        self.assertNotIn("starego wpisu", json.dumps(saved))
        self.app.run_order(saved)
        self.worker.ask_stream.assert_called_once()
        self.app.writer.put.assert_called_once()

    def test_settings_are_partial_and_inheritance_is_restorable(self):
        order = self.add(thinking=True, context_min=5)
        pc_tools.standing_order("configure", name="kronika", previous_entry=True, thinking=False)
        edited, = standing.load_orders()
        self.assertEqual(edited, dict(order, previous_entry=True, thinking=False))
        pc_tools.standing_order("configure", name=order["id"], thinking="inherit")
        edited, = standing.load_orders()
        self.assertNotIn("thinking", edited)
        self.assertEqual(edited["context_min"], 5)
        cmd = dict(cmd="edit_task", kind="order", id=edited["id"], name="kronika", rule=edited["task"],
                   every_min=edited["every_min"], file=edited["file"])
        standing.manage_task(dict(cmd, thinking=True, context_min=2, previous_entry=False))
        standing.manage_task(cmd)
        self.assertEqual(standing.load_orders()[0], dict(edited, thinking=True, context_min=2, previous_entry=False))
        standing.manage_task(dict(cmd, thinking=None))
        self.assertNotIn("thinking", standing.load_orders()[0])

    def test_reject_invalid_settings_without_overwriting_order(self):
        order = self.add()
        for bad in [dict(context_min=-1), dict(context_min=1441), dict(context_min=True),
                    dict(previous_entry="false"), dict(thinking="yes")]:
            with self.assertRaises(ValueError):
                pc_tools.standing_order("configure", name="kronika", **bad)
        self.assertEqual(standing.load_orders(), [order])

    def test_no_context_across_silence_or_pause(self):
        order = self.add(thinking=False, context_min=1)
        self.app.session.thinking = True
        self.app.store.add("stary temat", t=self.t)
        self.app.store.add("po ciszy", t=self.t + 80)
        self.app.run_order(order)
        self.assertNotIn("stary temat", self.worker.ask_stream.call_args.args[0])
        self.app._new_session.assert_called_once_with("claude", "opus", None, False)
        cmd = dict(kind="order", id=order["id"], cmd="set_task_enabled")
        standing.manage_task(dict(cmd, enabled=False))
        self.app.store.add("w trakcie pauzy", t=self.t + 90)
        with patch("standing.time.time", return_value=self.t + 100):
            standing.manage_task(dict(cmd, enabled=True))
        self.app.store.add("po wznowieniu", t=self.t + 103)
        self.app.run_order(standing.load_orders()[0])
        self.assertNotIn("w trakcie pauzy", self.worker.ask_stream.call_args.args[0])
        self.assertIn("po wznowieniu", self.worker.ask_stream.call_args.args[0])

    def test_csv_excel_and_text_use_saved_content(self):
        path = self.root / "x.csv"
        columns = ["kto", "co"]
        order = dict(previous_entry=True, file=str(path))
        self.assertEqual(standing.report_context(order, columns), "")
        standing.append_rows(path, columns, [["Ada", "pierwszy"], ["Marek", "raz; dwa\ntrzy"]])
        self.assertEqual(json.loads(standing.report_context(order, columns)), ["Marek", "raz; dwa\ntrzy"])
        path = self.root / "x.xlsx"
        path.touch()
        order["file"] = str(path)
        with patch("office.excel_last_row", return_value=["Ada", "ostatni"]) as read:
            self.assertEqual(standing.report_context(dict(order, previous_entry=False), columns), "")
            self.assertEqual(json.loads(standing.report_context(order, columns)), ["Ada", "ostatni"])
            read.assert_called_once_with(path, 2)
        self.path.write_text("abc" * 10000 + "żółć", encoding="utf-8")
        tail = standing.report_context(dict(order, file=str(self.path)), None)
        self.assertEqual(len(tail), standing.REPORT_CONTEXT_CHARS)
        self.assertTrue(tail.endswith("żółć"))


if __name__ == "__main__":
    unittest.main()
