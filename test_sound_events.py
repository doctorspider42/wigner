import tempfile
import unittest
from pathlib import Path

import numpy as np

from brain import build_prompt
from sound_events import SoundDetector, SoundEvent, TimedSound, align_sounds, marked_text
from transcript import Transcript


class SoundEventsTest(unittest.TestCase):
    def test_sound_in_pause_and_overlapping_word(self):
        sound = TimedSound(SoundEvent("śmiech", 0.8), 0, 0)
        words = [(0.1, 0.5, " Wigner,"), (1.2, 1.5, " patrz!")]
        text = "Wigner, patrz!"
        for seconds, caption in [(0.8, "Wigner, [śmiech] patrz!"), (1.3, "Wigner, [śmiech w tle] patrz!")]:
            marks = align_sounds(text, words, [(seconds, sound)])
            self.assertEqual(marked_text(text, marks), caption)
        self.assertEqual(align_sounds(text, words[:1], [(0.8, sound)]), [])

    def test_aligned_caption_is_for_brain_and_display_only(self):
        import sqlite3
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "legacy.db"
            db = sqlite3.connect(path)
            db.execute("CREATE TABLE lines (t REAL, who TEXT, text TEXT)")
            db.close()
            store = Transcript(path)
            try:
                plain = "Wigner, patrz!"
                caption = "Wigner, [śmiech] patrz!"
                self.assertEqual(store.add(plain, caption=caption).text, plain)
                self.assertEqual([x.text for x in store.since(60, speech_only=True)], [plain])
                self.assertEqual([x.text for x in store.since(60)], [caption])
            finally:
                store.db.close()

    def test_burp_length_excludes_padding_and_counts_overlap_once(self):
        from collections import deque
        detector = SoundDetector.__new__(SoundDetector)
        detector.blocks = deque(maxlen=31)
        detector.reset()
        audio = np.zeros(23280, np.float32)
        audio[4800:18000] = 0.3
        for end in (15600, 23280):
            detector.samples = end
            detector.track_burp(audio[end - 15600:end], 0.8)
        hit = detector.finish_burp()
        self.assertAlmostEqual(hit.duration_s, (18000 - 4800) / 16000, delta=0.01)
        self.assertIsNone(detector.finish_burp())

    def test_sneeze_over_speech_and_overlapping_windows(self):
        detector = SoundDetector.__new__(SoundDetector)
        detector.active = set()
        scores = np.zeros(521)
        scores[0], scores[44] = 0.9, 0.7
        self.assertEqual(detector.onsets(scores), [("kichnięcie", 0.7)])
        scores[44] = 0.3
        self.assertEqual(detector.onsets(scores), [])
        scores[44] = 0.8
        self.assertEqual(detector.onsets(scores), [])
        detector.onsets(np.zeros(521))
        self.assertEqual(detector.onsets(scores), [("kichnięcie", 0.8)])

    def test_sound_reaches_reply_context_but_stays_out_of_gate_history(self):
        with tempfile.TemporaryDirectory() as tmp:
            store = Transcript(Path(tmp) / "transcript.db")
            try:
                store.add("[kichnięcie]", who=Transcript.SOUND)
                self.assertEqual(store.since(60, speech_only=True), [])
                line = store.add("Wigner, która godzina?")
                self.assertEqual(store.since(60, speech_only=True), [line])
                self.assertIn("OTOCZENIE: [kichnięcie]", build_prompt(store, Path(tmp)))
            finally:
                store.db.close()
