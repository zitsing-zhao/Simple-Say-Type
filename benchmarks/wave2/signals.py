#!/usr/bin/env python3
"""Wave 2 offline synthetic signal fixture generator and contract checker.

Standard library only (Python 3.9+). Produces deterministic synthetic audio
fixtures (never committed as binary blobs) and checks:
  - First-syllable onset energy (no leading clipping / uncompensated delay)
  - Speech-band gain & >8 kHz aliasing suppression (Goertzel DFT)
  - Exact stop/drain sample count & end-of-utterance tail preservation
  - TrailingQuiet parity with client/src/services/recorder/trailingQuiet.ts
  - Direct-mode IPC trace invariants (no PCM IPC, ACK on level, stop-before-finish)
  - Timing comparison with strict simulated vs real_hardware provenance guard
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys
import wave
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional, Sequence, Tuple

TARGET_RATE = 16_000
OUT_CHUNK = 480  # 30 ms at 16 kHz (matches native_capture.rs)

# Exact constants from client/src/services/recorder/trailingQuiet.ts
TQ_WINDOW_SAMPLES = 320  # 20 ms at 16 kHz
TQ_QUIET_SAMPLES = 3200  # 200 ms
TQ_QUIET_RATIO = 0.1
TQ_PEAK_DECAY = 0.998

VALID_PROVENANCES = ("simulated", "real_hardware")


# ---------------------------------------------------------------------------
# Signal utilities & synthetic generators
# ---------------------------------------------------------------------------


def float_to_i16(sample: float) -> int:
    s = max(-1.0, min(1.0, sample))
    if s < 0.0:
        v = int(s * 32768.0)
        return max(-32768, v)
    return min(32767, int(s * 32767.0))


def rms_i16(samples: Sequence[int]) -> float:
    if not samples:
        return 0.0
    total = 0.0
    for s in samples:
        v = s / 32768.0
        total += v * v
    return math.sqrt(total / len(samples))


def goertzel_rms(samples: Sequence[int], sample_rate: int, freq_hz: float) -> float:
    """Single-bin DFT amplitude expressed as sine RMS (amplitude / sqrt(2))."""
    n = len(samples)
    if n == 0:
        return 0.0
    k = freq_hz * n / sample_rate
    omega = 2.0 * math.pi * k / n
    coeff = 2.0 * math.cos(omega)
    s0 = 0.0
    s1 = 0.0
    s2 = 0.0
    for x in samples:
        s0 = (x / 32768.0) + coeff * s1 - s2
        s2 = s1
        s1 = s0
    power = s1 * s1 + s2 * s2 - coeff * s1 * s2
    mag = math.sqrt(max(0.0, power))
    # Peak amplitude of a pure sine is 2 * mag / n; RMS is peak / sqrt(2)
    return (2.0 * mag / n) / math.sqrt(2.0)


def gen_sine(rate: int, freq_hz: float, duration_sec: float, amp: float = 0.5) -> List[float]:
    n = int(round(rate * duration_sec))
    two_pi_f = 2.0 * math.pi * freq_hz / rate
    return [amp * math.sin(two_pi_f * i) for i in range(n)]


def gen_first_syllable_onset(
    rate: int, duration_sec: float = 0.5, amp: float = 0.5, lead_silence_ms: float = 0.0
) -> List[float]:
    """Speech-band harmonic burst starting immediately (or after lead_silence_ms)."""
    n = int(round(rate * duration_sec))
    lead = int(round(rate * lead_silence_ms / 1000.0))
    out: List[float] = []
    for i in range(n):
        if i < lead:
            out.append(0.0)
        else:
            t = (i - lead) / rate
            val = amp * (0.7 * math.sin(2.0 * math.pi * 500.0 * t) + 0.3 * math.sin(2.0 * math.pi * 1200.0 * t))
            out.append(val)
    return out


def gen_aliasing_probe(rate: int, duration_sec: float = 1.0, freq_hz: float = 12_000.0, amp: float = 0.5) -> List[float]:
    """Out-of-band tone (>8 kHz Nyquist of 16 kHz) to verify anti-aliasing filter."""
    if freq_hz >= rate / 2.0:
        raise ValueError(f"probe freq {freq_hz} Hz must be below input Nyquist {rate / 2.0} Hz")
    return gen_sine(rate, freq_hz, duration_sec, amp)


def gen_tail_drain_probe(
    rate: int, duration_sec: float = 1.37, tail_ms: float = 40.0, amp: float = 0.5
) -> List[float]:
    """Non-integer duration with silence then a final syllable burst in the last tail_ms."""
    n = int(round(rate * duration_sec))
    tail_frames = int(round(rate * tail_ms / 1000.0))
    burst_start = max(0, n - tail_frames)
    out: List[float] = []
    for i in range(n):
        if i < burst_start:
            out.append(0.0)
        else:
            t = (i - burst_start) / rate
            out.append(amp * math.sin(2.0 * math.pi * 800.0 * t))
    return out


def gen_trailing_quiet_probe(
    speech_ms: int = 300,
    quiet_ms: int = 240,
    speech_amp: float = 0.4,
    noise_amp: float = 0.0,
    rate: int = TARGET_RATE,
) -> List[int]:
    """16 kHz Int16 probe: speech burst followed by quiet_ms of noise_amp."""
    n_speech = int(round(rate * speech_ms / 1000.0))
    n_quiet = int(round(rate * quiet_ms / 1000.0))
    out: List[int] = []
    for i in range(n_speech):
        t = i / rate
        out.append(float_to_i16(speech_amp * math.sin(2.0 * math.pi * 600.0 * t)))
    for i in range(n_quiet):
        t = i / rate
        s = noise_amp * math.sin(2.0 * math.pi * 250.0 * t) if noise_amp > 0.0 else 0.0
        out.append(float_to_i16(s))
    return out


def gen_multichannel_downmix_probe(rate: int, channels: int, duration_sec: float = 0.2) -> List[float]:
    """Interleaved multi-channel probe where channel 0 carries 1 kHz and others are 0."""
    mono = gen_sine(rate, 1000.0, duration_sec, amp=0.8)
    interleaved: List[float] = []
    for s in mono:
        interleaved.append(s)
        for _ in range(channels - 1):
            interleaved.append(0.0)
    return interleaved


def write_wav_i16(path: Path, samples: Sequence[int], rate: int, channels: int = 1) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(channels)
        wf.setsampwidth(2)
        wf.setframerate(rate)
        wf.writeframes(struct.pack(f"<{len(samples)}h", *samples))


def generate_fixture_bundle(out_dir: Path) -> Dict[str, Any]:
    """Write deterministic synthetic WAV fixtures + manifest.json into out_dir."""
    out_dir.mkdir(parents=True, exist_ok=True)
    manifest: Dict[str, Any] = {
        "provenance": "simulated",
        "target_rate": TARGET_RATE,
        "out_chunk": OUT_CHUNK,
        "fixtures": [],
    }

    def add_mono(name: str, rate: int, floats: Sequence[float], kind: str, meta: Dict[str, Any]) -> None:
        pcm = [float_to_i16(s) for s in floats]
        rel = f"{name}.wav"
        write_wav_i16(out_dir / rel, pcm, rate, channels=1)
        manifest["fixtures"].append(
            {
                "file": rel,
                "kind": kind,
                "input_rate": rate,
                "channels": 1,
                "input_frames": len(pcm),
                "expected_output_samples": len(pcm) * TARGET_RATE // rate,
                **meta,
            }
        )

    for rate in (48_000, 44_100, 96_000, 24_000, 16_000, 8_000):
        add_mono(f"onset_{rate}hz", rate, gen_first_syllable_onset(rate, 0.5, 0.5), "first_syllable", {})
        add_mono(f"drain_{rate}hz", rate, gen_tail_drain_probe(rate, 1.37, 40.0, 0.5), "stop_drain", {"tail_ms": 40.0})
        add_mono(f"ref1k_{rate}hz", rate, gen_sine(rate, 1000.0, 1.0, 0.5), "passband_ref", {"freq_hz": 1000.0})
        if rate >= 32_000:
            add_mono(f"alias12k_{rate}hz", rate, gen_aliasing_probe(rate, 1.0, 12_000.0, 0.5), "aliasing", {"freq_hz": 12_000.0})

    # Stereo downmix fixture (48 kHz)
    stereo = [float_to_i16(s) for s in gen_multichannel_downmix_probe(48_000, 2, 0.25)]
    write_wav_i16(out_dir / "stereo_downmix_48000hz.wav", stereo, 48_000, channels=2)
    frames = len(stereo) // 2
    manifest["fixtures"].append(
        {
            "file": "stereo_downmix_48000hz.wav",
            "kind": "downmix",
            "input_rate": 48_000,
            "channels": 2,
            "input_frames": frames,
            "expected_output_samples": frames * TARGET_RATE // 48_000,
        }
    )

    # TrailingQuiet reference fixture (16 kHz)
    tq_pcm = gen_trailing_quiet_probe(speech_ms=300, quiet_ms=260, speech_amp=0.4, noise_amp=0.0)
    write_wav_i16(out_dir / "trailing_quiet_16000hz.wav", tq_pcm, TARGET_RATE, channels=1)
    tq_ref = TrailingQuietRef()
    expected_flags: List[bool] = []
    for idx in range(0, len(tq_pcm), OUT_CHUNK):
        tq_ref.push(tq_pcm[idx : idx + OUT_CHUNK])
        expected_flags.append(tq_ref.finished_speaking)
    manifest["fixtures"].append(
        {
            "file": "trailing_quiet_16000hz.wav",
            "kind": "trailing_quiet",
            "input_rate": TARGET_RATE,
            "channels": 1,
            "input_frames": len(tq_pcm),
            "expected_output_samples": len(tq_pcm),
            "expected_block_flags": expected_flags,
        }
    )

    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


# ---------------------------------------------------------------------------
# Reference TrailingQuiet (mirrors client/src/services/recorder/trailingQuiet.ts)
# ---------------------------------------------------------------------------


class TrailingQuietRef:
    """Exact Python mirror of TrailingQuiet in trailingQuiet.ts."""

    def __init__(self) -> None:
        self.peak = 0.0
        self.quiet = 0
        self._sum = 0.0
        self._count = 0

    def reset(self) -> None:
        self.peak = 0.0
        self.quiet = 0
        self._sum = 0.0
        self._count = 0

    def push(self, frame: Sequence[int]) -> None:
        for s in frame:
            self._sum += float(s) * float(s)
            self._count += 1
            if self._count < TQ_WINDOW_SAMPLES:
                continue
            rms = math.sqrt(self._sum / TQ_WINDOW_SAMPLES)
            self._sum = 0.0
            self._count = 0
            self.peak = max(self.peak * TQ_PEAK_DECAY, rms)
            if rms < self.peak * TQ_QUIET_RATIO:
                self.quiet += TQ_WINDOW_SAMPLES
            else:
                self.quiet = 0

    @property
    def finished_speaking(self) -> bool:
        return self.quiet >= TQ_QUIET_SAMPLES


# ---------------------------------------------------------------------------
# Signal & contract checkers
# ---------------------------------------------------------------------------


@dataclass
class CheckResult:
    ok: bool
    errors: List[str] = field(default_factory=list)
    metrics: Dict[str, Any] = field(default_factory=dict)


def check_first_syllable(
    pcm16: Sequence[int], window_ms: float = 10.0, min_rms: float = 0.10, sample_rate: int = TARGET_RATE
) -> CheckResult:
    win = max(1, int(round(sample_rate * window_ms / 1000.0)))
    head = pcm16[:win]
    head_rms = rms_i16(head)
    errors: List[str] = []
    if len(head) < win:
        errors.append(f"output shorter than {window_ms} ms window ({len(head)} < {win})")
    if head_rms < min_rms:
        errors.append(f"first {window_ms} ms RMS {head_rms:.4f} < {min_rms:.4f} (possible leading clip or uncompensated delay)")
    return CheckResult(ok=not errors, errors=errors, metrics={"head_rms": round(head_rms, 6), "window_samples": win})


def check_aliasing_and_gain(
    pcm16_passband: Sequence[int],
    pcm16_stopband: Sequence[int],
    expected_passband_rms: float = 0.5 / math.sqrt(2.0),
    max_gain_error_db: float = 0.5,
    min_stopband_atten_db: float = 35.0,
    trim_samples: int = 1600,
) -> CheckResult:
    pb = pcm16_passband[trim_samples : max(trim_samples, len(pcm16_passband) - trim_samples)]
    sb = pcm16_stopband[trim_samples : max(trim_samples, len(pcm16_stopband) - trim_samples)]
    pb_rms = goertzel_rms(pb, TARGET_RATE, 1000.0)
    sb_rms = rms_i16(sb)
    gain_db = 20.0 * math.log10(max(pb_rms, 1e-9) / max(expected_passband_rms, 1e-9))
    atten_db = -20.0 * math.log10(max(sb_rms, 1e-9) / max(expected_passband_rms, 1e-9))
    errors: List[str] = []
    if abs(gain_db) > max_gain_error_db:
        errors.append(f"passband gain error {gain_db:+.2f} dB exceeds +/-{max_gain_error_db:.2f} dB")
    if atten_db < min_stopband_atten_db:
        errors.append(f"stopband attenuation {atten_db:.2f} dB < {min_stopband_atten_db:.2f} dB (aliasing foldback)")
    return CheckResult(
        ok=not errors,
        errors=errors,
        metrics={
            "passband_rms": round(pb_rms, 6),
            "stopband_rms": round(sb_rms, 6),
            "gain_error_db": round(gain_db, 3),
            "stopband_atten_db": round(atten_db, 2),
        },
    )


def check_stop_drain(
    input_frames: int,
    input_rate: int,
    output_samples: int,
    tail_pcm16: Sequence[int],
    tail_ms: float = 40.0,
    min_tail_rms: float = 0.10,
) -> CheckResult:
    expected = input_frames * TARGET_RATE // input_rate
    tail_n = max(1, int(round(TARGET_RATE * tail_ms / 1000.0)))
    tail_slice = tail_pcm16[-tail_n:] if len(tail_pcm16) >= tail_n else tail_pcm16
    tail_rms = rms_i16(tail_slice)
    errors: List[str] = []
    if output_samples != expected:
        errors.append(f"output_samples {output_samples} != expected {expected} (input_frames={input_frames}, rate={input_rate})")
    if tail_rms < min_tail_rms:
        errors.append(f"final {tail_ms} ms tail RMS {tail_rms:.4f} < {min_tail_rms:.4f} (resampler tail truncated)")
    return CheckResult(
        ok=not errors,
        errors=errors,
        metrics={"expected_output_samples": expected, "actual_output_samples": output_samples, "tail_rms": round(tail_rms, 6)},
    )


def check_trailing_quiet_parity(
    pcm16: Sequence[int], reported_flags: Sequence[bool], block_size: int = OUT_CHUNK
) -> CheckResult:
    ref = TrailingQuietRef()
    expected: List[bool] = []
    for idx in range(0, len(pcm16), block_size):
        ref.push(pcm16[idx : idx + block_size])
        expected.append(ref.finished_speaking)
    errors: List[str] = []
    if len(reported_flags) != len(expected):
        errors.append(f"flag count {len(reported_flags)} != expected {len(expected)} blocks")
    else:
        for i, (got, exp) in enumerate(zip(reported_flags, expected)):
            if bool(got) != exp:
                errors.append(f"block {i}: finishedSpeaking={got}, expected={exp}")
                break
    return CheckResult(ok=not errors, errors=errors, metrics={"blocks": len(expected)})


def check_direct_ipc_trace(trace: Dict[str, Any], max_ack_gap_ms: float = 19_000.0) -> CheckResult:
    """Validate a direct-mode session trace JSON.

    Expected trace schema:
      {
        "provenance": "simulated" | "real_hardware",
        "streamSessionId": 1,
        "events": [
          {"t_ms": 0, "kind": "local_stream_open", "sessionId": 1},
          {"t_ms": 5, "kind": "native_capture_start", "streamSessionId": 1},
          {"t_ms": 35, "kind": "channel", "payload": {"type": "level", "samples": 480, "rms": 0.12, "finishedSpeaking": false}},
          {"t_ms": 36, "kind": "native_capture_ack", "sessionId": 1},
          {"t_ms": 500, "kind": "native_capture_stop_start"},
          {"t_ms": 510, "kind": "channel", "payload": {"type": "end"}},
          {"t_ms": 512, "kind": "native_capture_stop_done", "outputSamples": 8000},
          {"t_ms": 515, "kind": "local_stream_finish"}
        ]
      }
    """
    errors: List[str] = []
    prov = trace.get("provenance")
    if prov not in VALID_PROVENANCES:
        errors.append(f"missing or invalid provenance {prov!r}; expected one of {VALID_PROVENANCES}")

    events = trace.get("events")
    if not isinstance(events, list) or not events:
        return CheckResult(ok=False, errors=errors + ["events must be a non-empty list"])

    open_idx: Optional[int] = None
    start_idx: Optional[int] = None
    stop_done_idx: Optional[int] = None
    finish_idx: Optional[int] = None
    end_seen = False
    pcm_channel_frames = 0
    feed_ipc_calls = 0
    level_events = 0
    level_samples_sum = 0
    stop_output_samples: Optional[int] = None
    first_level_ms: Optional[float] = None
    last_ack_ms: Optional[float] = None
    ack_count = 0
    max_observed_ack_gap_ms = 0.0

    for idx, ev in enumerate(events):
        kind = ev.get("kind")
        t_ms = float(ev.get("t_ms", 0.0))

        if kind == "local_stream_open" and open_idx is None:
            open_idx = idx
        elif kind == "native_capture_start":
            if start_idx is None:
                start_idx = idx
            if ev.get("streamSessionId") is None:
                errors.append(f"event {idx}: native_capture_start missing streamSessionId in direct mode")
        elif kind == "local_stream_feed":
            feed_ipc_calls += 1
        elif kind == "channel":
            payload = ev.get("payload")
            if ev.get("binary") is True or isinstance(payload, (bytes, bytearray)) or (
                isinstance(payload, dict) and payload.get("type") == "pcm"
            ):
                pcm_channel_frames += 1
            elif isinstance(payload, dict):
                ptype = payload.get("type")
                if ptype == "level":
                    level_events += 1
                    samples = payload.get("samples")
                    rms = payload.get("rms")
                    fs = payload.get("finishedSpeaking")
                    if not isinstance(samples, int) or samples <= 0:
                        errors.append(f"event {idx}: invalid level.samples={samples!r}")
                    else:
                        level_samples_sum += samples
                    if not isinstance(rms, (int, float)) or not (0.0 <= float(rms) <= 1.0):
                        errors.append(f"event {idx}: invalid level.rms={rms!r} (must be 0..1)")
                    if not isinstance(fs, bool):
                        errors.append(f"event {idx}: level.finishedSpeaking must be bool, got {fs!r}")
                    if first_level_ms is None:
                        first_level_ms = t_ms
                    ref_t = last_ack_ms if last_ack_ms is not None else first_level_ms
                    gap = t_ms - ref_t
                    if gap > max_observed_ack_gap_ms:
                        max_observed_ack_gap_ms = gap
                elif ptype == "end":
                    end_seen = True
                elif ptype not in ("error", "warning", "lost"):
                    errors.append(f"event {idx}: unexpected channel payload type {ptype!r}")
        elif kind == "native_capture_ack":
            ack_count += 1
            last_ack_ms = t_ms
        elif kind == "native_capture_stop_done":
            stop_done_idx = idx
            if isinstance(ev.get("outputSamples"), int):
                stop_output_samples = ev["outputSamples"]
        elif kind == "local_stream_finish":
            if finish_idx is None:
                finish_idx = idx

    if pcm_channel_frames > 0:
        errors.append(f"direct mode leaked {pcm_channel_frames} PCM frame(s) over Channel IPC")
    if feed_ipc_calls > 0:
        errors.append(f"direct mode invoked local_stream_feed IPC {feed_ipc_calls} time(s)")
    if open_idx is None or start_idx is None:
        errors.append("trace missing local_stream_open or native_capture_start")
    elif open_idx > start_idx:
        errors.append("local_stream_open must complete before native_capture_start in direct mode")
    if finish_idx is not None:
        if stop_done_idx is None:
            errors.append("local_stream_finish called without native_capture_stop_done")
        elif stop_done_idx > finish_idx:
            errors.append("native_capture_stop must resolve before local_stream_finish")
    if stop_done_idx is not None and not end_seen:
        errors.append("native_capture_stop_done without channel {type:'end'}")
    if stop_output_samples is not None and level_samples_sum != stop_output_samples:
        errors.append(
            f"authoritative outputSamples ({stop_output_samples}) != sum of level.samples ({level_samples_sum})"
        )
    if level_events > 0 and ack_count == 0:
        errors.append("no native_capture_ack sent on level events (CaptureWatch would trigger PageGone at 20s)")
    if max_observed_ack_gap_ms >= max_ack_gap_ms:
        errors.append(f"ACK gap {max_observed_ack_gap_ms:.0f} ms >= {max_ack_gap_ms:.0f} ms (risks PageGone)")

    return CheckResult(
        ok=not errors,
        errors=errors,
        metrics={
            "provenance": prov,
            "level_events": level_events,
            "level_samples_sum": level_samples_sum,
            "stop_output_samples": stop_output_samples,
            "ack_count": ack_count,
            "max_ack_gap_ms": round(max_observed_ack_gap_ms, 1),
            "pcm_channel_frames": pcm_channel_frames,
            "feed_ipc_calls": feed_ipc_calls,
        },
    )


# ---------------------------------------------------------------------------
# Comparable timings helper (Wave 1 vs Wave 2)
# ---------------------------------------------------------------------------


def percentile(values: Sequence[float], q: float) -> float:
    """Linear interpolation at (n - 1) * q, matching benchmarks/wave1/perf."""
    if not values:
        raise ValueError("empty series")
    xs = sorted(float(v) for v in values)
    if len(xs) == 1:
        return xs[0]
    pos = (len(xs) - 1) * q
    lo = int(math.floor(pos))
    hi = min(len(xs) - 1, lo + 1)
    frac = pos - lo
    return xs[lo] * (1.0 - frac) + xs[hi] * frac


def compare_timings(
    baseline: Dict[str, Any], candidate: Dict[str, Any], metrics: Sequence[str] = ("firstPcm", "firstCaption", "stopToFinal")
) -> CheckResult:
    """Compare p50/p95 between two run summaries, enforcing matching provenance."""
    errors: List[str] = []
    b_prov = baseline.get("provenance")
    c_prov = candidate.get("provenance")
    if b_prov not in VALID_PROVENANCES or c_prov not in VALID_PROVENANCES:
        errors.append(f"invalid provenance: baseline={b_prov!r}, candidate={c_prov!r}")
    elif b_prov != c_prov:
        errors.append(f"refusing to compare mismatched provenance: baseline={b_prov!r} vs candidate={c_prov!r}")
    if errors:
        return CheckResult(ok=False, errors=errors)

    summary: Dict[str, Any] = {"provenance": b_prov, "metrics": {}}
    for m in metrics:
        b_vals = baseline.get("samples", {}).get(m, [])
        c_vals = candidate.get("samples", {}).get(m, [])
        if not b_vals or not c_vals:
            continue
        b_p50, b_p95 = percentile(b_vals, 0.50), percentile(b_vals, 0.95)
        c_p50, c_p95 = percentile(c_vals, 0.50), percentile(c_vals, 0.95)
        summary["metrics"][m] = {
            "n_baseline": len(b_vals),
            "n_candidate": len(c_vals),
            "baseline_p50_ms": round(b_p50, 1),
            "candidate_p50_ms": round(c_p50, 1),
            "delta_p50_ms": round(c_p50 - b_p50, 1),
            "baseline_p95_ms": round(b_p95, 1),
            "candidate_p95_ms": round(c_p95, 1),
            "delta_p95_ms": round(c_p95 - b_p95, 1),
        }
    return CheckResult(ok=True, metrics=summary)


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _run_self_check() -> int:
    onset = [float_to_i16(s) for s in gen_first_syllable_onset(TARGET_RATE, 0.5, 0.5)]
    r1 = check_first_syllable(onset)
    pb = [float_to_i16(s) for s in gen_sine(TARGET_RATE, 1000.0, 1.0, 0.5)]
    sb = [0] * TARGET_RATE
    r2 = check_aliasing_and_gain(pb, sb)
    drain_sig = [float_to_i16(s) for s in gen_tail_drain_probe(TARGET_RATE, 1.37, 40.0, 0.5)]
    r3 = check_stop_drain(len(drain_sig), TARGET_RATE, len(drain_sig), drain_sig)
    tq_pcm = gen_trailing_quiet_probe(300, 260, 0.4, 0.0)
    ref = TrailingQuietRef()
    flags: List[bool] = []
    for i in range(0, len(tq_pcm), OUT_CHUNK):
        ref.push(tq_pcm[i : i + OUT_CHUNK])
        flags.append(ref.finished_speaking)
    r4 = check_trailing_quiet_parity(tq_pcm, flags)
    trace = {
        "provenance": "simulated",
        "streamSessionId": 1,
        "events": [
            {"t_ms": 0, "kind": "local_stream_open", "sessionId": 1},
            {"t_ms": 2, "kind": "native_capture_start", "streamSessionId": 1},
            {"t_ms": 32, "kind": "channel", "payload": {"type": "level", "samples": 480, "rms": 0.25, "finishedSpeaking": False}},
            {"t_ms": 33, "kind": "native_capture_ack", "sessionId": 1},
            {"t_ms": 62, "kind": "channel", "payload": {"type": "level", "samples": 480, "rms": 0.01, "finishedSpeaking": False}},
            {"t_ms": 80, "kind": "channel", "payload": {"type": "end"}},
            {"t_ms": 82, "kind": "native_capture_stop_done", "outputSamples": 960},
            {"t_ms": 85, "kind": "local_stream_finish"},
        ],
    }
    r5 = check_direct_ipc_trace(trace)
    all_ok = all(r.ok for r in (r1, r2, r3, r4, r5))
    report = {
        "provenance": "simulated",
        "ok": all_ok,
        "checks": {
            "first_syllable": r1.metrics,
            "aliasing_and_gain": r2.metrics,
            "stop_drain": r3.metrics,
            "trailing_quiet_parity": r4.metrics,
            "direct_ipc_trace": r5.metrics,
        },
    }
    print(json.dumps(report, indent=2))
    return 0 if all_ok else 1


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Wave 2 offline synthetic fixture generator & checker")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_gen = sub.add_parser("generate", help="Generate synthetic WAV fixtures and manifest.json")
    p_gen.add_argument("--out", required=True, help="Output directory (e.g. %%TEMP%%\\sst-wave2-fixtures)")

    p_trace = sub.add_parser("check-trace", help="Validate a direct-mode IPC trace JSON file")
    p_trace.add_argument("trace_file", help="Path to trace JSON")

    p_cmp = sub.add_parser("compare-timings", help="Compare p50/p95 timings with provenance guard")
    p_cmp.add_argument("baseline_json", help="Baseline timings JSON")
    p_cmp.add_argument("candidate_json", help="Candidate timings JSON")

    sub.add_parser("self-check", help="Run built-in synthetic self-check")

    args = parser.parse_args(argv)
    if args.cmd == "self-check":
        return _run_self_check()
    if args.cmd == "generate":
        manifest = generate_fixture_bundle(Path(args.out))
        print(json.dumps({"ok": True, "out": os.path.abspath(args.out), "fixture_count": len(manifest["fixtures"])}))
        return 0
    if args.cmd == "check-trace":
        data = json.loads(Path(args.trace_file).read_text(encoding="utf-8"))
        res = check_direct_ipc_trace(data)
        print(json.dumps({"ok": res.ok, "errors": res.errors, "metrics": res.metrics}, indent=2))
        return 0 if res.ok else 1
    if args.cmd == "compare-timings":
        b = json.loads(Path(args.baseline_json).read_text(encoding="utf-8"))
        c = json.loads(Path(args.candidate_json).read_text(encoding="utf-8"))
        res = compare_timings(b, c)
        print(json.dumps({"ok": res.ok, "errors": res.errors, "metrics": res.metrics}, indent=2))
        return 0 if res.ok else 1
    return 2


if __name__ == "__main__":
    sys.exit(main())
