import json
import queue
import subprocess
import sys
import threading
import time
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np

import conversation_memory as memory
import pc_tools
from transcript import Transcript


class MemoryTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.store = Transcript(self.root / "data" / "transcript.db")
        self.addCleanup(self.store.db.close)
        self.t = (int(time.time() // memory.BUCKET) - 1000) * memory.BUCKET + 1
        self.db = self.store.db

    def flush(self):
        while memory.index_text(self.store):
            pass

    def test_clock_lookup_uses_raw_history_and_reports_actual_time(self):
        self.store.add("za daleko", t=self.t - 1900)
        self.store.add("rozmawiamy o aucie", t=self.t - 1400)
        self.store.add("muzyka", Transcript.SOUND, t=self.t)
        self.store.add("bliżej", t=self.t + 40)
        at = time.strftime("%Y-%m-%d %H:%M", time.localtime(self.t))
        with patch.object(memory, "ROOT", self.root), patch.object(memory, "encoder") as encoder:
            result = memory.search_memory(at=at)
            encoder.assert_not_called()
        self.assertIn("rozmawiamy o aucie", result)
        self.assertIn(time.strftime("%H:%M:%S", time.localtime(self.t + 40)), result.splitlines()[0])
        self.assertNotIn("za daleko", result)
        self.assertNotIn("muzyka", result)

    def test_mcp_replies_before_another_request_or_eof(self):
        self.store.add("test archiwum", t=self.t)
        memory.prepare(self.store)
        self.flush()
        with subprocess.Popen(
            [sys.executable, "-c", "import pc_tools as p, sys; p.ROOT=p.Path(sys.argv[1]); p.serve()", str(self.root)],
            cwd=Path(pc_tools.__file__).parent, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            encoding="utf-8", creationflags=pc_tools.NOWIN,
        ) as process:
            replies = queue.Queue()
            reader = threading.Thread(target=lambda: replies.put(process.stdout.readline()), daemon=True)
            reader.start()
            try:
                process.stdin.write(json.dumps({"id": 1, "method": "tools/call", "params": {
                    "name": "search_memory", "arguments": {"query": "archiwum"}}}) + "\n")
                process.stdin.flush()
                reply = json.loads(replies.get(timeout=10))["result"]
                self.assertFalse(reply["isError"], reply)
                self.assertIn("test archiwum", reply["content"][0]["text"])
            finally:
                process.kill()
                reader.join(2)

    def test_worker_timeout_falls_back_to_words(self):
        timeout = subprocess.TimeoutExpired("memory", 10)
        result = subprocess.CompletedProcess([], 0, stdout='{"result":"ok"}')
        with patch.object(subprocess, "run", side_effect=[timeout, result]) as run:
            self.assertEqual(pc_tools.search_memory("auto"), "ok")
        self.assertEqual([json.loads(c.kwargs["input"])["semantic"] for c in run.call_args_list], [True, False])
        self.assertTrue(all(c.kwargs["timeout"] for c in run.call_args_list))

    def test_existing_history_dates_and_keyword_only_mcp(self):
        self.store.add("numer faktury AX934", t=self.t)
        self.store.add("AX934 innego dnia", t=self.t + 86400)
        self.store.add("AX934 tło", Transcript.SOUND, t=self.t)
        memory.prepare(self.store)
        self.flush()
        memory.prepare(self.store)
        self.assertFalse(memory.index_text(self.store))
        day = time.strftime("%Y-%m-%d", time.localtime(self.t))
        with patch.object(pc_tools, "ROOT", self.root), patch.object(pc_tools, "TOOLS_LOG", self.root / "log"):
            ok, result, _ = pc_tools.call("search_memory", dict(query="AX934", date_from=day, date_to=day))
            self.assertTrue(ok, result)
            self.assertIn("numer faktury", result)
            self.assertNotIn("innego dnia", result)
            self.assertNotIn("tło", result)
            self.assertFalse((self.root / "log").exists())

    def test_vector_only_match_and_partial_forget(self):
        memory.prepare(self.store)
        self.store.add("zostaje", t=self.t)
        self.store.add("kabriolet", t=self.t + 1)
        self.flush()
        def encode(text):
            self.assertTrue("kabriolet" in text or text == "query: auto")
            return np.array([1., 0.])
        memory.index_vector(self.store, encode)
        self.assertIn("kabriolet", memory.search(self.db, "auto", 0, time.time(), 1, encode)[0])
        self.store.forget_since(self.t + 1, self.root / "export")
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM memory_chunks").fetchone()[0], 0)
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM memory_text").fetchone()[0], 0)
        self.flush()
        self.assertFalse(memory.search(self.db, "kabriolet", 0, time.time(), 1))
        self.assertTrue(memory.search(self.db, "zostaje", 0, time.time(), 1))

    def test_deletion_during_encoding_and_late_insert(self):
        memory.prepare(self.store)
        self.store.add("pierwsza", t=self.t)
        self.flush()
        self.store.add("druga", t=self.t + 5)
        self.flush()
        self.assertEqual(len(memory.search(self.db, "druga", 0, time.time(), 3)), 1)
        def erase(text):
            self.store.forget_since(self.t, self.root / "export")
            self.store.add("nowa", t=self.t)
            self.flush()
            return np.array([1., 0.])
        memory.index_vector(self.store, erase)
        self.assertEqual(self.db.execute("SELECT vec FROM memory_chunks").fetchall(), [(None,)])

    def test_retention_and_long_text(self):
        memory.prepare(self.store)
        self.store.add("abc " * 800 + "koniec", t=self.t)
        self.flush()
        self.assertTrue(memory.search(self.db, "koniec", 0, time.time(), 2))
        self.store.retention = 3600
        self.store.add("nowe")
        self.assertFalse(memory.search(self.db, "koniec", 0, time.time(), 2))

    def test_vector_pagination_with_equal_timestamps(self):
        memory.prepare(self.store)
        vec = np.array([0., 1.], dtype="<f2").tobytes()
        with self.db:
            self.db.executemany("INSERT INTO memory_chunks(first,model,vec) VALUES(?,?,?)",
                                [(self.t, memory.MODEL_ID, vec)] * 1025)
        hits = memory.nearest(self.db, np.array([0., 1.]), self.t, self.t + 1)
        self.assertIn(1025, hits)
        self.assertFalse(memory.nearest(self.db, np.array([0., 1.]), 0, self.t))

    @unittest.skipUnless(memory.WEIGHTS.exists() and memory.TOKENIZER.exists(), "brak lokalnego modelu")
    def test_polish_semantic_recall(self):
        memory.prepare(self.store)
        self.store.add("Chciałbym kupić Mazdę MX-5, mały kabriolet z Japonii.", t=self.t)
        self.store.add("Na obiad zjedzmy pierogi z kapustą.", t=self.t + 180)
        self.flush()
        while memory.index_vector(self.store, memory.encoder()):
            pass
        query = "japoński samochód"
        self.assertFalse(memory.search(self.db, query, 0, time.time(), 2))
        with patch.object(memory, "ROOT", self.root):
            result = memory.search_memory(query, limit=1)
            self.assertIn("Mazdę", result)
            self.assertNotIn("pierogi", result)
