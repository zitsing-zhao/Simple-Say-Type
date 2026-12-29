# Wave 3 CPU SenseVoice Baseline (`093a267`)

Reproducible CPU-only SenseVoice Small Q8_0 baseline for Simple Say Type Windows (`0.4.0-alpha.3` Wave 3), built from pinned commit `093a267` (`0.4.0-alpha.2.1`) without modifying app runtime code or `benchmarks/asr/*`.

Results and measured tables: [RESULTS.md](RESULTS.md) and [summary.json](summary.json).

## What is included

- [`build_runner.py`](build_runner.py): Extracts pinned runner and app ASR sources from any Git commit (default `093a267`) into an isolated directory outside the repo, wraps `EngineDecoder` in a behavior-preserving `CountingDecoder` inside the isolated runner's `main.rs` (zero app edits) to measure decoded audio volume and `StreamStats`, builds `--locked --offline --release`, verifies Cargo depfile provenance, and hashes `sensevoice-runner.exe` + all matching engine DLLs.
- [`suite.py`](suite.py): Deterministically constructs a bounded 40-clip (564.4 s) suite outside the repo from existing local `%TEMP%/sst-asr-bench` assets (no downloads, no held-out clips):
  - Short (`short-abrupt`, n=6), normal abrupt (`normal-abrupt`, n=6), and matched normal paused-stop (`normal-paused`, n=6, +1200 ms trailing floor noise)
  - Synthetic technical clips (`tech-en`, n=8; `tech-mixed`, n=8 — matching Wave 1 continuity)
  - Explicitly labeled **synthetic compositions** of existing clips for 30–60 s paused/continuous (`n=2+2`) and 90–120 s paused/continuous (`n=1+1`)
- [`run_baseline.py`](run_baseline.py): Runs `offline`, real-time `live` (200 ms frames), and 3 fresh `memory` processes in fresh isolated temp profiles with CPU idle preflight (`< 12%`), competing build/runner process checks, and sustained other-CPU contamination guards (`mean < 12%`, `p95 < 18%`, `< 3` consecutive 1 s samples `>= 20%`, `max < 35%`).
- [`score_baseline.py`](score_baseline.py): Scores a single run or performs a **paired baseline-vs-candidate comparison** on identical inputs (reusing `tokens` and `dist` from `benchmarks/asr/score.py`), reporting sample counts, CPU ms/audio s, first-caption & finish p50/p95, caption frequency & instability, exact finals & accuracy, memory, and decoded audio volume.
- [`test_baseline.py`](test_baseline.py): Fast stdlib unit tests for scoring and paired comparison.

## Reproduce & Paired Comparison

Keep models, binaries, audio, and raw outputs outside the repository (e.g. under `%TEMP%`). Run timed benchmarks on an idle PC with no competing builds or tests.

```powershell
# 1. Build isolated release runner for baseline 093a267 (or any candidate commit)
python -I benchmarks/wave3/baseline/build_runner.py --rev 093a267 --out-dir "$env:TEMP\sst-wave3-builds\093a267"

# 2. Prepare deterministic 40-clip baseline suite from local sst-asr-bench assets
python -I benchmarks/wave3/baseline/suite.py --assets "$env:TEMP\sst-asr-bench" --out-dir "$env:TEMP\sst-wave3-baseline\suite"

# 3. Run timed offline + live + 3x memory baseline
python -I benchmarks/wave3/baseline/run_baseline.py `
    --assets "$env:TEMP\sst-asr-bench" `
    --suite-dir "$env:TEMP\sst-wave3-baseline\suite" `
    --runner-dir "$env:TEMP\sst-wave3-builds\093a267" `
    --out-dir "$env:TEMP\sst-wave3-baseline\run-093a267"

# 4. Score single run
uv run --offline --link-mode=copy --with numpy,whisper-normalizer,cn2an,zhconv python -I `
    benchmarks/wave3/baseline/score_baseline.py `
    --suite-meta "$env:TEMP\sst-wave3-baseline\suite\suite_meta.json" `
    --run-dir "$env:TEMP\sst-wave3-baseline\run-093a267" `
    --json-out benchmarks/wave3/baseline/summary.json `
    --md-out benchmarks/wave3/baseline/RESULTS.md

