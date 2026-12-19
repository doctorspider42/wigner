import io
import struct
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import numpy as np

import diar_server
import phonon
import remote_audio


class AudioTest(unittest.TestCase):
    def test_change_only_one_route_and_remember_nodes(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(remote_audio, "CONFIG", Path(folder) / "audio.json"):
            remote_audio.CONFIG.write_text('{"phonon":"node","diar":"node"}', encoding="utf-8")
            remote_audio.configure("diar", "")
            self.assertIsNone(remote_audio.host_for("diar"))
            self.assertEqual(remote_audio.host_for("phonon"), "node")
            with self.assertRaises(ValueError):
                remote_audio.configure("remove", "node")
            remote_audio.configure("phonon", "")
            remote_audio.configure("add", "node2")
            self.assertEqual(remote_audio.config()["hosts"], ["node", "node2"])
            remote_audio.configure("remove", "node2")
            for name in ("-oProxyCommand=x", "node other", "../host", None):
                with self.assertRaises(ValueError):
                    remote_audio.configure("diar", name)
            self.assertEqual(remote_audio.config()["hosts"], ["node"])

    def test_selected_is_not_active_until_ready(self):
        ready = dict(ok=True, remote_host="node", device="cuda")
        local = dict(ok=True, device="cpu")
        self.assertEqual(remote_audio.status("node", local),
                         dict(selected="node", active="", device="cpu", state="fallback"))
        self.assertEqual(remote_audio.status("node", ready)["state"], "ready")
        self.assertEqual(remote_audio.status("", ready)["state"], "switching")
        self.assertEqual(remote_audio.status("", local)["state"], "ready")
        self.assertEqual(remote_audio.status("node", None)["state"], "offline")
        self.assertEqual(remote_audio.status("node", local, True)["state"], "inactive")

    @patch("remote_audio.AudioLink.start")
    @patch("phonon.PhononEngine")
    def test_reconfigure_services_live(self, local, start):
        local.return_value.device = "cpu"
        speech = phonon.RoutedPhonon("one", device="cpu")
        old = speech.link
        speech.set_host("one")
        self.assertIs(speech.link, old)
        speech.set_host(None)
        self.assertTrue(old.stop.is_set())
        self.assertIsNone(speech.info()["remote_host"])
        speech.set_host("two")
        self.assertEqual(speech.link.host, "two")
        local.assert_called_once()
        d = diar_server.RoutedDiarizer.__new__(diar_server.RoutedDiarizer)
        d.link = remote_audio.AudioLink(None, "diar")
        d.lock = d.link.lock
        d.reset()
        epoch, d.cache = d.epoch, object()
        cache = d.cache
        d.set_host("one")
        d.synced = Mock()
        d.set_host(None)
        self.assertIsNone(d.synced)
        self.assertEqual(d.epoch, epoch)
        self.assertIs(d.cache, cache)

    def test_frames(self):
        buf = io.BytesIO()
        remote_audio.send(buf, {"text": "Dzień dobry"}, b"\x00\n")
        remote_audio.send(buf, {"ping": True})
        buf.seek(0)
        self.assertEqual(remote_audio.receive(buf), ({"text": "Dzień dobry"}, b"\x00\n"))
        self.assertEqual(remote_audio.receive(buf), ({"ping": True}, b""))
        with self.assertRaises(EOFError):
            remote_audio.receive(io.BytesIO(buf.getvalue()[:9]))
        with self.assertRaises(ValueError):
            remote_audio.receive(io.BytesIO(struct.pack("<II", 1, remote_audio.LIMIT + 1)))

    @patch("remote_audio.AudioLink.start")
    @patch("phonon.PhononEngine")
    def test_voice_survives_invalid_pcm_and_reconnect(self, local, start):
        engine = local.return_value
        engine.sr, engine.voices, engine.style_name = 24000, ["Karolina"], "Karolina"
        engine.worker.poll.return_value = None
        speech = phonon.RoutedPhonon("test")
        speech.link.session = Mock()
        good = np.ones(4, dtype="<f4")
        speech.link.request = Mock(side_effect=[
            ({"sr": 24000}, np.array([np.nan], dtype="<f4").tobytes()),
            ({"sr": 24000}, good.tobytes())])
        self.assertIs(speech.say("Raz"), engine.say.return_value)
        engine.set_style.assert_called_once_with("Karolina")
        self.assertIsNone(speech.link.session)
        speech.link.session = Mock()
        np.testing.assert_array_equal(speech.say("Dwa"), good)
        self.assertEqual(speech.link.request.call_args.args[1], {"text": "Dwa", "voice": "Karolina"})
        engine.say.assert_called_once_with("Raz")

    @patch("diar_server.unpack_cache", return_value={})
    @patch("diar_server.pack_cache", return_value=({"frames": 2}, b"state"))
    def test_restore_once_per_session_and_reject_wrong_epoch(self, pack, unpack):
        d = diar_server.RoutedDiarizer.__new__(diar_server.RoutedDiarizer)
        d.device = "cpu"
        d.allow_cuda = False
        d.link = remote_audio.AudioLink("test", "diar")
        d.lock = d.link.lock
        d.reset()
        d.restore_cache = Mock(return_value=object())
        first = d.link.session = Mock()
        epoch = d.epoch
        reply = (dict(turns=[[0, 0.5, 0]], epoch=epoch, cache={}), b"new")
        d.link.request = Mock(side_effect=[reply, reply, (dict(turns=[], epoch="old"), b""), reply])
        a = np.zeros(16000, dtype="<f4")
        for _ in range(2):
            self.assertEqual(d._diarize(a, False), reply[0]["turns"])
        self.assertEqual(pack.call_count, 1)
        with patch.object(diar_server.Diarizer, "_diarize", return_value=[]) as fallback:
            self.assertEqual(d._diarize(a, False), [])
            fallback.assert_called_once_with(a, False)
        first.kill.assert_called_once()
        d.link.session = Mock()
        d._diarize(a, False)
        self.assertEqual(d.epoch, epoch)
        self.assertEqual(pack.call_count, 2)
        self.assertEqual(d.link.request.call_args.args[2], b"state" + a.tobytes())
        d.reset()
        self.assertNotEqual(d.epoch, epoch)
        self.assertIsNone(d.synced)


if __name__ == "__main__":
    unittest.main()
