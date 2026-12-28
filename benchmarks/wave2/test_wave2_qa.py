"""Stdlib-only unit tests for Wave 2 synthetic signal fixtures & QA checkers."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import signals  # noqa: E402


class TestWave2SignalsAndCheckers(unittest.TestCase):
    def test_first_syllable_passes_clean_and_flags_leading_clip(self) -> None:
        clean = [signals.float_to_i16(s) for s in signals.gen_first_syllable_onset(16_000, 0.5, 0.5)]
        self.assertTrue(signals.check_first_syllable(clean).ok)

        clipped = [signals.float_to_i16(s) for s in signals.gen_first_syllable_onset(16_000, 0.5, 0.5, lead_silence_ms=25.0)]
        res = signals.check_first_syllable(clipped)
        self.assertFalse(res.ok)
        self.assertTrue(any("leading clip" in e for e in res.errors))

    def test_aliasing_and_gain_detects_foldback(self) -> None:
        pb = [signals.float_to_i16(s) for s in signals.gen_sine(16_000, 1000.0, 1.0, 0.5)]
        clean_sb = [0] * 16_000
        self.assertTrue(signals.check_aliasing_and_gain(pb, clean_sb).ok)

        # Simulate naive decimation foldback: 12 kHz folded to 4 kHz at amp 0.2
        aliased_sb = [signals.float_to_i16(s) for s in signals.gen_sine(16_000, 4000.0, 1.0, 0.2)]
        res = signals.check_aliasing_and_gain(pb, aliased_sb)
        self.assertFalse(res.ok)
        self.assertTrue(any("aliasing" in e for e in res.errors))

    def test_stop_drain_checks_exact_sample_count_and_tail_energy(self) -> None:
        # 48 kHz * 1.37 s = 65760 input frames -> exact 21920 output samples at 16 kHz
        in_frames = int(round(48_000 * 1.37))
        tail_sig = [signals.float_to_i16(s) for s in signals.gen_tail_drain_probe(16_000, 1.37, 40.0, 0.5)]
        self.assertTrue(signals.check_stop_drain(in_frames, 48_000, len(tail_sig), tail_sig).ok)

        # Missing resampler tail (truncated by 160 samples)
        res_short = signals.check_stop_drain(in_frames, 48_000, len(tail_sig) - 160, tail_sig[:-160])
        self.assertFalse(res_short.ok)

        # Silent tail (burst lost)
        silent_tail = [0] * len(tail_sig)
        res_silent = signals.check_stop_drain(in_frames, 48_000, len(silent_tail), silent_tail)
        self.assertFalse(res_silent.ok)

    def test_trailing_quiet_parity_across_480_sample_blocks(self) -> None:
        # 300 ms speech + 180 ms silence -> still False (< 200 ms)
        short_q = signals.gen_trailing_quiet_probe(speech_ms=300, quiet_ms=180, speech_amp=0.4, noise_amp=0.0)
        ref1 = signals.TrailingQuietRef()
        ref1.push(short_q)
        self.assertFalse(ref1.finished_speaking)

        # 300 ms speech + 220 ms silence -> True (>= 200 ms)
        long_q = signals.gen_trailing_quiet_probe(speech_ms=300, quiet_ms=220, speech_amp=0.4, noise_amp=0.0)
        ref2 = signals.TrailingQuietRef()
        flags = []
        for i in range(0, len(long_q), signals.OUT_CHUNK):
            ref2.push(long_q[i : i + signals.OUT_CHUNK])
            flags.append(ref2.finished_speaking)
        self.assertTrue(flags[-1])
        self.assertTrue(signals.check_trailing_quiet_parity(long_q, flags).ok)

        # Flipping one block flag fails parity check
        bad_flags = list(flags)
        bad_flags[-1] = False
        self.assertFalse(signals.check_trailing_quiet_parity(long_q, bad_flags).ok)

        # Constant noise floor -> never finishedSpeaking (safe direction)
        noisy = signals.gen_trailing_quiet_probe(speech_ms=300, quiet_ms=300, speech_amp=0.2, noise_amp=0.15)
        ref3 = signals.TrailingQuietRef()
        ref3.push(noisy)
        self.assertFalse(ref3.finished_speaking)

    def test_direct_ipc_trace_contract_and_failure_modes(self) -> None:
        base_events = [
            {"t_ms": 0, "kind": "local_stream_open", "sessionId": 42},
            {"t_ms": 4, "kind": "native_capture_start", "streamSessionId": 42},
            {"t_ms": 34, "kind": "channel", "payload": {"type": "level", "samples": 480, "rms": 0.2, "finishedSpeaking": False}},
            {"t_ms": 35, "kind": "native_capture_ack", "sessionId": 42},
            {"t_ms": 64, "kind": "channel", "payload": {"type": "level", "samples": 480, "rms": 0.02, "finishedSpeaking": False}},
            {"t_ms": 90, "kind": "channel", "payload": {"type": "end"}},
            {"t_ms": 92, "kind": "native_capture_stop_done", "outputSamples": 960},
            {"t_ms": 95, "kind": "local_stream_finish"},
        ]
        good = {"provenance": "simulated", "streamSessionId": 42, "events": base_events}
        self.assertTrue(signals.check_direct_ipc_trace(good).ok)

        # 1. Leaked PCM frame over Channel
        leaked_pcm = {
            "provenance": "simulated",
            "events": base_events[:3] + [{"t_ms": 36, "kind": "channel", "binary": True}] + base_events[3:],
        }
        self.assertFalse(signals.check_direct_ipc_trace(leaked_pcm).ok)

        # 2. Unexpected local_stream_feed IPC
        leaked_feed = {
            "provenance": "simulated",
            "events": base_events[:4] + [{"t_ms": 40, "kind": "local_stream_feed"}] + base_events[4:],
        }
        self.assertFalse(signals.check_direct_ipc_trace(leaked_feed).ok)

        # 3. Missing ACK on level
        no_ack = {
            "provenance": "simulated",
            "events": [e for e in base_events if e["kind"] != "native_capture_ack"],
        }
        self.assertFalse(signals.check_direct_ipc_trace(no_ack).ok)

        # 4. local_stream_finish called before native_capture_stop_done
        bad_order = {
            "provenance": "simulated",
            "events": base_events[:-2] + [base_events[-1], base_events[-2]],
        }
        self.assertFalse(signals.check_direct_ipc_trace(bad_order).ok)

        # 5. Mismatched authoritative outputSamples
        bad_count = {
            "provenance": "simulated",
            "events": base_events[:-2] + [{"t_ms": 92, "kind": "native_capture_stop_done", "outputSamples": 480}, base_events[-1]],
        }
        self.assertFalse(signals.check_direct_ipc_trace(bad_count).ok)

    def test_compare_timings_enforces_provenance_separation(self) -> None:
        sim = {"provenance": "simulated", "samples": {"firstPcm": [20, 25, 30]}}
        hw = {"provenance": "real_hardware", "samples": {"firstPcm": [80, 95, 110]}}
        mismatch = signals.compare_timings(sim, hw)
        self.assertFalse(mismatch.ok)
        self.assertTrue(any("mismatched provenance" in e for e in mismatch.errors))

        hw2 = {"provenance": "real_hardware", "samples": {"firstPcm": [45, 50, 60]}}
        matched = signals.compare_timings(hw, hw2, metrics=("firstPcm",))
        self.assertTrue(matched.ok)
        self.assertEqual(matched.metrics["metrics"]["firstPcm"]["delta_p50_ms"], -45.0)

    def test_generate_fixture_bundle_offline(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            manifest = signals.generate_fixture_bundle(Path(td))
            self.assertEqual(manifest["provenance"], "simulated")
            self.assertTrue((Path(td) / "manifest.json").exists())
            parsed = json.loads((Path(td) / "manifest.json").read_text(encoding="utf-8"))
            self.assertGreaterEqual(len(parsed["fixtures"]), 18)
            for item in parsed["fixtures"]:
                self.assertTrue((Path(td) / item["file"]).exists())


if __name__ == "__main__":
    unittest.main()
