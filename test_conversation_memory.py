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

    def test_existing_history_dates_and_keyword_only_mcp(self):
        self.store.add("numer faktury AX934", t=self.t)
        self.store.add("AX934 innego dnia", t=self.t + 86400)
        self.store.add("AX934 tło", Transcript.SOUND, t=self.t)
        memory.prepare(self.store)
        self.flush()
        memory.prepare(self.store)
        self.assertFalse(memory.index_text(self.store))
        day = time.strftime("%Y-%m-%d", time.localtime(self.t))
        with patch.object(memory, "ROOT", self.root), patch.object(pc_tools, "TOOLS_LOG", self.root / "log"):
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
