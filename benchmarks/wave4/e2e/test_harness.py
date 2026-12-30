"""Offline. No app, real profile, target, hooks, keys, mic or network."""
import csv
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from isolated import App, Unsafe, refuse_other_apps, verify
from live import check_result, check_speech
from mock_ai import Reply
from mock_speech import TEXT
from run import Clip, Trial, compare, fail, measurements, plan, report


class Harness(unittest.TestCase):
    def setUp(self):
        self.trial = Trial("latency", "classic", "raw", Clip("a", Path("unused"), 2), 1)

    def test_isolation_and_silent_fallback(self):
        with tempfile.TemporaryDirectory() as d:
            exe = Path(d) / "simple-say-type.exe"
            exe.write_bytes(b"com.simplesaytype.app com.simplesaytype.e2e")
            with self.assertRaises(Unsafe):
                verify(exe)
        with patch("isolated.apps", return_value=[type("Process", (), {"pid": 42})]):
            with self.assertRaises(Unsafe):
                refuse_other_apps(43)
        app = App.__new__(App)
        app.mode = "native"
        for response in (["classic", "0"], ["native", "0"]):
            app.request = lambda _: response
            with self.assertRaises(Unsafe):
                app.confirm()

    def test_schedule(self):
        trials = list(plan("all", [self.trial.clip]*40))
        self.assertEqual(len(trials), 225)
        self.assertEqual([t.mode for t in trials[:4]], ["classic", "native", "native", "classic"])
        native_only = [t for t in trials if t.case in ("edit", "edit-keys", "selection-moved")]
        self.assertEqual([t.mode for t in native_only], ["native"]*3)
        trials = [t for t in trials if t not in native_only]
        for i in range(0, len(trials), 2):
            a, b = trials[i:i+2]
            self.assertNotEqual(a.mode, b.mode)
            self.assertEqual((a.case, a.clip, a.style), (b.case, b.clip, b.style))

    def test_qpc_and_reliability(self):
        events = [dict(event=e, qpc=q) for q, e in enumerate(
            ("mic_open", "first_packet", "first_caption", "mic_closed", "final_ready", "insertion_sent"), 10)]
        row = dict(self.trial.row(), changes=1, decoy_changes=0, menus=0,
                   **measurements(events, 8, 12, 16, 2000))
        self.assertEqual((row["key_open_ms"], row["key_caption_ms"], row["stop_arrival_ms"]), (1, 2, 2))
        check_result(row, "abc", Reply("latency"))
        self.assertTrue(row["ok"])
        row.update(changes=2, closes=0)
        check_result(row, "abcabc", Reply("latency"))
        self.assertIn("mic_balance", row["failure"])
        self.assertIn("duplicate", row["failure"])

    def test_exact_parity_and_failed_rows_survive_summary(self):
        a, b = self.trial.row(), self.trial.row()
        compare((a, "Mixed中文"), (b, "Mixed中文 "))
        self.assertFalse(a["exact"] or b["ok"])
        rows = [dict(self.trial.row(), key_open_ms=n) for n in range(1, 11)]
        rows.append(dict(self.trial.row(), key_open_ms=999))
        fail(rows[-1], "timeout")
        with tempfile.TemporaryDirectory() as d:
            report(Path(d), rows)
            with open(Path(d)/"summary.csv", newline="") as f:
                metric = next(csv.DictReader(f))
            self.assertEqual([metric[k] for k in ("total", "failed", "median", "p90", "max")],
                             ["11", "1", "5.5", "9", "10"])
            with open(Path(d)/"runs.csv", newline="") as f:
                self.assertEqual(list(csv.DictReader(f))[-1]["failure"], "timeout")

    @patch("mock_ai.time.sleep")
    def test_loopback_responses(self, sleep):
        req = {"messages": [{"content": "<asr_text>\nMixed 中文 &amp; Latin\n</asr_text>"}]}
        status, response = Reply("latency").answer(req)
        self.assertEqual(status, 200)
        sleep.assert_called_once_with(.25)
        self.assertEqual(response["choices"][0]["message"]["content"], "Mixed 中文 & Latin")
        self.assertEqual(Reply("ai-error").answer(req)[0], 503)
        self.assertEqual(Reply("ai-slow").answer(req)[0], 200)
        sleep.assert_called_with(4)
        never = Reply("ai-never")
        never.done.set()
        self.assertIsNone(never.answer(req))


class Cloud(unittest.TestCase):
    def test_cloud_runs_are_native_only(self):
        trials = list(plan("cloud", [Clip("a", Path("unused"), 2)]))
        self.assertEqual(len(trials), 15)
        self.assertEqual({t.mode for t in trials}, {"native"})

    def test_only_the_expected_recognizer_passes(self):
        def failure(case, style, text, calls):
            row = Trial(case, "native", style, Clip("a", Path("unused"), 2), 1).row()
            row["mock_calls"] = calls
            speech = SimpleNamespace(connections=1, audio=64000, finished=1,
                                     options={"disfluency_removal_enabled": style != "raw"})
            check_speech(row, text, speech, 2)
            return row["failure"]
        self.assertEqual(failure("qwen", "light", TEXT, 0), "")
        self.assertEqual(failure("qwen", "light", TEXT, 1), "polish_requests")
        self.assertEqual(failure("qwen", "smart", TEXT, 1), "")
        self.assertEqual(failure("qwen-silent", "light", "local", 1), "")
        self.assertEqual(failure("qwen-silent", "light", TEXT, 0), "wrong_recognizer|polish_requests")


if __name__ == "__main__":
    unittest.main()
