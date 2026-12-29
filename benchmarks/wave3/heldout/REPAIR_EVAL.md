# Wave 3 Independent Held-Out Evaluation: Conditional Latin Repair (`718c0f4` / Probe `5ce692f`)

**Verdict: UNFIT FOR DEFAULT ROLLOUT — KEEP EXPERIMENTAL (no full combined live reruns).**

Evaluated on the frozen, disjoint 44-clip private held-out suite (`tuning_overlap_count = 0`, verified against [`freeze_manifest.json`](freeze_manifest.json)) using a disposable `git archive` checkout of probe `5ce692f` (freezing `718c0f4` repair rules on `093a267` app sources, CPU-only, `SAYIT_ASR_THREADS=4`, `language=auto`). All numbers below are **aggregate only**; no private prompts, transcripts, or target terms appear in this report or [`repair_eval_summary.json`](repair_eval_summary.json).

## 1. Pre-Run Verification & Contention Checks

- **Frozen files verified**: `git diff 718c0f4..5ce692f` empty for `repair.py`, `latin_repair.rs`, `cases.tsv`, `score.py`, `README.md`, `summary.json`, `test_repair.py`.
- **Model-free tests**: Python `test_*.py` **6/6 OK**, standalone `ledger.rs` **3/3 OK**, `cargo test --release --locked --offline` **9/9 OK**.
- **Probe invariants (`score_probe.py`)**: Exited `0` on `pair`, `fail`, `gated-1/control-1`, and `gated-2/control-2` (Python/Rust parity verified on every chunk, `early_preview_cuts=false` on `093a267`).
- **Chunk integrity**: `input == Raw` on **44/44** `pair` chunks and **24/24** live `gated` passes; `repeat == No` on **44/44** `pair` chunks and **24/24** live `gated` passes (zero mismatched raw input, zero repaired-as-first, zero silent repeats).
- **Fixed contention gates** (unloosened; 1 busy `control-1 #1` attempt with `max=44.2%` was discarded and retried cleanly):
  - `pair-all44` (`39.3 s`): preflight `2.7%`, mean/p95/max other CPU `3.6% / 7.2% / 7.7%` (`0` ≥20%)
  - `fail-all44` (`21.2 s`): preflight `3.3%`, mean/p95/max other CPU `4.2% / 6.4% / 7.8%` (`0` ≥20%)
  - ABBA `control-1 #2` / `gated-1 #1` / `gated-2 #1` / `control-2 #1` (`84.8–85.7 s` each): mean other `4.2–7.4%`, p95 `8.6–16.3%`, max `12.0–22.0%`, `max_consec_ge_20 <= 1`.

## 2. Unconditional `pair` & `--fail-second` Fallback on All 44 Held-Out Clips

| Bucket | n | Ref tokens | First Err % | Repaired Err % | Delta (95% CI) | Better / Worse / Same | Clips Changed | Terms First → Repaired (sq / w-ci / exact) |
|---|--:|--:|--:|--:|---|---|--:|---|
| `heldout-read-en` | 12 | 272 | 1.84% | 1.84% | 0.00% `[0.0, 0.0]` | 0 / 0 / 12 | 0 | — |
| `heldout-read-zh` | 12 | 461 | 4.99% | 4.99% | 0.00% `[0.0, 0.0]` | 0 / 0 / 12 | 0 | — |
| `heldout-code-en` | 6 | 73 | 17.81% | 17.81% | 0.00% `[0.0, 0.0]` | 0 / 0 / 6 | 0 | 11/18→11/18 / 8→8 / 7→7 |
| `heldout-code-mixed` | 6 | 122 | 8.20% | 8.20% | 0.00% `[0.0, 0.0]` | 0 / 0 / 6 | 1 | 10/14→10/14 / 9→9 / 8→8 |
| `heldout-numdatecurr-en` | 4 | 45 | 15.56% | 15.56% | 0.00% `[0.0, 0.0]` | 0 / 0 / 4 | 0 | — |
| `heldout-numdatecurr-zh` | 4 | 126 | 0.00% | 0.00% | 0.00% `[0.0, 0.0]` | 0 / 0 / 4 | 0 | — |
| **All 44 clips** | **44** | **1,099** | **5.28%** | **5.28%** | **0.00% `[0.0, 0.0]`** | **0 / 0 / 44** | **1** | **21/32→21/32 / 17→17 / 15→15** |

