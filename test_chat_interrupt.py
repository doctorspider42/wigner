import threading
import unittest
from unittest.mock import Mock, patch

from assistant import Assistant, ReplyAudio, speak_chatterbox


class ChatInterruptTests(unittest.TestCase):
    @patch("assistant.events.bus.emit")
    @patch("assistant.voice_stream")
    def test_soft_pause_only_between_complete_audio_fragments(self, voice_stream, emit):
        http = Mock()
        http.post.return_value.headers = {"X-Sample-Rate": "24000"}
        http.post.return_value.content = bytes(24000 * 4)
        output = voice_stream.return_value
        output.samplerate = 24000
        boundaries = []
        speak_chatterbox(["Pierwsze.", "Drugie."], http,
                         wait_for_voice=lambda: boundaries.append(output.write.call_count))
        self.assertEqual(boundaries, [0, 30])
        self.assertEqual(output.write.call_count, 60)

    def setUp(self):
        a = self.assistant = Assistant.__new__(Assistant)
        a.generation_lock = threading.Lock()
        a.active_session = Mock()
        a.played = ["Pierwsze zdanie."]
        a.stop_speaking = threading.Event()
        a.operator_task = "zadanie"
        a.generating_audio = None

    @patch("assistant.events.bus.emit")
    @patch("assistant.voice_stream")
    def test_abort_output_mid_sentence(self, voice_stream, emit):
        a = self.assistant
        audio = a.generating_audio = ReplyAudio()
        a.stop_speaking = audio.stopped
        http = Mock()
        http.post.return_value.headers = {"X-Sample-Rate": "24000"}
        http.post.return_value.content = bytes(24000 * 4)
        output = voice_stream.return_value
        output.write.side_effect = lambda block: a.on_command({"cmd": "chat_interrupt"})
        speak_chatterbox(["Pierwsze.", "Drugie."], http, stop=a.stop_speaking)
        output.write.assert_called_once()
        output.abort.assert_called_once()
        output.stop.assert_not_called()
        a.active_session.interrupt.assert_called_once()

    @patch("assistant.events.bus.emit")
    def test_speech_after_generation(self, emit):
        a = self.assistant
        a.on_command({"cmd": "chat_interrupt"})
        self.assertTrue(a.stop_speaking.is_set())
        self.assertIsNone(a.operator_task)
        a.active_session.interrupt.assert_not_called()
        emit.assert_called_once_with("interrupted", why=a.interrupted, played=a.played[0])

    @patch("assistant.events.bus.emit")
    def test_new_task_while_previous_reply_is_playing(self, emit):
        a = self.assistant
        audio = a.generating_audio = ReplyAudio()
        a.on_command({"cmd": "chat_interrupt"})
        self.assertTrue(a.stop_speaking.is_set())
        self.assertTrue(audio.stopped.is_set())
        self.assertIsNone(audio.sentences.get_nowait())
        a.active_session.interrupt.assert_called_once()

    @patch("assistant.events.bus.emit")
    def test_stop_before_first_sentence_even_after_previous_stop(self, emit):
        a = self.assistant
        a.stop_speaking.set()
        audio = a.generating_audio = ReplyAudio()
        a.on_command({"cmd": "chat_interrupt"})
        self.assertTrue(audio.stopped.is_set())
        a.active_session.interrupt.assert_called_once()
