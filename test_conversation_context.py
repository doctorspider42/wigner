import time
import json
from unittest.mock import Mock, patch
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

    def test_message_count_ignores_length_and_background_sounds(self):
        self.store.add("pominięta", t=self.now - 4)
        first = self.store.add("ż" * 25000, Transcript.TYPED, t=self.now - 3)
        for i in range(10):
            self.store.add(str(i), Transcript.SOUND, t=self.now - 2)
        last = self.store.add("odpowiedź", "asystent", t=self.now)
        rows = self.store.recent_messages(2)
        self.assertEqual([row for row in rows if row.who != Transcript.SOUND], [first, last])
        self.assertEqual(len(rows), 7)
        self.assertEqual(self.store.recent_messages(0), [])

    def test_session_sends_changes_and_recovers_after_failure(self):
        with TemporaryDirectory() as tmp:
            session = brain.Session(Path(tmp))
            session.proc = Mock()
            session.history_entries = []
            def send(error=False):
                prompt = brain.conversation_prompt(self.store, Path(tmp))
                session.lines.put(json.dumps({"type": "result", "is_error": error}))
                session.ask_stream(prompt, lambda _: None)
                return json.loads(session.proc.stdin.write.call_args.args[0])["message"]["content"]

            with patch.object(session, "_needs_restart", return_value=None):
                session.started_at = time.time()
                self.store.add("stary temat", t=self.now - 3600)
                self.assertIn("stary temat", send())
                self.store.add("spóźniona", t=self.now - 4000)
                self.store.add("nowe pytanie", t=self.now)
                delta = send(error=True)
                self.assertNotIn("stary temat", delta)
                self.assertIn("spóźniona", delta)
                self.assertIn("nowe pytanie", delta)
                self.assertIn("stary temat", send())

    def test_year_archive_and_daily_export(self):
        day = 86400
        self.store.add("expired", t=self.now - 366 * day)
        self.store.add("archived", t=self.now - 364 * day, to_me=True)
        self.store.add("today", t=self.now, to_me=True)
        self.assertEqual(self.store.retention, 365 * day)
        self.assertEqual(brain.RECENT_MESSAGES, 100)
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