- **Suspect chunks**: `8/44` (`heldout-read-en`: 1, `heldout-code-en`: 3, `heldout-code-mixed`: 4). Only `1/44` clip changed text, with `0` token-error change and `0` tech-term change.
- **Surface integrity (44 clips)**: Non-Latin frame preserved **44/44**, terminal punctuation **44/44 → 44/44**, English initial cap **22/22 → 22/22**, Arabic digits **14/14 → 14/14**, currency **5/6 → 5/6**, dates **5/6 → 5/6**. Zero English or Chinese regressions.
- **`--fail-second` fallback**: **44/44** chunks failed, **44/44** clips left bit-for-bit identical to first pass.
- **Actual second-pass timing (44 chunks)**: `first_ms` p50/p95/max = **410.6 / 603.7 / 667.5 ms**; `second_ms` p50/p95/max = **402.3 / 619.0 / 686.3 ms**; ratio `second / first` p50 = **1.00×**, p95 = **1.20×**, max = **1.30×** (`3/44` chunks exceeded the `1.2×` estimate).

## 3. Balanced ABBA Live Latency on 12 Held-Out Code Clips (`0/0` Control vs Preset `400/400` Gated)

Pre-registered admission budget before observing scores: **`--after-key-ms 400 --in-pause-ms 400`** (estimate, not hard cap) vs **`--after-key-ms 0 --in-pause-ms 0`** control, run in balanced **ABBA** order (`control-1`, `gated-1`, `gated-2`, `control-2`; `n = 24` paired clip observations across the 12 code clips).

| Metric (`n = 24` paired observations) | Control (`0/0`) | Gated (`400/400`) | Paired Delta (`gated - control`) |
|---|---:|---:|---:|
| `final_ms` p50 / p95 / max | 333.6 / 548.4 / 579.0 ms | 384.1 / 606.1 / 791.0 ms | +40.5 / +286.3 / +384.2 ms |
| Second-pass starts / skips | 0 / 24 | **0 / 24** (`14 NoTime`, `10 NoSuspects`) | 0 starts |
| Overruns (`key_to_end > 400 ms`) / underestimates | 0 / 0 | 0 / 0 | — |
| Text / error / tech-term changes | baseline | **0 changed / 0 better / 0 worse** (terms `42/64` sq, `34/64` w-ci, `30/64` exact) | 0 |

## 4. Conclusion & Limitations

- **Why unfit for rollout**:
  1. **Zero generalization gain on unseen held-out speech**: Even with unbounded budget (`pair`), `718c0f4` achieved **0.00% error reduction (0/0/44)** and **0/32 tech-term gains** while paying `~1.0×` extra decode time (`402 ms` p50) whenever invoked.
  2. **Zero admission under realistic 400 ms CPU budget**: On abrupt-stop code clips, the first pass itself consumes `~309–444 ms`, leaving insufficient room under `400 ms` from stop (`14/14` suspect passes skipped as `NoTime`; `0/24` started). The `+40.5 ms` p50 latency difference on `0` starts reflects normal run-to-run host variance (`gated` passes saw `7.2–7.4%` mean other CPU vs `4.2–6.0%` on `control`).
- **Safety confirmed**: Zero regressions, 100% `--fail-second` fallback, 44/44 surface-frame preservation, zero repeats.
- **Recommendation**: Keep `718c0f4` experimental; skip full combined live reruns. Do not tune thresholds on this frozen held-out set.
