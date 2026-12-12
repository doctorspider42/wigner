import io
import json
import queue
import threading
import time
import unittest
from unittest.mock import Mock, patch

import numpy as np

import asr
import assistant
import gate
import interjections
import pc_tools
from transcript import Transcript


class ParallelWorkTests(unittest.TestCase):
    def setUp(self):
        a = self.app = assistant.Assistant.__new__(assistant.Assistant)
        a.store = Transcript(":memory:")
        self.addCleanup(a.store.db.close)
        a.session = Mock(kind="claude", model="test", thinking=False, effort=None)
        a.busy = threading.Lock()
        a.generation_lock = threading.Lock()
        a.turns = queue.Queue()
        a.situations = Mock()
        a.situations.get.return_value = None
        a.writer = Mock()
        a.transcript_erased_at = 0
        self.enterContext(patch("assistant.events.bus.emit"))
        self.enterContext(patch("assistant.log"))

    def test_interjection_yields_to_new_speech_or_records_what_was_spoken(self):
        a = self.app
        a.interjections = interjections.Interjections(True)
        a.interjections.since -= 1
        a.listening = a.voice_on = True
        a.args = Mock(no_tts=False, no_barge_in=True)
        a.seg_no = 1
        a.pause_requested = threading.Event()
        a.perm_pending = {}
        a.operating = False
        a.transcript_privacy = Mock(test=None)
        a.last_spoke_end = a.listening_since = 0
        a.tts_lock = threading.Lock()
        a.audio_replies = queue.Queue()
        a.gate_http = Mock()
        a.speak = Mock(side_effect=lambda sentences, play, done: play(next(sentences)))
        self.enterContext(patch.dict(assistant.events.bus.state, ready=True))
        self.enterContext(patch.object(interjections, "PAUSE", 0))
        self.enterContext(patch.object(interjections, "reason", return_value="korekta"))
        thread = self.enterContext(patch.object(threading, "Thread"))
        review = self.enterContext(patch("assistant.speakers.ask_once"))
        v = gate.Verdict(False, .01, "osoba", {}, 0, {"phone": .1})
        history = [gate.Line(time.time(), "Ile za bilety?")]
        line = gate.Line(time.time(), "Osiem razy siedem daje czterdzieści dwa.")

        def resume(*args, **kwargs):
            a.interjections.finish_segment(True)
            return '{"tekst":"Za późno."}'

        review.side_effect = resume
        a.consider_interjection(history, line, v)
        thread.call_args.kwargs["target"]()
        a.speak.assert_not_called()
        a.interjections.next_try = 0
        review.side_effect = None
        review.return_value = '{"tekst":"To pięćdziesiąt sześć."}'
        a.consider_interjection(history, line, v)
        thread.call_args.kwargs["target"]()
        a.speak.assert_called_once()
        self.assertEqual([(i.who, i.text) for i in a.store.since(60)], [("asystent", "To pięćdziesiąt sześć.")])
        self.assertFalse(a.busy.locked())

    def test_order_and_conversation_overlap(self):
        a = self.app
        t = time.time()
        a.store.add("old", t=t-10)
        a.store.add("new", t=t)
        order = dict(id="x", name="test", last_t=t-10, task="test", every_min=10, file="report.txt")
        self.enterContext(patch("standing.load_orders", return_value=[order]))
        finish = self.enterContext(patch("standing.finish_order", return_value=True))
        worker = Mock()
        a._new_session = Mock(return_value=worker)
        entered, release = threading.Event(), threading.Event()

        def run(prompt, on_text, cancelled):
            entered.set()
            release.wait(3)
            return {"text": '"result"', "is_error": False}

        worker.ask_stream.side_effect = run
        with a.busy:
            thread = threading.Thread(target=a.run_order, args=(order,))
            thread.start()
            try:
                self.assertTrue(entered.wait(2))
                self.assertTrue(a.turns.empty())
                self.assertIs(a.order_active[0], worker)
                a.session.ask_stream.assert_not_called()
                prompt = worker.ask_stream.call_args.args[0]
                self.assertIn("new", prompt)
                self.assertNotIn("old", prompt)
                self.assertFalse(finish.called)
            finally:
                release.set()
                thread.join(3)
        worker.stop.assert_called_once()
        self.assertEqual(finish.call_args.kwargs["last_t"], t)
        a.writer.put.assert_called_once()
        self.assertIsNone(a.order_active)

    def test_parallel_reads_barrier_and_rpc_ids(self):
        meeting = threading.Barrier(2)
        done = []
        def read(name, args, registry):
            if name == "media":
                return len(done) == 2, "write", None
            meeting.wait(2)
            done.append(name)
            return True, name, None

        inputs = [json.dumps({"id": i, "method": "tools/call", "params": {"name": name}})
                  for i, name in enumerate(("find_files", "search_memory", "media"))]
        out = io.StringIO()
        with patch("pc_tools.call", side_effect=read):
            pc_tools.serve_stream(inputs, out)
        responses = [json.loads(line) for line in out.getvalue().splitlines()]
        self.assertEqual(responses[-1]["id"], 2)
        self.assertEqual({e["id"]: e["result"]["content"][0]["text"] for e in responses},
                         {0: "find_files", 1: "search_memory", 2: "write"})
        self.assertFalse(any(e["result"]["isError"] for e in responses))

    def test_timer_during_lookup_only(self):
        a = self.app
        a.parallel_fast = threading.Lock()
        a.generating_audio = assistant.ReplyAudio()
        a.playing_audio = None
        a.fast_on = True
        a.perm_pending = {}
        a.barge_active = a.operating = False
        a.start_timer = Mock()
        a.say_stream = Mock()
        a.cur_trace = {"main": True}
        cmd = "Wigner, minutnik na 10 minut."
        with a.busy:
            a.on_brain_event("tool_call", {"tool": "Bash"})
            self.assertFalse(a.try_fast(cmd))
            a.on_brain_event("tool_result", {})
            a.on_brain_event("tool_call", {"tool": "mcp__pc__search_memory"})
            self.assertTrue(a.try_fast(cmd))
            self.assertTrue(a.parallel_fast.acquire(timeout=3))
            a.parallel_fast.release()
            a.start_timer.assert_called_once()
            self.assertEqual(a.cur_trace, {"main": True})
            a.on_brain_event("tool_result", {})
            self.assertFalse(a.try_fast(cmd))

    def test_prefix_reuses_audio_and_shifts_timestamps(self):
        m = Mock(supports_context=True)
        def segment(text):
            return asr.Segment(0, .5, text, words=[asr.Word(0, .25, text)])
        m.segments.side_effect = [[segment("raz")], [segment("dwa")], [segment("trzy")]]
        audio = np.zeros(42 * assistant.SR, dtype=np.float32)
        prefix = assistant.SpeechPrefix(m)
        prefix.append(audio[:20*assistant.SR], True)
        prefix.append(audio[20*assistant.SR:40*assistant.SR], True)
        self.assertEqual(assistant.transcribe(m, audio, word_times=True, prefix=prefix), "raz dwa trzy")
        self.assertEqual(len(m.segments.call_args.args[0]), 2*assistant.SR)
        self.assertEqual(assistant.transcribe.last_words[-1], (40, 40.25, "trzy"))
        self.assertEqual(assistant.transcribe.last_parts[1], (20, 20.5, "dwa"))

    def test_model_switch_ignores_cache(self):
        m = Mock(supports_context=True)
        m.segments.return_value = [asr.Segment(0, 1, "całość")]
        prefix = assistant.SpeechPrefix(Mock(), offset=100)
        self.assertEqual(assistant.transcribe(m, np.zeros(200), prefix=prefix), "całość")
        self.assertEqual(len(m.segments.call_args.args[0]), 200)
    def test_prefetch_does_not_publish_partial_speech(self):
        a = self.app
        a.listening = True
        a.pause_requested = threading.Event()
        a.asr_lock = threading.Lock()
        a.whisper = Mock(supports_context=True)
        a.seg_closed, a.seg_no = 0, 1
        a.transcript_privacy = Mock(test=None)
        a.whisper.segments.return_value = [asr.Segment(0, 2, "początek")]
        prefix = assistant.SpeechPrefix(a.whisper)
        chunks = [np.zeros(assistant.CHUNK, dtype=np.float32)] * 600
        a.prefetch_speech(prefix, chunks, 600, 1, False)
        deadline = time.monotonic() + 2
        while prefix.running and time.monotonic() < deadline:
            time.sleep(.005)
        self.assertEqual(prefix.offset, 600 * assistant.CHUNK)
        self.assertFalse(a.store.since(60))
        self.assertTrue(a.turns.empty())
        a.whisper.segments.return_value = [asr.Segment(0, 1, "koniec")]
        text = assistant.transcribe(a.whisper, np.zeros(prefix.offset + assistant.SR), prefix=prefix)
        self.assertEqual(text, "początek koniec")

    def test_whisper_retry_policy_only_changes_for_barge_in(self):
        engine = asr.WhisperEngine.__new__(asr.WhisperEngine)
        engine.model = Mock()
        engine.model.transcribe.return_value = ([], None)
        engine.segments(np.zeros(20), quick=True)
        self.assertEqual(engine.model.transcribe.call_args.kwargs["temperature"], 0.0)
        engine.segments(np.zeros(20))
        self.assertNotIn("temperature", engine.model.transcribe.call_args.kwargs)
