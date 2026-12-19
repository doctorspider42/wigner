import time
import unittest
from unittest.mock import Mock, patch

import gate
import interjections as ij


class SpontaneousTest(unittest.TestCase):
    def test_opportunities_are_bounded(self):
        auto = ij.Spontaneous(True)
        auto.heard(100)
        auto.candidate = 100
        self.assertIsNone(auto.opportunity(111, 0))
        self.assertEqual(auto.opportunity(112, 0), "pauza")
        self.assertIsNone(auto.opportunity(130, 0))
        self.assertEqual(auto.opportunity(280, 0), "cisza")
        self.assertIsNone(auto.opportunity(1179, 0))
        self.assertEqual(auto.opportunity(1180, 0), "cisza")
        self.assertIsNone(auto.opportunity(9999, 0))

    def test_recent_reply_and_cooldown(self):
        auto = ij.Spontaneous(True)
        auto.heard(100)
        auto.candidate = 100
        self.assertIsNone(auto.opportunity(122, 105))
        auto.delivered(130)
        auto.heard(150)
        auto.candidate = 150
        self.assertIsNone(auto.opportunity(170, 130))
        self.assertEqual(auto.opportunity(430, 130), "cisza")


    def test_higher_level_speaks_sooner_and_more_often(self):
        auto = ij.Spontaneous(True, 3)
        auto.heard(100)
        auto.candidate = 100
        self.assertIsNone(auto.opportunity(103, 0))
        self.assertEqual(auto.opportunity(104, 0), "pauza")
        auto.delivered(104)
        auto.heard(120)
        auto.candidate = 120
        self.assertIsNone(auto.opportunity(148, 104))
        self.assertEqual(auto.opportunity(149, 104), "pauza")
        self.assertEqual(auto.opportunity(194, 104), "cisza")
        calm = ij.Spontaneous(True, 0)
        calm.heard(100)
        calm.candidate = 100
        self.assertIsNone(calm.opportunity(119, 0))
        self.assertEqual(calm.opportunity(120, 0), "pauza")

    def test_level_of_rejects_junk(self):
        self.assertEqual([ij.level_of(v) for v in (0, 3, 4, -1, True, "2", None)], [0, 3, 1, 1, 1, 1, 1])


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

    def run_candidate(self, known=True):
        with patch.object(ij.threading, "Thread") as thread, patch.object(ij, "PAUSE", 0):
            self.policy.schedule(self.history, self.line, self.verdict, self.client,
                                 self.idle, self.review, self.speak, self.report, known=known)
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

    def test_level_moves_local_threshold_and_breaks(self):
        self.answer.update(choice="cisza", probabilities={"cisza": .6, "korekta": .3, "pomoc": .1})
        self.policy = ij.Interjections(True, level=2)
        self.run_candidate()
        self.review.assert_not_called()
        self.policy = ij.Interjections(True, level=3)
        self.run_candidate()
        prompt, system = self.review.call_args.args
        self.assertIn("Tryb korekta.", prompt)
        self.assertEqual(system, ij.system(3))
        self.assertNotEqual(system, ij.SYSTEM)
        self.speak.assert_called_once()
        self.assertLess(self.policy.next_try - time.monotonic(), 46)

    def test_default_level_ignores_weaker_reason_than_silence(self):
        self.answer.update(choice="cisza", probabilities={"cisza": .4, "korekta": .58})
        self.run_candidate()
        self.review.assert_not_called()

    def test_eager_level_accepts_single_statement(self):
        self.history.clear()
        self.run_candidate()
        self.client.post.assert_not_called()
        self.policy = ij.Interjections(True, level=2)
        self.run_candidate()
        self.speak.assert_called_once()

    def test_group_question_near_direct_threshold(self):
        question = "Kojarzy ktoś jak jest stolica Australii?"
        v = gate.Verdict(True, .3002, "osoba", {}, 0, {"phone": .1789, "to_assistant": .0906})
        self.assertTrue(self.policy.group_question(question, v))
        self.assertFalse(self.policy.group_question("Wigner, jaka jest stolica Australii?", v))
        self.assertFalse(ij.Interjections(False).group_question(question, v))
        v.signals["to_assistant"] = .9
        self.assertFalse(self.policy.group_question(question, v))

    def test_tv_only_defers_pending_question(self):
        self.line.text = "Kojarzy ktoś jak jest stolica Australii?"
        ad = "Sprawdź naszą ofertę i już dziś otwórz konto w banku."
        self.assertFalse(self.policy.check_background(ad))
        def review(*args):
            self.policy.begin_segment()
            return '{"tekst":"Canberra."}'
        def resolve(timeout):
            self.assertGreater(timeout, 0)
            self.assertTrue(self.policy.check_background(ad))
            self.assertFalse(self.policy.check_background("Canberra."))
            self.policy.finish_segment(not self.policy.background(self.client, ad))
            return True
        self.client.post.return_value.json.return_value = {"answers": {
            "source": {"choice": "media", "probabilities": {"media": .91}}}}
        self.review.side_effect = review
        with patch.object(self.policy.playable, "wait", side_effect=resolve), patch.object(ij, "STALLED", 0):
            self.run_candidate()
        self.speak.assert_called_once()
        self.assertFalse(self.policy.check_background(ad))

    def test_uncertain_tv_or_failed_check_yields_to_people(self):
        self.client.post.return_value.json.return_value = {"answers": {
            "source": {"choice": "media", "probabilities": {"media": .68}}}}
        self.assertFalse(self.policy.background(self.client, "Mam konto w banku."))
        self.client.post.side_effect = TimeoutError
        self.assertFalse(self.policy.background(self.client, "Mam konto w banku."))

    def test_open_question_after_silence_survives_empty_sound(self):
        self.history.clear()
        self.line.text = "Kojarzy ktoś, z czego stolicą jest Canberra?"
        def noise(prompt, system):
            self.assertIn("Tryb pytanie.", prompt)
            self.policy.begin_segment()
            return '{"tekst":"Canberra jest stolicą Australii."}'
        self.review.side_effect = noise
        def resolve(timeout):
            self.policy.finish_segment(False)
            return True
        with patch.object(self.policy.playable, "wait", side_effect=resolve) as wait, patch.object(ij, "STALLED", 0):
            self.run_candidate()
            wait.assert_called_once()
        self.client.post.assert_not_called()
        self.speak.assert_called_once_with("Canberra jest stolicą Australii.", self.policy.cancelled)

    def test_open_question_yields_to_answer_while_waiting_for_asr(self):
        self.history.clear()
        self.line.text = "Czy ktoś wie ile to siedem razy osiem?"
        def answer(prompt, system):
            self.policy.begin_segment()
            return '{"tekst":"Pięćdziesiąt sześć."}'
        self.review.side_effect = answer
        def resolve(timeout):
            self.policy.finish_segment(True)
            return True
        with patch.object(self.policy.playable, "wait", side_effect=resolve) as wait, patch.object(ij, "STALLED", 0):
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

    def test_known_person_can_get_reply_during_media(self):
        def review(*args):
            self.policy.begin_segment()
            self.policy.confirm_media(self.policy.pending)
            return '{"tekst":"To pięćdziesiąt sześć."}'
        self.review.side_effect = review
        self.run_candidate()
        self.assertFalse(self.policy.quiet.is_set())
        self.speak.assert_called_once()
        self.assertFalse(self.policy.media_playing())

    def test_unknown_voice_cannot_override_new_speech(self):
        def review(*args):
            self.policy.begin_segment()
            self.policy.confirm_media(self.policy.pending)
            return '{"tekst":"To pięćdziesiąt sześć."}'
        self.review.side_effect = review
        with patch.object(self.policy.playable, "wait", return_value=False):
            self.run_candidate(known=False)
        self.speak.assert_not_called()

    def test_media_review_only_receives_recording(self):
        self.policy.media = True
        self.verdict.addressee = "media"
        self.run_candidate(known=False)
        prompt, system = self.review.call_args.args
        self.assertEqual(system, ij.MEDIA_SYSTEM)
        self.assertNotIn(self.history[0].text, prompt)
        self.assertIn(self.line.text, prompt)
        self.speak.assert_called_once()

    def test_media_must_not_answer_questions(self):
        self.policy.media = True
        self.verdict.addressee = "media"
        self.line.text = "Czy ktoś wie ile to siedem razy osiem?"
        self.run_candidate(known=False)
        self.review.assert_not_called()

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
