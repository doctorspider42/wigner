import tempfile
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import numpy as np

import assistant
import brain
from transcript import Transcript
from transcript_privacy import TranscriptPrivacy, settings


class TranscriptPrivacyTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.data = Path(temp.name)
        a = self.app = assistant.Assistant.__new__(assistant.Assistant)
        a.store = Transcript(self.data / "transcript.db")
        self.addCleanup(a.store.db.close)
        a.listening = True
        a.pause_requested = threading.Event()
        a.asr_lock = threading.Lock()
        a.perm_lock = threading.Lock()
        a.generation_lock = threading.Lock()
        a.busy = threading.Lock()
        a.stop_speaking = threading.Event()
        a.generating_audio = None
        a.perm_pending = {}
        a.speakers_on = lambda: False
        a.whisper = None
        a.last_spoke_end = 0.0
        a.last_reply = "poprzednia odpowiedź"
        a.missed = [(time.time(), "sekret")]
        a.transcript_erased_at = 0.0
        a.args = SimpleNamespace(silence_ms=700, wav=True)
        a.situations = SimpleNamespace(get=lambda: None)
        a.session = Mock(kind="claude", model="test", effort=None, thinking=False)
        a._new_session = Mock(return_value=Mock())
        a.try_fast = Mock(return_value=False)
        a.add_heard = Mock(side_effect=self.add_heard)
        a.watch_heard = Mock()
        a.maybe_tag_speakers = Mock()
        a.enqueue_turn = Mock()
        a.save_segment = Mock()
        self.events = Mock()
        a.transcript_privacy = TranscriptPrivacy(
            settings("żuraw", 10, True), a.emit_privacy_test, a.emit_privacy_preview,
        )
        self.whisper = Mock(last_parts=[], last_lp=0.0, last_words=[])
        for target, value in (("DATA", self.data), ("transcribe", self.whisper), ("log", Mock())):
            p = patch.object(assistant, target, value)
            p.start()
            self.addCleanup(p.stop)
        p = patch.object(assistant.events, "bus", self.events)
        p.start()
        self.addCleanup(p.stop)
        p = patch("transcript_privacy.Timer")
        p.start()
        self.addCleanup(p.stop)

    def add_heard(self, text, *_):
        line = self.app.store.add(text)
        self.app.heard_lines = [line]
        return line

    def hear(self, text):
        self.whisper.return_value = text
        self.app.on_segment(np.zeros(assistant.SR))

    def test_keyword_clears_history_before_next_direct_turn(self):
        a = self.app
        a.transcript_privacy.configure(settings("Niech żuraw odleci.", 10, True))
        now = time.time()
        a.store.add("starszy kontekst", t=now - 20)
        a.store.add("sekret", t=now - 2)
        export = a.store.dump(self.data / "transcript_full.txt")
        old_session = a.session

        self.hear("Wigner, NIECH ŻURAW ODLECI! Tego też nie zapisuj.")

        self.assertEqual([line.text for line in a.store.since(60)], ["starszy kontekst"])
        self.assertFalse(export.exists())
        self.assertEqual(a.missed, [])
        self.assertIsNot(old_session, a.session)
        a.enqueue_turn.assert_not_called()
        a.watch_heard.assert_not_called()
        a.save_segment.assert_not_called()
        self.assertNotIn("ŻURAW", str(self.events.emit.call_args_list))
        self.assertTrue(any(call.args[0] == "transcript_erased" and call.kwargs["deleted"] == 1
                            for call in self.events.emit.call_args_list))

        self.hear("Wigner, co omawialiśmy?")
        turn = a.enqueue_turn.call_args.args[0]
        prompt = brain.build_prompt(a.store, self.data, turn.route, through=turn.timestamp)
        self.assertIn("Wigner, co omawialiśmy?", prompt)
        self.assertIn("starszy kontekst", prompt)
        self.assertNotIn("sekret", prompt)
        self.assertNotIn("ŻURAW", prompt)
        self.assertNotIn("sekret", export.read_text(encoding="utf-8"))

    def test_dry_run_takes_precedence_over_the_live_keyword(self):
        a = self.app
        phrase = "Niech żuraw odleci."
        a.transcript_privacy.configure(settings(phrase, 10, True))
        a.store.add("zachowana transkrypcja")
        for spoken in ("żuraw", "niech odleci żuraw", "niech żuraw jutro odleci"):
            self.assertEqual(a.transcript_privacy.inspect(spoken), (False, None))
        a.transcript_privacy.start_test(phrase)
        self.hear("Niech żuraw")
        self.events.emit.assert_any_call("privacy_test_preview", text="Niech żuraw", partial=False)
        self.assertIsNotNone(a.transcript_privacy.test)
        self.hear("NIECH zuraw odleci!")
        self.events.emit.assert_any_call("privacy_test", result="matched")
        self.assertEqual([line.text for line in a.store.since(60)], ["zachowana transkrypcja"])
        a.enqueue_turn.assert_not_called()
        a._new_session.assert_not_called()

    def test_erasure_failure_reports_its_own_status(self):
        a = self.app
        a.store.add("zachowana transkrypcja")
        with patch.object(a.store, "forget_since", side_effect=PermissionError("test")):
            self.hear("żuraw")
        self.events.emit.assert_any_call("transcript_erase_failed")
        self.assertFalse(any(call.args[0] == "transcript_erased" for call in self.events.emit.call_args_list))
        self.assertEqual([line.text for line in a.store.since(60)], ["zachowana transkrypcja"])

    def test_desktop_feedback_is_silent(self):
        with patch("pc_tools.notify") as notify:
            self.app.notify_privacy_result("Usunięto transkrypcję", "Usunięte wpisy: 1.")
        notify.assert_called_once_with("Usunięto transkrypcję", "Usunięte wpisy: 1.", silent=True)

    def test_interim_text_is_visible_before_the_utterance_finishes(self):
        a = self.app
        a.transcript_privacy.start_test("żuraw")
        test = a.transcript_privacy.test
        a.seg_closed = 0

        def finish_speaking(*args):
            a.seg_closed = 1
            return "Żuraw"

        self.whisper.side_effect = finish_speaking
        a.peek_privacy_test(np.zeros(assistant.SR), 1, test)
        self.events.emit.assert_any_call("privacy_test_preview", text="Żuraw", partial=True)
        self.assertIs(a.transcript_privacy.test, test)
        a.enqueue_turn.assert_not_called()
        a._new_session.assert_not_called()

    def test_preview_stays_out_of_the_event_log_and_replay(self):
        path = self.data / "events.jsonl"
        bus = assistant.events.Bus(0, log_path=path)
        self.addCleanup(bus._log.close)
        bus.emit("privacy_test_preview", text="tajna fraza", partial=True)
        self.assertFalse(bus._backlog)
        self.assertEqual(path.read_text(encoding="utf-8"), "")

    def test_sample_captured_during_a_finished_test_stays_local(self):
        privacy = self.app.transcript_privacy
        privacy.start_test("żuraw")
        test = privacy.test
        privacy.expire_test(test)
        self.assertEqual(privacy.inspect("żuraw", test), (True, None))
        self.assertEqual(privacy.inspect("żurawie"), (False, None))
        self.assertEqual(privacy.inspect("żuraw"), (True, 10))


if __name__ == "__main__":
    unittest.main()
