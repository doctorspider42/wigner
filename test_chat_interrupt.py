import queue
from pathlib import Path
from tempfile import TemporaryDirectory
import threading
import time
import unittest
from unittest.mock import Mock, patch

from assistant import Assistant, InterjectionTurn, ReplyAudio, UserTurn, queue_iter, speak_chatterbox
from interjections import Interjections
from transcript import Transcript


@patch("assistant.events.bus.emit")
class InterjectionTurnTests(unittest.TestCase):
    def setUp(self):
        a = self.a = Assistant.__new__(Assistant)
        a.store = Transcript(":memory:")
        self.addCleanup(a.store.db.close)
        a.busy = threading.Lock()
        a.generation_lock = threading.Lock()
        a.audio_replies = queue.Queue()
        a.turns = queue.Queue()
        a.interjections = Interjections(False)
        a.barge_active = False
        a.transcript_erased_at = 0
        a.session = Mock()
        a.situations = Mock()
        a.situations.get.return_value = None
        a.operator_task = None
        a.handle_tag = Mock()
        self.enterContext(patch("assistant.DATA", Path(self.enterContext(TemporaryDirectory()))))
        self.enterContext(patch("assistant.log"))

        def respond(prompt, on_text, **kwargs):
            on_text("A gdyby tak założyć klub nocnych marków x")
            on_text("D? [MINUTNIK 30 | test]")
            return {"is_error": False}
        a.session.ask_stream.side_effect = respond

    def prepare_auto(self):
        a = self.a
        a.args = Mock(no_tts=False, no_barge_in=True)
        a.listening = a.voice_on = True
        a.listening_since = a.last_spoke_end = a.heard_at = 0
        a.pause_requested = threading.Event()
        a.tts_lock = threading.Lock()
        a.dictation_jobs = queue.Queue()
        a.operating = False
        a.perm_pending = {}
        a.transcript_privacy = Mock(test=None)
        a.speak = Mock(side_effect=lambda sentences, play, done: [play(s) for s in sentences])
        self.enterContext(patch.dict("assistant.events.bus.state", ready=True, thinking=False,
                                     vad=False, muted=False, speaking=False, dictating=False))
        auto = a.interjections.spontaneous
        auto.enabled = True
        auto.activity = time.time() - 181
        return auto

    def play_one(self):
        a = self.a
        def playback():
            audio = a.audio_replies.get(timeout=2)
            try:
                a.say_stream(queue_iter(audio.sentences), chat_t=audio.chat_t,
                             audio=audio, interjection=audio.spontaneous_token)
            finally:
                audio.done.set()
                a.audio_replies.task_done()
        worker = threading.Thread(target=playback)
        worker.start()
        a.spontaneous_tick()
        worker.join(3)
        self.assertFalse(worker.is_alive())

    def test_spontaneous_silence_uses_session_and_waits_for_human(self, emit):
        auto = self.prepare_auto()
        self.play_one()
        a = self.a
        self.assertIn("automatyczne zagadywanie", a.session.ask_stream.call_args.args[0].instructions)
        a.handle_tag.assert_not_called()
        self.assertEqual(a.store.recent_messages(1)[0].text, "A gdyby tak założyć klub nocnych marków?")
        self.assertIsNone(auto.opportunity(time.time() + 4000, 0))

    def test_automatic_model_can_decline(self, emit):
        auto = self.prepare_auto()
        def decline(prompt, on_text, **kwargs):
            on_text("[CISZA]")
            return {"is_error": False}
        self.a.session.ask_stream.side_effect = decline
        self.play_one()
        self.a.speak.assert_not_called()
        self.assertEqual(self.a.store.recent_messages(1), [])
        self.assertEqual(auto.silence_checks, 1)

    def test_new_voice_cancels_pending_comment(self, emit):
        self.prepare_auto()
        def respond(prompt, on_text, **kwargs):
            on_text("Za późno. ")
            self.a.interjections.begin_segment()
            return {"is_error": False}
        self.a.session.ask_stream.side_effect = respond
        self.play_one()
        self.a.speak.assert_not_called()
        self.assertEqual(self.a.store.recent_messages(1), [])

    @patch("assistant.save_settings")
    def test_auto_opt_out_and_busy_guards(self, save, emit):
        a = self.a
        auto = self.prepare_auto()
        a.voice_on = False
        a.spontaneous_tick()
        a.voice_on = True
        a.pause_requested.set()
        a.spontaneous_tick()
        a.pause_requested.clear()
        a.on_command({"cmd": "set_spontaneous", "enabled": False})
        a.spontaneous_tick()
        save.assert_called_once_with(spontaneous=False)
        self.assertTrue(auto.token.is_set())
        self.assertFalse(a.interjections.spontaneous.enabled)
        a.session.ask_stream.assert_not_called()

    def test_same_session_before_and_after_interjection(self, emit):
        a = self.a
        a.situations.get.return_value = Mock()
        a.situations.get.return_value.describe.return_value = "Wieczór"
        def typed(text):
            line = a.store.add(text, who=Transcript.TYPED, to_me=True)
            a.answer_streaming(1, turn=UserTurn(text, "czat", None, [], line.t))
        typed("Lubię sowy.")
        a.handle_tag.reset_mock()
        a.answer_streaming(1, turn=InterjectionTurn(time.time()))
        a.handle_tag.assert_not_called()
        typed("A czemu?")
        first, manual, followup = [call.args[0] for call in a.session.ask_stream.call_args_list]
        self.assertIn("czat użytkownika", first.instructions)
        self.assertIn("Wieczór", manual.instructions)
        self.assertIn("ręczne wtrącenie", manual.instructions)
        self.assertNotIn("czat użytkownika", manual.instructions)
        self.assertNotIn("ręczne wtrącenie", followup.instructions)
        self.assertIn("klub nocnych marków", followup.entries[-2][1])
        self.assertEqual(len(followup.entries), 4)

    def test_silence_and_double_click(self, emit):
        a = self.a
        for _ in range(2):
            a.on_command({"cmd": "chat_interject"})
        self.assertEqual(a.turns.qsize(), 1)
        a.answer_streaming(1, turn=a.turns.get_nowait())
        self.assertEqual(a.session.ask_stream.call_args.args[0].entries, [])
        audio = a.audio_replies.get_nowait()
        self.assertEqual(audio.script, ["A gdyby tak założyć klub nocnych marków?"])
        self.assertEqual([(i.who, i.text, i.t) for i in a.store.recent_messages(6)],
                         [("asystent", audio.sentences.get_nowait(), audio.chat_t)])
        self.assertIsNone(audio.sentences.get_nowait())
        self.assertFalse(a.interjections.enabled)

    def test_room_context_at_click_only(self, emit):
        a = self.a
        now = time.time()
        a.store.add("stare ustalenia", t=now-3600)
        for i in range(9):
            a.store.add(f"wątek {i}", t=now-10+i)
        a.store.add("hałas", who=Transcript.SOUND, t=now-1)
        a.store.add("późniejsze", t=now+1)
        a.answer_streaming(1, turn=InterjectionTurn(now))
        prompt = a.session.ask_stream.call_args.args[0].render()
        self.assertIn("stare ustalenia", prompt)
        self.assertIn("hałas", prompt)
        self.assertNotIn("późniejsze", prompt)

    @patch("assistant.brain.ask")
    def test_no_separate_session_on_failure(self, fallback, emit):
        self.a.session.ask_stream.side_effect = RuntimeError("offline")
        self.a.answer_streaming(1, turn=InterjectionTurn(time.time()))
        fallback.assert_not_called()
        self.assertEqual(self.a.store.recent_messages(1), [])

    def test_cancel_during_generation(self, emit):
        a = self.a
        a.stop_speaking = threading.Event()
        a.played = []
        def cancel(prompt, on_text, **kwargs):
            a.chat_interrupt()
            a.generating_audio.done.set()
            on_text("Za późno.")
            return {"is_error": False}
        a.session.ask_stream.side_effect = cancel
        a.answer_streaming(1, turn=InterjectionTurn(time.time()))
        a.session.interrupt.assert_called_once()
        self.assertIsNone(a.audio_replies.get_nowait().sentences.get_nowait())
        self.assertNotIn("Za późno", a.store.recent_messages(1)[0].text)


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
