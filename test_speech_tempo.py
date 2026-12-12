import unittest
from unittest.mock import Mock, patch

import numpy as np

from assistant import Assistant, speech_tempo


class SpeechTempoTests(unittest.TestCase):
    def test_duration_and_pitch(self):
        sr = 24000
        pcm = np.sin(2 * np.pi * 440 * np.arange(sr * 2) / sr).astype(np.float32)
        self.assertIs(speech_tempo(pcm, sr, 1.0), pcm)
        for speed in (0.7, 1.25, 2.0):
            with self.subTest(speed=speed):
                result = speech_tempo(pcm, sr, speed)
                self.assertAlmostEqual(len(result) / sr, 2 / speed, delta=0.05)
                peak = np.argmax(abs(np.fft.rfft(result))) * sr / len(result)
                self.assertAlmostEqual(peak, 440, delta=2)

    @patch("assistant.log")
    @patch("assistant.events.bus.emit")
    @patch("assistant.save_settings")
    def test_separate_settings(self, save, emit, log):
        a = Assistant.__new__(Assistant)
        a.http = Mock()
        a.args = Mock(tts="auto")
        a.voice_pref = {"speed": 1.15}
        a.http.get.return_value.status_code = 200
        a.http.get.return_value.json.return_value = {"engine": "phonon", "voices": ["Karolina"]}
        self.assertEqual(a.phonon_speed(), 1.0)
        a.set_voice(None, 1.25, None)
        save.assert_called_once_with(voice={"speed": 1.15, "phonon_speed": 1.25})
        self.assertEqual(emit.call_args.kwargs["speed"], 1.25)
        a.http.post.assert_not_called()
        a.http.get.return_value.json.return_value = {"engine": "supertonic", "voices": ["F3"], "speed": 1.15}
        a.emit_voice()
        self.assertEqual(emit.call_args.kwargs["speed"], 1.15)
