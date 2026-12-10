"""Manifest modeli mowy i rozwiązywanie nazw (bez GPU i bez pobierania)."""
import os
import tempfile
import unittest
from pathlib import Path

import asr


class ManifestTest(unittest.TestCase):
    def test_manifest_is_consistent(self):
        man = asr.manifest()
        ids = [m["id"] for m in man["models"]]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertIn(man["default"], ids)
        for m in man["models"]:
            self.assertIn(m["engine"], man["engines"])
            for k in ("name", "repo", "weights", "size_gb", "vram_gb", "license"):
                self.assertIn(k, m, f"{m['id']}: brak {k}")

    def test_resolve_accepts_ids_and_old_whisper_names(self):
        self.assertEqual(asr.resolve("large-v3-turbo")["id"], "whisper-large-v3-turbo")
        self.assertEqual(asr.resolve("cohere-transcribe-2")["engine"], "cohere")
        self.assertEqual(asr.resolve(None)["id"], asr.manifest()["default"])
        self.assertEqual(asr.resolve("small")["engine"], "faster-whisper")   # dowolny model faster-whispera

    def test_model_installed_looks_for_weights_in_snapshot(self):
        with tempfile.TemporaryDirectory() as d:
            old = os.environ.get("HF_HUB_CACHE")
            os.environ["HF_HUB_CACHE"] = d
            try:
                m = asr.find("cohere-transcribe-2-nano")
                self.assertFalse(asr.model_installed(m))
                snap = asr.repo_dir(m["repo"]) / "snapshots" / "abc"
                snap.mkdir(parents=True)
                (snap / "config.json").write_text("{}")
                self.assertFalse(asr.model_installed(m))
                (snap / m["weights"]).write_bytes(b"x" * 10)
                self.assertTrue(asr.model_installed(m))
                self.assertGreater(asr.dir_gb(Path(d)), 0)
            finally:
                if old is None:
                    os.environ.pop("HF_HUB_CACHE")
                else:
                    os.environ["HF_HUB_CACHE"] = old


if __name__ == "__main__":
    unittest.main()
