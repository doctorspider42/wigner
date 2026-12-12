import unittest
from unittest.mock import Mock, patch

import httpx
import numpy as np

from remote_whisper import RoutedWhisper, WhisperTunnel, parse_segments


class RemoteWhisperTests(unittest.TestCase):
    def setUp(self):
        self.engine = RoutedWhisper("auto", Mock(), Mock())
        self.addCleanup(self.engine.close)
        self.local = Mock(device="cuda/int8_float16")
        self.engine.local = self.local
        self.remote = WhisperTunnel("node", self.engine._changed)
        self.addCleanup(self.remote.client.close)
        self.engine.tunnel = self.remote
        self.remote.url = "http://127.0.0.1:1234"
        self.audio = np.zeros(16000, dtype=np.float32)
        self.engine.prepare()

    def test_disconnect_and_recovery(self):
        model = self.local.model.model
        model.unload_model.assert_called_once_with(to_cpu=True)
        with patch.object(self.remote.client, "post", side_effect=httpx.ReadTimeout("offline")):
            result = self.engine.segments(self.audio, context="test", word_times=True)
        self.assertIs(result, self.local.segments.return_value)
        self.local.segments.assert_called_once_with(self.audio, language="pl", context="test",
                                                    word_times=True, quick=False)
        model.load_model.assert_called_once_with(keep_cache=True)
        self.assertIsNone(self.remote.url)
        self.remote.url = "http://127.0.0.1:1235"
        self.engine._changed()
        self.assertTrue(self.engine.parked)
        self.assertEqual(model.unload_model.call_count, 2)

    def test_silence_is_not_a_failure(self):
        with patch.object(self.remote, "decode", return_value=[]):
            self.assertEqual(self.engine.segments(self.audio), [])
        self.local.segments.assert_not_called()

    def test_words_and_confidence(self):
        s, = parse_segments([[0, 1, " Test", 0.1, -0.3, [[0.1, 0.8, " Test"]]]])
        self.assertEqual(s.words[0].word, " Test")
        self.assertEqual(s.avg_logprob, -0.3)
        with self.assertRaises(ValueError):
            parse_segments([[0, 1, " Test", float("nan"), -0.3, []]])

    def test_deselect_restores_local_and_stops_audio(self):
        self.engine.select(None)
        with patch.object(self.remote, "decode") as remote:
            self.engine.segments(self.audio, quick=True)
            remote.assert_not_called()
        self.assertFalse(self.engine.parked)
        self.local.segments.assert_called_once()
