import threading
import unittest
from concurrent.futures import ThreadPoolExecutor

import numpy as np

import diar_server


class DiarizerThreadTest(unittest.TestCase):
    def test_model_runs_on_one_thread_whatever_thread_calls(self):
        # ThreadingHTTPServer gives every request a fresh thread. torch/CUDA keeps per-thread state
        # (cuBLAS/cuDNN handles, workspaces) that it never frees, so the model must not run on those threads:
        # ~7 MB leaked per request, tens of GB of commit after a few hours.
        d = diar_server.Diarizer.__new__(diar_server.Diarizer)
        d.worker = ThreadPoolExecutor(max_workers=1)
        self.addCleanup(d.worker.shutdown)
        ran_on = set()

        def fake(seg, remember):
            ran_on.add(threading.get_ident())
            return [[0.0, len(seg) / diar_server.SR, 0]]

        d._diarize = fake
        results = []
        callers = [threading.Thread(target=lambda: results.append(d.diarize(np.zeros(1600, np.float32))))
                   for _ in range(20)]
        for t in callers:
            t.start()
        for t in callers:
            t.join()

        self.assertEqual(len(results), 20)
        self.assertEqual(results[0], [[0.0, 0.1, 0]])
        self.assertEqual(len(ran_on), 1)
        self.assertNotIn(threading.get_ident(), ran_on)


if __name__ == "__main__":
    unittest.main()
