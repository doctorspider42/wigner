import time
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import brain
from transcript import Transcript


class ConversationContextTests(unittest.TestCase):
    def setUp(self):
        self.store = Transcript(":memory:")
        self.addCleanup(self.store.db.close)
        self.now = time.time()

    def test_long_pause_and_queued_turn(self):
        self.store.add("ustalenia sprzed ośmiu godzin", t=self.now - 8 * 3600)
        turn = self.store.add("wróćmy do tematu", Transcript.TYPED, t=self.now - 1)
        self.store.add("późniejsza wiadomość" * 30000, t=self.now)
        with TemporaryDirectory() as tmp:
            prompt = brain.build_prompt(self.store, Path(tmp), through=turn.t)
        self.assertIn("ustalenia sprzed ośmiu godzin", prompt)
        self.assertIn("wróćmy do tematu", prompt)
        self.assertNotIn("późniejsza wiadomość", prompt)

    def test_budget_counts_labels_and_newlines(self):
        self.store.add("za stare", t=self.now - 3)
        first = self.store.add("żółć", Transcript.TYPED, t=self.now - 2)
        last = self.store.add("odpowiedź", "asystent", t=self.now)
        expected = Transcript.fmt([first, last])
        self.assertEqual(self.store.recent_text(len(expected)), expected)
        self.assertEqual(self.store.recent_text(len(expected) - 1), Transcript.fmt([last]))
        self.assertEqual(self.store.recent_text(3), "edź")
        self.assertEqual(self.store.recent_text(0), "")

    def test_year_archive_and_daily_export(self):
        day = 86400
        self.store.add("expired", t=self.now - 366 * day)
        self.store.add("archived", t=self.now - 364 * day, to_me=True)
        self.store.add("today", t=self.now, to_me=True)
        self.assertEqual(self.store.retention, 365 * day)
        self.assertEqual(brain.RECENT_CHARS, 500_000)
        self.assertEqual(self.store.db.execute("SELECT COUNT(*) FROM lines").fetchone()[0], 2)
        rows, more = self.store.history()
        self.assertEqual([row[2] for row in rows], ["archived", "today"])
        self.assertFalse(more)
        with TemporaryDirectory() as tmp:
            prompt = brain.build_prompt(self.store, Path(tmp))
            export = (Path(tmp) / "transcript_full.txt").read_text(encoding="utf-8")
        self.assertIn("archived", prompt)
        self.assertNotIn("archived", export)
        self.assertIn("today", export)

    def test_custom_retention_on_reopen(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "test.db"
            store = Transcript(path)
            store.add("old", t=self.now - 3600)
            store.db.close()
            store = Transcript(path, retention_min=10)
            try:
                self.assertEqual(store.db.execute("SELECT COUNT(*) FROM lines").fetchone()[0], 0)
            finally:
                store.db.close()
