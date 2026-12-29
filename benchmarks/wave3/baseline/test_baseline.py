"""Deterministic unit tests for Wave 3 baseline scoring and paired comparison."""
from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import score_baseline as sb  # noqa: E402
import run_baseline as rb  # noqa: E402


class Wave3BaselineScoringTests(unittest.TestCase):
    def test_p50_p95_edge_and_normal(self) -> None:
        self.assertEqual(sb.p50_p95([]), {"n": 0, "p50": None, "p95": None, "max": None})
        self.assertEqual(sb.p50_p95([123.4]), {"n": 1, "p50": 123.4, "p95": 123.4, "max": 123.4})
        res = sb.p50_p95([100.0, 200.0, 300.0, 400.0, 500.0])
        self.assertEqual(res["n"], 5)
        self.assertEqual(res["p50"], 300.0)
        self.assertEqual(res["max"], 500.0)
        self.assertGreaterEqual(res["p95"], 480.0)

    def test_caption_instability_monotonic_vs_rewrite(self) -> None:
        mono = sb.caption_instability([[500.0, "Hello"], [900.0, "Hello world"], [1300.0, "Hello world."]], "Hello world.")
        self.assertEqual(mono["count"], 3)
        self.assertEqual(mono["transitions"], 2)
        self.assertEqual(mono["non_monotonic_transitions"], 0)
        self.assertEqual(mono["retracted_chars"], 0)
        self.assertFalse(mono["final_diff_from_last_partial"])

        rew = sb.caption_instability([[500.0, "Hello wor"], [900.0, "Hello world"], [1300.0, "Hello work"]], "Hello world.")
        self.assertEqual(rew["non_monotonic_transitions"], 1)
        self.assertEqual(rew["retracted_chars"], 2)  # "ld" retracted for "k"
        self.assertTrue(rew["final_diff_from_last_partial"])

    def test_score_and_paired_compare(self) -> None:
        suite_meta = {
            "suite_version": "test-v1",
            "total_clips": 2,
            "total_audio_sec": 10.0,
            "items": [
                {
                    "id": "tech-en/0", "bucket": "tech-en", "lang": "en", "stop_kind": "abrupt",
                    "synthetic_composition": False, "source_ids": ["tech-en/0"], "talk": False,
                    "ref": "Use the WebSocket API.", "phrases": "WebSocket|API",
                    "sec": 5.0, "onset_ms": 200.0, "offset_ms": 4800.0, "wav_sha256": "aaa",
                },
                {
                    "id": "long-mid-paused/zh-0", "bucket": "long-30-60s-paused", "lang": "zh", "stop_kind": "paused",
                    "synthetic_composition": True, "source_ids": ["read-zh/1"], "talk": False,
                    "ref": "测试中文识别。", "phrases": "",
                    "sec": 5.0, "onset_ms": 300.0, "offset_ms": 3800.0, "wav_sha256": "bbb",
                },
            ],
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base_dir = root / "base"
            cand_dir = root / "cand"
            base_dir.mkdir()
            cand_dir.mkdir()

            meta_common = {
                "suite_wav_bundle_sha256": "bundle1",
                "build_manifest": {"commit": "093a267"},
                "trials": [],
            }
            (base_dir / "run_meta.json").write_text(json.dumps(meta_common), "utf-8")
            (cand_dir / "run_meta.json").write_text(json.dumps({**meta_common, "build_manifest": {"commit": "cand123"}}), "utf-8")

            base_live = [
                {
                    "id": "tech-en/0", "sec": 5.0, "text": "Use the Web sock API.", "final_ms": 200.0, "cpu_ms": 4000.0,
                    "decoded_audio_sec": 12.0, "finalized_audio_sec": 5.0, "decode_calls": 4, "finalize_calls": 1,
                    "preview_cuts": 0, "consolidations": 0, "vad_ms": 20,
                    "partials": [[700.0, "Use the"], [1200.0, "Use the Web sock API."]],
                    "ws_mb": 280.0, "private_mb": 440.0, "peak_ws_mb": 300.0,
                },
                {
                    "id": "long-mid-paused/zh-0", "sec": 5.0, "text": "测试中文识别。", "final_ms": 10.0, "cpu_ms": 3000.0,
                    "decoded_audio_sec": 10.0, "finalized_audio_sec": 5.0, "decode_calls": 3, "finalize_calls": 1,
                    "preview_cuts": 0, "consolidations": 1, "vad_ms": 15,
                    "partials": [[800.0, "测试中文"], [1400.0, "测试中文识别。"]],
                    "ws_mb": 285.0, "private_mb": 445.0, "peak_ws_mb": 305.0,
                },
            ]
            cand_live = [
                {**base_live[0], "text": "Use the WebSocket API.", "final_ms": 180.0, "cpu_ms": 3200.0, "decoded_audio_sec": 9.0},
                {**base_live[1], "cpu_ms": 2600.0, "decoded_audio_sec": 8.0},
            ]
            (base_dir / "live.jsonl").write_text("\n".join(json.dumps(r) for r in base_live) + "\n", "utf-8")
            (cand_dir / "live.jsonl").write_text("\n".join(json.dumps(r) for r in cand_live) + "\n", "utf-8")

            s = sb.score_run(suite_meta, base_dir)
            self.assertEqual(s["overall"]["live"]["n"], 2)
            self.assertEqual(s["overall"]["live"]["decoded_audio_volume"]["decode_audio_amplification_x"], 2.2)
            self.assertEqual(s["technical_terms"]["live"]["exact_case_word"], 1)  # API only

            cmp = sb.paired_compare(suite_meta, base_dir, cand_dir)
            pm = cmp["paired"]["modes"]["live"]
            self.assertTrue(cmp["paired"]["same_suite_wav_bundle"])
            self.assertEqual(pm["exact_final_matches"], 1)
            self.assertEqual(pm["better_worse_same"], [1, 0, 1])
            self.assertLess(pm["error_delta_pct"], 0.0)
            self.assertLess(pm["cpu_ms_per_audio_sec_delta"], 0.0)
            self.assertLess(pm["decode_audio_amplification_delta_x"], 0.0)

    def test_stream_work_stats_parsing_and_paused_vs_continuous_paired(self) -> None:
        stderr_sample = (
            "some unrelated log\n"
            "[stream-work] input_samples=640000 decoded_samples=5760000 decodes=42 cache_hits=8 cuts=3 consolidations=4\n"
            "[stream-work] input_samples=640000 decoded_samples=7680000 decodes=55 cache_hits=2 cuts=1 consolidations=0\n"
        )
        parsed = rb.parse_stream_work_stderr(stderr_sample)
        self.assertEqual(len(parsed), 2)
        self.assertEqual(parsed[0]["input_samples"], 640000)
        self.assertEqual(parsed[0]["decoded_samples"], 5760000)
        self.assertEqual(parsed[0]["decodes"], 42)
        self.assertEqual(parsed[0]["cache_hits"], 8)
        self.assertEqual(parsed[1]["cuts"], 1)

        suite_meta = {
            "suite_version": "test-sw-v1",
            "total_clips": 2,
            "total_audio_sec": 80.0,
            "items": [
                {
                    "id": "long-mid-paused/zh-0", "bucket": "long-30-60s-paused", "lang": "zh", "stop_kind": "paused",
                    "synthetic_composition": True, "source_ids": ["read-zh/1"], "talk": False,
                    "ref": "测试暂停长语音。", "phrases": "", "sec": 40.0, "onset_ms": 300.0, "offset_ms": 38800.0, "wav_sha256": "p1",
                },
                {
                    "id": "long-mid-cont/zh-0", "bucket": "long-30-60s-continuous", "lang": "zh", "stop_kind": "abrupt",
                    "synthetic_composition": True, "source_ids": ["read-zh/2"], "talk": False,
                    "ref": "测试连续长语音。", "phrases": "", "sec": 40.0, "onset_ms": 300.0, "offset_ms": 39850.0, "wav_sha256": "c1",
                },
            ],
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base_dir, cand_dir = root / "c390666-t4", root / "c849499-t4"
            base_dir.mkdir()
            cand_dir.mkdir()
            (base_dir / "run_meta.json").write_text(json.dumps({"threads": 4, "suite_wav_bundle_sha256": "b1", "build_manifest": {"commit": "c390666"}}), "utf-8")
            (cand_dir / "run_meta.json").write_text(json.dumps({"threads": 4, "suite_wav_bundle_sha256": "b1", "build_manifest": {"commit": "c849499"}}), "utf-8")
            live_rows = [
                {"id": "long-mid-paused/zh-0", "sec": 40.0, "text": "测试暂停长语音。", "final_ms": 5.0, "cpu_ms": 60000.0, "partials": [[800.0, "测试暂停长语音。"]], "ws_mb": 260.0, "private_mb": 250.0, "peak_ws_mb": 280.0},
                {"id": "long-mid-cont/zh-0", "sec": 40.0, "text": "测试连续长语音。", "final_ms": 400.0, "cpu_ms": 80000.0, "partials": [[900.0, "测试连续长语音。"]], "ws_mb": 260.0, "private_mb": 250.0, "peak_ws_mb": 280.0},
            ]
            cand_rows = [
                {**live_rows[0], "cpu_ms": 48000.0},
                {**live_rows[1], "cpu_ms": 64000.0},
            ]
            (base_dir / "live.jsonl").write_text("\n".join(json.dumps(r) for r in live_rows) + "\n", "utf-8")
            (cand_dir / "live.jsonl").write_text("\n".join(json.dumps(r) for r in cand_rows) + "\n", "utf-8")
            (base_dir / "stream_work_stats.jsonl").write_text(
                json.dumps({"id": "long-mid-paused/zh-0", **parsed[0]}) + "\n"
                + json.dumps({"id": "long-mid-cont/zh-0", **parsed[1]}) + "\n",
                "utf-8",
            )
            (cand_dir / "stream_work_stats.jsonl").write_text(
                json.dumps({"id": "long-mid-paused/zh-0", "input_samples": 640000, "decoded_samples": 4480000, "decodes": 30, "cache_hits": 10, "cuts": 5, "consolidations": 4}) + "\n"
                + json.dumps({"id": "long-mid-cont/zh-0", "input_samples": 640000, "decoded_samples": 5760000, "decodes": 40, "cache_hits": 4, "cuts": 3, "consolidations": 0}) + "\n",
                "utf-8",
            )

            cmp = sb.paired_compare(suite_meta, base_dir, cand_dir)
            pm = cmp["paired"]["modes"]["live"]
            self.assertEqual(cmp["paired"]["baseline_threads"], 4)
            self.assertEqual(pm["decoded_to_input_ratio_baseline"], 10.5)
            self.assertEqual(pm["decoded_to_input_ratio_candidate"], 8.0)
            self.assertEqual(pm["decoded_to_input_ratio_delta"], -2.5)
            self.assertEqual(pm["by_speech_pattern"]["long_paused"]["decoded_to_input_ratio_baseline"], 9.0)
            self.assertEqual(pm["by_speech_pattern"]["long_paused"]["decoded_to_input_ratio_candidate"], 7.0)
            self.assertEqual(pm["by_speech_pattern"]["long_continuous"]["decoded_to_input_ratio_baseline"], 12.0)
            self.assertEqual(pm["by_speech_pattern"]["long_continuous"]["decoded_to_input_ratio_candidate"], 9.0)


if __name__ == "__main__":
    unittest.main()
