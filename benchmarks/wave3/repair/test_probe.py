"""The checks in score_probe.py on made-up probe output. Stdlib only; does not build or run the probe."""
import copy
import importlib.util
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("latin_repair_score_probe", HERE / "score_probe.py")
sp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sp)

FIRST = "这个opport不错。"
OK = {"first": FIRST, "second": "这个 opportunity 不错", "repaired": "这个opportunity不错。", "suspects": [["opport", "Embedded"]], "input": "Raw", "repeat": "No"}
FAILED = {"first": FIRST, "error": "x", "repaired": FIRST, "suspects": [["opport", "Embedded"]], "input": "Raw", "repeat": "No"}
SKIPPED = {"first": FIRST, "text": FIRST, "outcome": "NoTime", "second_ms": None, "input": "Raw", "repeat": "No"}


class Checks(unittest.TestCase):
    def pair(self, chunk, second, **change):
        return sp.check_pair({"a": {"second": second, "chunks": [{**copy.deepcopy(chunk), **change}]}})

    def test_pair(self):
        self.assertEqual(self.pair(OK, "x"), [])
        self.assertEqual(self.pair(FAILED, None), [])
        self.assertTrue(self.pair(OK, "x", repaired=FIRST))
        self.assertTrue(self.pair(FAILED, None, repaired=OK["repaired"]))
        self.assertTrue(self.pair(FAILED, "x"))
        self.assertTrue(self.pair(OK, "x", suspects=[]))
        self.assertEqual(self.pair(OK, "x", repeat="Possible"), [])
        self.assertTrue(self.pair(OK, "x", repeat="Certain"))
        self.assertTrue(self.pair(OK, "x", input="AlreadyFinal"))

    def test_gated(self):
        run = lambda **c: sp.check_gated({"a": {"passes": [{**SKIPPED, **c}]}})
        self.assertEqual(run(), [])
        self.assertEqual(run(outcome="Repaired", text=OK["repaired"], second_ms=1.0), [])
        self.assertEqual(run(outcome="Failed", second_ms=1.0), [])
        self.assertTrue(run(text=OK["repaired"]))
        self.assertTrue(run(outcome="Failed", second_ms=1.0, text=OK["repaired"]))
        self.assertTrue(run(second_ms=1.0))
        self.assertEqual(run(input="AlreadyFinal", repeat="Certain"), [])  # reported apart, not an error of the probe
        self.assertTrue(run(input="Unknown"))


if __name__ == "__main__":
    unittest.main()
