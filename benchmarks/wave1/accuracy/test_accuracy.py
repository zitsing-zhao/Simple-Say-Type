"""Focused offline tests for Wave 1 SenseVoice recognition accuracy evaluation."""
from __future__ import annotations

import importlib.util
import json
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import evaluate as ev  # noqa: E402


def _has_full_scoring_deps() -> bool:
    return all(
        importlib.util.find_spec(m) is not None
        for m in ("numpy", "whisper_normalizer", "cn2an", "zhconv")
    )


class TestWave1AccuracyFixtures(unittest.TestCase):
    """Stdlib-only tests verifying `benchmarks/asr/score.py` reuse, regression fixtures, and fallback guards."""

    def test_loads_repair_primitives_from_original_score_py(self) -> None:
        prims = ev.load_repair_primitives()
        self.assertIn("repair", prims)
        self.assertIn("dist", prims)
        self.assertIn("UNIT", prims)
        self.assertEqual(prims["dist"](["a", "b"], ["a", "c"]), 1)
        self.assertEqual(
            prims["repair"]("The Web assemblymbly module.", "the web assembly module"),
            "The Web assembly module.",
        )

    def test_all_regression_fixtures_match_expected_outputs(self) -> None:
        res = ev.evaluate_fixtures()
        self.assertGreaterEqual(res["total"], 18)
        self.assertEqual(
            res["failed"],
            0,
            msg=f"Fixture mismatches:\n{json.dumps(res['mismatches'], ensure_ascii=False, indent=2)}",
        )
        for required_cat in (
            "mixed_zh_en",
            "tech_terms",
            "english_only_regressions",
            "punctuation_numbers_dates_currency",
            "fallback_quality",
        ):
            self.assertGreater(res["by_category"].get(required_cat, 0), 0, required_cat)

    def test_mixed_chinese_english_preserves_chinese_and_punctuation(self) -> None:
        repair = ev.load_repair_primitives()["repair"]
        formatted = "所以我的我的 parentsent，我的妈妈是chemistry老师，嗯我的爸爸是history老师。"
        plain = "所以我的我的 parents 我的妈妈是 chemistry 老师 and我的爸爸是 history 老师"
        out = repair(formatted, plain, 0.0)
        self.assertEqual(out, "所以我的我的 parents，我的妈妈是chemistry老师，嗯我的爸爸是history老师。")
        # Verify Chinese hesitation/punctuation ("，嗯") was NOT overwritten by Pass 2's "and"
        self.assertIn("，嗯我的爸爸", out)
        self.assertTrue(out.endswith("。"))

    def test_tech_term_matching_tiers_distinguish_squashed_from_code_ready(self) -> None:
        # "Web socket" counts as squashed hit in score.py, but fails word_ci and exact_case_word
        m_split = ev.match_term_tiers("WebSocket", "Use the Web socket Endpoint.")
        self.assertEqual(m_split, {"squashed": True, "word_ci": False, "exact_case_word": False})

        # "Typescript" passes squashed and word_ci, but fails exact_case_word ("TypeScript")
        m_case = ev.match_term_tiers("TypeScript", "Run the Typescript compiler.")
        self.assertEqual(m_case, {"squashed": True, "word_ci": True, "exact_case_word": False})

        # "TypeScript" passes all three tiers
        m_exact = ev.match_term_tiers("TypeScript", "Run the TypeScript compiler.")
        self.assertEqual(m_exact, {"squashed": True, "word_ci": True, "exact_case_word": True})

    def test_fallback_quality_empty_aborted_and_cjk_drift_preserve_pass1(self) -> None:
        repair = ev.load_repair_primitives()["repair"]
        p1 = "Use the JSON payload on 2026-12-28 for $19.99."
        for bad_pass2 in ("", "   ", "よし。", "语音输入法"):
            self.assertEqual(repair(p1, bad_pass2, 0.0), p1)
            self.assertEqual(repair(p1, bad_pass2, 0.5), p1)
            self.assertEqual(ev.guarded_repair(p1, bad_pass2), p1)

    def test_fallback_quality_exposes_close0_truncation_hazard_and_guards_it(self) -> None:
        repair = ev.load_repair_primitives()["repair"]
        p1 = "Open the pull request and rebase it onto main before running tests."
        # Documented hazard in score.py:repair(close=0.0): single Latin noise token wipes whole English sentence
        self.assertEqual(repair(p1, "uh", 0.0), "Uh.")
        # Both close=0.5 and guarded_repair preserve Pass 1 intact
        self.assertEqual(repair(p1, "uh", 0.5), p1)
        self.assertEqual(ev.guarded_repair(p1, "uh"), p1)

    def test_acronym_and_internal_punctuation_guards(self) -> None:
        repair = ev.load_repair_primitives()["repair"]
        # Acronym protection: keep JSON, still allow truncated AP -> API
        self.assertEqual(
            ev.guarded_repair("把AP的返回值改成JSON格式。", "把 a p i 的返回值改成 j s n 格式"),
            "把API的返回值改成JSON格式。",
        )
        # Internal comma preservation across multi-word Latin repair
        p1 = "Check TypeSscript, Ru, and Docker."
        p2 = "check typescript rust and docker"
        self.assertEqual(repair(p1, p2, 0.0), "Check Typescript rust, and Docker.")
        self.assertEqual(ev.guarded_repair(p1, p2), "Check Typescript, Rust, and Docker.")


