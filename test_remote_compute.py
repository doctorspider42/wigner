import unittest
from unittest.mock import Mock, patch

import httpx

import gate
from remote_compute import GateClient, GatePool, RemoteGate, settings, validate_hosts


class PoolTest(unittest.TestCase):
    hosts = [{"host": "pc", "windows": True}, {"host": "node", "windows": False}]

    def test_priority_and_failover(self):
        pool = GatePool(Mock())
        with patch.object(RemoteGate, "configure"):
            pool.configure(True, hosts=self.hosts)
            first, second = pool.workers
            for worker in pool.workers:
                self.addCleanup(worker.client.close)
                worker.url = "ready"
                worker.request = Mock(return_value=worker.host)
            self.assertEqual(pool.request({}), "pc")
            second.request.assert_not_called()
            first.request.return_value = None
            self.assertEqual(pool.request({}), "node")
            first.request.return_value = "pc"
            self.assertEqual(pool.request({}), "pc")
            pool.configure(True, hosts=self.hosts[::-1])
            self.assertIs(pool.workers[0], second)
            self.assertEqual(pool.request({}), "node")
            pool.configure(True, hosts=[])
            self.assertIsNone(pool.request({}))

    def test_legacy_config_is_not_resurrected_after_removal(self):
        data = Mock()
        data.__truediv__ = Mock(return_value=Mock())
        data.__truediv__.return_value.read_text.return_value = "node"
        self.assertEqual(settings({"mac_basal": False}, data), ([self.hosts[1]], False))
        self.assertEqual(settings({"basal_hosts": []}, data), ([], False))

    def test_only_unique_aliases(self):
        for bad in ["-oProxyCommand=x", "pc; cmd", "a b", "PC", ""]:
            with self.assertRaises(ValueError):
                validate_hosts(self.hosts + [dict(host=bad, windows=True)])


class RemoteGateTest(unittest.TestCase):
    def setUp(self):
        self.worker = RemoteGate("ssh-test", Mock())
        self.addCleanup(self.worker.client.close)
        self.local = Mock(return_value=httpx.Response(200, json={"local": True}))
        self.client = GateClient(self.worker, transport=httpx.MockTransport(self.local))
        self.addCleanup(self.client.close)
        self.payload = {"questions": {"a": {"type": "noul"}}, "state": "test"}

    def ask(self):
        return self.client.post(gate.BASAL_URL, json=self.payload).json()

    def test_unavailable_then_ready(self):
        self.assertEqual(self.ask(), {"local": True})
        self.worker.url = "http://127.0.0.1:1234"
        result = {"answers": {"a": {"noul": 0.9}}}
        with patch.object(self.worker.client, "post", return_value=httpx.Response(
                200, json=result, request=httpx.Request("POST", self.worker.url))):
            self.assertEqual(self.ask(), result)
        self.local.assert_called_once()

    def test_failure_retries_same_request_once_and_bypasses_dead_host(self):
        for error in [httpx.ReadTimeout("timeout"), httpx.ConnectError("offline"), ValueError("JSON")]:
            self.worker.url = "http://127.0.0.1:1234"
            self.local.reset_mock()
            with patch.object(self.worker.client, "post", side_effect=error) as remote:
                self.assertEqual(self.ask(), {"local": True})
                self.assertIsNone(self.worker.url)
                self.assertEqual(self.ask(), {"local": True})
                remote.assert_called_once()
            self.assertEqual(self.local.call_count, 2)
            self.assertEqual(self.local.call_args.args[0].content, httpx.Request(
                "POST", gate.BASAL_URL, json=self.payload).content)

    def test_disabled_or_paused_never_connects(self):
        with patch("remote_compute.subprocess.Popen") as ssh:
            self.worker.configure(False)
            self.worker.configure(True, active=False)
            self.assertTrue(self.worker.enabled)
            self.assertEqual(self.ask(), {"local": True})
            ssh.assert_not_called()
