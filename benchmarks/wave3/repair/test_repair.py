"""python -I -m unittest discover -s benchmarks/wave3/repair -p "test_*.py"   (stdlib only, no benchmark data)"""
import importlib.util
import re
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("latin_repair_score", HERE / "score.py")
score = importlib.util.module_from_spec(spec)
spec.loader.exec_module(score)
R = score.R
CASES = [l.split("\t") for l in (HERE / "cases.tsv").read_text("utf-8").splitlines() if not l.startswith("#")]


class Repair(unittest.TestCase):
    def test_shared_cases(self):
        self.assertGreater(len(CASES), 35)
        for name, first, second, want, words in CASES:
            with self.subTest(name):
                self.assertEqual(",".join(s.word for s in R.suspects(first)), words)
                self.assertEqual(R.repair(first, second), want)

    def test_only_suspect_words_ever_change(self):
        pairs = [(c[1], c[2]) for c in CASES]
        edited = 0
        for first, second in pairs + [(a, d) for a, _ in pairs for _, d in pairs] + score.damaged(pairs, 3000):
            got = R.repair(first, second)
            self.assertEqual(score.frame(got), score.frame(first), (first, second))
            old, new = R.tokenize(first), R.tokenize(got)
            self.assertEqual(len(old), len(new))
            allowed = {s.start for s in R.suspects(first)}
            changed = {a.start for a, b in zip(old, new) if a.text != b.text}
            self.assertLessEqual(changed, allowed, (first, second))
            edited += bool(changed)
        self.assertGreater(edited, 100)  # or the checks above would mean nothing

    def test_very_long_text_is_left_alone(self):
        first = "这个opport不错。" * 100
        self.assertEqual(R.suspects(first), [])
        self.assertEqual(R.repair(first, "这个 opportunity 不错" * 100), first)

    def test_rust_has_the_same_word_lists(self):
        rust = (HERE / "latin_repair.rs").read_text("utf-8")
        listed = lambda name: set(re.search(rf'const {name}: &str = "(.*?)";', rust, re.S)[1].replace("\\\n", "").split())
        self.assertEqual(listed("ONSETS"), R.ONSETS)
        self.assertEqual(listed("VALUES"), R.VALUES)
        self.assertEqual(tuple(re.findall(r'"(\w+)"', re.search(r"const ENDINGS.*?;\s*11\] = \[(.*?)\];", rust, re.S)[1])), R.ENDINGS)


if __name__ == "__main__":
    unittest.main()