@unittest.skipUnless(
    _has_full_scoring_deps() and ev.detect_default_work_dir() is not None,
    "Requires cached normalizer packages and existing local %TEMP%/sst-asr-bench outputs",
)
class TestExistingLocalBenchmarkCorpus(unittest.TestCase):
    """Verify exact reproducibility against `benchmarks/asr/RESULTS.md` on existing local outputs."""

    def test_reproduces_results_md_headline_numbers(self) -> None:
        work_dir = ev.detect_default_work_dir()
        assert work_dir is not None
        report = ev.evaluate_work_dir(work_dir)

        ov = report["overall"]
        self.assertEqual(ov["clips"], 136)
        self.assertEqual(ov["clips_with_latin_in_itn_on"], 93)
        self.assertEqual(ov["variants"]["repair_0"]["better_worse_same_vs_itn_on"], [19, 6, 111])

        ps = report["per_set"]
        self.assertAlmostEqual(ps["talk-mixed"]["variants"]["itn_on"]["error_pct"], 11.4, places=1)
        self.assertAlmostEqual(ps["talk-mixed"]["variants"]["itn_off"]["error_pct"], 9.3, places=1)
        self.assertAlmostEqual(ps["talk-mixed"]["variants"]["repair_0"]["error_pct"], 9.3, places=1)
        self.assertAlmostEqual(ps["tech-mixed"]["variants"]["itn_on"]["error_pct"], 9.3, places=1)
        self.assertAlmostEqual(ps["tech-mixed"]["variants"]["repair_0"]["error_pct"], 7.5, places=1)
        self.assertAlmostEqual(ps["read-en"]["variants"]["itn_on"]["error_pct"], 9.6, places=1)
        self.assertAlmostEqual(ps["read-en"]["variants"]["repair_0"]["error_pct"], 9.8, places=1)
        self.assertAlmostEqual(ps["read-zh"]["variants"]["itn_on"]["error_pct"], 5.4, places=1)
        self.assertAlmostEqual(ps["read-zh"]["variants"]["repair_0"]["error_pct"], 5.4, places=1)

        tt = report["technical_terms"]
        self.assertEqual(tt["total_terms"], 36)
        self.assertEqual(tt["variants"]["itn_on"]["all"]["squashed"], 19)
        self.assertEqual(tt["variants"]["repair_0"]["all"]["squashed"], 25)
        self.assertEqual(tt["variants"]["repair_05"]["all"]["squashed"], 24)
        self.assertGreaterEqual(tt["variants"]["guarded_candidate"]["all"]["squashed"], 26)

        sf = report["surface_formatting"]
        self.assertEqual(sf["variants"]["itn_on"]["clips_with_terminal_punctuation"], 136)
        self.assertEqual(sf["variants"]["itn_off"]["clips_with_terminal_punctuation"], 0)
        self.assertEqual(sf["variants"]["repair_0"]["clips_with_terminal_punctuation"], 136)


if __name__ == "__main__":
    unittest.main()