# 5. Paired comparison against a candidate run on the exact same suite
uv run --offline --link-mode=copy --with numpy,whisper-normalizer,cn2an,zhconv python -I `
    benchmarks/wave3/baseline/score_baseline.py `
    --suite-meta "$env:TEMP\sst-wave3-baseline\suite\suite_meta.json" `
    --run-dir "$env:TEMP\sst-wave3-baseline\run-093a267" `
    --candidate-dir "$env:TEMP\sst-wave3-baseline\run-candidate"

# 6. Unit tests
python -I -m unittest discover -s benchmarks/wave3/baseline -p "test_*.py" -v
```

## Paired Candidate Runs (`SAYIT_STREAM_WORK_STATS=1` & `SAYIT_ASR_THREADS=2/3/4`)

Note on inference counting: the stock `sensevoice-runner`'s `decodes` field actually reports `stats.ticks` (worker loop iterations including VAD-only ticks and cache hits), not real model inference calls. Both:
1. Our `build_runner.py` `CountingDecoder` wrapper (`decode_calls`, `decoded_audio_sec`, `finalize_calls`, `finalized_audio_sec`, `audio_amplification_x`), and
2. Opt-in `SAYIT_STREAM_WORK_STATS=1` stderr lines (`[stream-work] input_samples=... decoded_samples=... decodes=... cache_hits=... cuts=... consolidations=...`, e.g. commits `c390666` instrumentation-only on `093a267` vs `c849499` preview candidate)

measure true inference work. Passing `--stream-work-stats` to `run_baseline.py` sets `SAYIT_STREAM_WORK_STATS=1`, captures stderr to a temp file, parses `[stream-work]` lines into `stream_work_stats.jsonl`, and `score_baseline.py` automatically computes `decoded_samples / input_samples` overall and separately for pause-rich (`long_paused`) vs continuous (`long_continuous`) speech.

```powershell
# 1. Build matched isolated runners (e.g. c390666 baseline instrumentation vs c849499 preview candidate)
python -I benchmarks/wave3/baseline/build_runner.py --rev c390666 --out-dir "$env:TEMP\sst-wave3-builds\c390666"
python -I benchmarks/wave3/baseline/build_runner.py --rev c849499 --out-dir "$env:TEMP\sst-wave3-builds\c849499"

# 2. Run paired live trials on the exact same fixed suite across SAYIT_ASR_THREADS = 2, 3, 4
foreach ($t in 2, 3, 4) {
    python -I benchmarks/wave3/baseline/run_baseline.py `
        --assets "$env:TEMP\sst-asr-bench" `
        --suite-dir "$env:TEMP\sst-wave3-baseline\suite" `
        --runner-dir "$env:TEMP\sst-wave3-builds\c390666" `
        --out-dir "$env:TEMP\sst-wave3-baseline\paired-c390666-t$t" `
        --modes live --threads $t --stream-work-stats

    python -I benchmarks/wave3/baseline/run_baseline.py `
        --assets "$env:TEMP\sst-asr-bench" `
        --suite-dir "$env:TEMP\sst-wave3-baseline\suite" `
        --runner-dir "$env:TEMP\sst-wave3-builds\c849499" `
        --out-dir "$env:TEMP\sst-wave3-baseline\paired-c849499-t$t" `
        --modes live --threads $t --stream-work-stats

    uv run --offline --link-mode=copy --with numpy,whisper-normalizer,cn2an,zhconv python -I `
        benchmarks/wave3/baseline/score_baseline.py `
        --suite-meta "$env:TEMP\sst-wave3-baseline\suite\suite_meta.json" `
        --run-dir "$env:TEMP\sst-wave3-baseline\paired-c390666-t$t" `
        --candidate-dir "$env:TEMP\sst-wave3-baseline\paired-c849499-t$t" `
        --json-out "$env:TEMP\sst-wave3-baseline\paired-diff-t$t.json"
}
```

## Limits

- Runner feeds 200 ms frames with immediate `request_finish` (tail silence is baked into clips). It excludes Windows native WASAPI 30 ms direct-capture overhead, first-packet discontinuity handling, Tauri IPC / WebView2, hotkey/overlay paint, AI polish, and paste insertion.
- All 30–120 s long-speech clips are synthetic compositions of shorter clips (`synthetic_composition: true`); real continuous human dictation has different prosody and breath cadence.
- CPU-only (`SAYIT_ASR_THREADS=4`), SenseVoice Small Q8_0 only; no GPU or alternative models.
