import time
import unittest
from unittest.mock import Mock, patch

import gate
import interjections as ij


class InterjectionTest(unittest.TestCase):
    def setUp(self):
        self.policy = ij.Interjections(True)
        now = self.policy.since + 1
        self.history = [gate.Line(now, "Ile zapłacimy za bilety?")]
        self.line = gate.Line(now + 2, "Osiem razy siedem daje czterdzieści dwa.")
        self.verdict = gate.Verdict(False, .01, "osoba", {}, 0, {"phone": .1})
        self.client = Mock()
        self.answer = {"choice": "korekta", "probabilities": {"korekta": .92}}
        self.client.post.return_value.json.return_value = {"answers": {"interjection": self.answer}}
        self.review = Mock(return_value='{"tekst":"To pięćdziesiąt sześć."}')
        self.speak = Mock()
        self.report = Mock()
        self.idle = Mock(return_value=True)

    def run_candidate(self):
        with patch.object(ij.threading, "Thread") as thread, patch.object(ij, "PAUSE", 0):
            self.policy.schedule(self.history, self.line, self.verdict, self.client,
                                 self.idle, self.review, self.speak, self.report)
            if thread.called:
                thread.call_args.kwargs["target"]()

    def test_speaks_once_and_waits_five_minutes(self):
        self.run_candidate()
        self.run_candidate()
        self.review.assert_called_once()
        self.speak.assert_called_once_with("To pięćdziesiąt sześć.", self.policy.cancelled)
        self.assertGreater(self.policy.next_try - time.monotonic(), 299)

    def test_no_work_without_consent_or_during_phone_media_or_direct_speech(self):
        self.policy.enabled = False
        self.run_candidate()
        self.policy.enabled = True
        self.verdict.directed = True
        self.run_candidate()
        self.verdict.directed = False
        self.verdict.addressee = "media"
        self.run_candidate()
        self.verdict.addressee = "osoba"
        self.verdict.signals["phone"] = .9
        self.run_candidate()
        self.client.post.assert_not_called()

    def test_alone_or_before_opt_in(self):
        self.history[0].t = self.policy.since - 1
        self.run_candidate()
        self.history.clear()
        self.run_candidate()
        self.client.post.assert_not_called()

    def test_uncertain_local_decision(self):
        self.answer["probabilities"]["korekta"] = .4
        self.run_candidate()
        self.review.assert_not_called()

    def test_open_question_after_silence_survives_empty_sound(self):
        self.history.clear()
        self.line.text = "Kojarzy ktoś, z czego stolicą jest Canberra?"
        def noise(prompt, system):
            self.assertIn("Tryb pytanie.", prompt)
            self.policy.quiet.clear()
            return '{"tekst":"Canberra jest stolicą Australii."}'
        self.review.side_effect = noise
        def resolve(timeout):
            self.policy.finish_segment(False)
            return True
        with patch.object(self.policy.quiet, "wait", side_effect=resolve) as wait, patch.object(ij, "STALLED", 0):
            self.run_candidate()
            wait.assert_called_once()
        self.client.post.assert_not_called()
        self.speak.assert_called_once_with("Canberra jest stolicą Australii.", self.policy.cancelled)

    def test_open_question_yields_to_answer_while_waiting_for_asr(self):
        self.history.clear()
        self.line.text = "Czy ktoś wie ile to siedem razy osiem?"
        def answer(prompt, system):
            self.policy.quiet.clear()
            return '{"tekst":"Pięćdziesiąt sześć."}'
        self.review.side_effect = answer
        def resolve(timeout):
            self.policy.finish_segment(True)
            return True
        with patch.object(self.policy.quiet, "wait", side_effect=resolve) as wait, patch.object(ij, "STALLED", 0):
            self.run_candidate()
            wait.assert_called_once()
        self.speak.assert_not_called()

    def test_speech_resumes_during_review(self):
        def resume(*args):
            self.policy.cancel()
            return '{"tekst":"Za późno."}'
        self.review.side_effect = resume
        self.run_candidate()
        self.review.assert_called_once()
        self.speak.assert_not_called()

    def test_silence_and_retry_limit(self):
        self.review.return_value = "{}"
        self.run_candidate()
        self.run_candidate()
        self.review.assert_called_once()
        self.speak.assert_not_called()
        self.assertIn("model milczy", self.report.call_args_list[0].args[0])

    def test_invalid_or_action_output(self):
        for raw in ('{"tekst":"[AKCJA]"}', '{"tekst":"ok","akcja":"wyłącz"}', '[]',
                    '{"tekst":"Pierwsze. Drugie."}', '{"tekst":"' + 'x'*161 + '"}'):
            self.assertIsNone(ij.sentence(raw))

    def test_stalled_conversation_waits_longer(self):
        self.answer.update(choice="pomoc", probabilities={"pomoc": .91})
        with patch.object(ij.threading.Event, "wait", return_value=False) as wait:
            self.run_candidate()
            self.assertGreater(wait.call_args.args[0], 6)
        self.speak.assert_called_once()
