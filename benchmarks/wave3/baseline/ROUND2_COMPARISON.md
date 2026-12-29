# Wave 3 Round 2 Paired Streaming Comparison: `d3f3378` vs `093a267`

Controlled CPU-only SenseVoice Small Q8_0 comparison on the frozen 40-clip Wave 3 baseline suite (`564.41 s`, `4afb1f70a17ce8a2264aba9bef8ccecbdec4a070caa3ba8da453e66eab2d3923`), using identical 200 ms frames, identical `SAYIT_ASR_THREADS=4`, and **bit-for-bit identical pinned engine DLLs** (`2bdd40870a50dd5fdda4de6271f999e6c97e5c5321fed5c980190c5cc87758ec`).

Machine-readable paired data: [`round2_paired.json`](round2_paired.json).

## 1. Provenance, Wrapper Verification, and Contention Gates

- **Baseline**: `093a267854fa82eee4d261a2fadb3f76f50c83e2` (`run-093a267-v2`, runner SHA-256 `a18c156fb1b0342b9514fd11210b71c5ced6061b4acc98739c5cde8c98877d9d`).
- **Candidate**: `d3f3378dbee209311abcd21e4719cc462403c748` (includes `c390666`, `c849499`, `4701b9e`, and `d3f3378`; runner SHA-256 `775eb70eb0b1a8ee4b143edc28bdc522de71607025daf658f5c234e50d9a3209`).
- **Wrapper verification**: `build_runner.py` conditionally forwards `fn early_preview_cuts(&self) -> bool { self.inner.early_preview_cuts() }` inside `CountingDecoder` (`has_early_preview_cuts=true`, `forwards_early_preview_cuts=true`). No `cfg(test)`-only env switches used. Confirmed active in live counters: `preview_cuts` rose from **17 → 48** (`long_continuous`: **7 → 30**; `long_paused`: **10 → 16**).
- **Fixed contention gates** (unloosened: preflight `<12%`, mean other `<12%`, p95 other `<18%`, `<3` consecutive 1 s samples `>=20%`, max `<35%`, zero competing build/runner processes):
  - `093a267` live (40 clips, `t=4`): `587.5 s` wall, preflight `1.4%`, mean/p95/max other CPU `1.9% / 6.2% / 14.0%`, `0/581` ≥20%.
  - `d3f3378` live (40 clips, `t=4`): `586.8 s` wall, preflight `5.2%`, mean/p95/max other CPU `1.7% / 5.2% / 12.6%`, `0/580` ≥20%.

## 2. Overall 40-Clip Live Comparison (`SAYIT_ASR_THREADS=4`)

| Metric | `093a267` (Baseline) | `d3f3378` (Candidate) | Delta |
|---|---:|---:|---:|
| **Process CPU ms / audio sec (primary)** | **1,655.8** | **1,307.3** | **-348.5 (-21.0%)** |
| Exact finals (live-to-live) | baseline | **40/40 (100.0%)** | **0 changed** |
| Token error % (`1,726` ref tokens, `asr_score_py`) | 15.70% | 15.70% | 0.00% (`0/0/40`) |
| Decode attempted calls / audio s / amplification | 940 / 5,014.4 s / 8.88× | 1,109 / 3,779.1 s / 6.70× | **-2.18×** |
| Successful vs aborted decodes (`4701b9e` `[stream-work]`) | n/a | 1,108 ok (`6.691×`), 1 aborted (`2.60 s`), 247 cache hits | — |
| Finalize calls (non-inference for SenseVoice) | 78 (`655.5 s` span) | 82 (`710.7 s` span) | +4 |
| Preview cuts / consolidations | 17 / 23 | **48 / 26** | +31 / +3 |
| First caption from speech onset p50 / p95 ms | 553.6 / 1,304.5 | 558.5 / 1,306.6 | +4.9 / +2.1 ms |
| Finish (`final_ms`) p50 / p95 / max ms | 228.8 / 539.3 / 1,167.5 | **214.3 / 468.9 / 1,024.1** | **-14.5 / -70.4 / -143.4 ms** |
| Finish abrupt stops (n=31) p50 / p95 / max ms | 235.7 / 574.2 / 1,167.5 | 223.4 / 576.5 / 1,024.1 | -12.3 / +2.3 / -143.4 ms |
| Finish paused stops (n=9) p50 / p95 / max ms | 5.5 / 427.8 / 531.8 | 7.1 / 404.0 / 449.6 | +1.6 / -23.8 / -82.2 ms |
| Max tick / max caption lag p95 (max) ms | 984 (1,026) / 2,365 (2,549) | **941 (978) / 1,786 (2,191)** | **-43 / -579 ms p95** |
| Caption frequency (partials / s; interval p50/p95 ms) | 1.410 (`535.6 / 1,382.9`) | **1.664 (`480.5 / 1,053.7`)** | +18.0% faster |
| Non-monotonic transitions / retracted chars per final char | 95.8% / 2.249 | **92.5% / 1.780** | -3.3 pp / -20.9% |
| Final differs from last partial | 4/40 (10.0%) | 9/40 (22.5%) | +5 clips (+12.5 pp) |
| Post-clip memory median private / WS (peak WS max) MiB | 443.5 / 278.1 (350.1) | 443.6 / 278.3 (361.4) | neutral |

*Note on decode accounting*: `finalize()` (`gguf_asr::restore_punctuation`) is NOT another full inference pass for SenseVoice (SenseVoice already emits punctuation in `decode()`), so `finalize` span is excluded from decode amplification above. `d3f3378`'s `[stream-work]` counters (`1,109` attempted, `1,108` ok, `1` aborted) match `CountingDecoder` (`decode_attempted_calls=1,109`, `decode_ok_calls=1,108`, `decode_err_calls=1`) identically.

## 3. Paused vs Continuous Speech Breakdown (`t=4`)

| Speech Pattern | n | Audio s | `093a267` CPU ms/s | `d3f3378` CPU ms/s | CPU Delta | `093a267` -> `d3f3378` Decode Amp | `d3f3378` `[stream-work]` cuts / hits |
|---|--:|--:|--:|--:|--:|---|---|
| `long_paused` (30–120 s synth) | 3 | 185.3 | 1,649.3 | **1,271.1** | **-378.2 (-22.9%)** | 8.86× → **6.59×** | 16 / 135 |
| `long_continuous` (30–120 s synth) | 3 | 184.5 | 2,110.7 | **1,424.0** | **-686.7 (-32.5%)** | 11.72× → **7.38×** | 30 / 45 |
| `normal_paused` (6–10 s) | 6 | 48.9 | 1,222.0 | 1,250.5 | +28.5 (+2.3%) | 6.45× → 6.36× | 1 / 43 |
| `short_normal_abrupt` (3–9 s + tech) | 28 | 145.7 | 1,233.6 | 1,224.4 | -9.2 (-0.7%) | 6.14× → 6.08× | 1 / 24 |

## 4. Matched `SAYIT_ASR_THREADS = 2 / 3 / 4` Sweep (`n=2`: 1 Paused + 1 Continuous Long Clip)

Disclosed sample size: `n=2` (`long-mid-paused/zh-0` `40.70 s` + `long-mid-cont/zh-0` `42.44 s` = `83.14 s`), pinned identical DLLs, `t=4` extracted from the same two clips in the 40-clip runs (`t=2` and `t=3` ran as 4 clean dedicated trials with `mean_other=1.3–1.6%`, `max_other=4.7–6.5%`, `ge20=0`).

| Threads | Commit | Paused CPU ms/s | Paused Finish ms | Paused Cuts / SW Ratio | Cont CPU ms/s | Cont Finish ms | Cont Cuts / SW Ratio |
|--:|---|--:|--:|---|--:|--:|---|
| 2 | `093a267` | 886.1 | 6.7 | 2 / — | 1,226.4 | 1,512.5 | 1 / — |
| 2 | `d3f3378` | **807.4** (-8.9%) | 5.1 | 2 / 5.43× | **1,006.2** (-18.0%) | 1,677.8 (+165 ms) | 5 / 6.71× |
| 3 | `093a267` | 1,215.8 | 5.2 | 2 / — | 1,814.3 | 1,956.5 | 1 / — |
| 3 | `d3f3378` | **1,046.9** (-13.9%) | 5.9 | 2 / 6.11× | **1,309.9** (-27.8%) | **1,062.8** (-894 ms) | 6 / 7.84× |
| 4 | `093a267` | 1,414.3 | 5.5 | 2 / — | 2,262.8 | 1,167.5 | 1 / — |
| 4 | `d3f3378` | **1,221.2** (-13.7%) | 5.8 | 2 / 6.39× | **1,573.5** (-30.5%) | **1,024.1** (-143 ms) | 7 / 7.93× |

## 5. Tradeoffs and Limitations

- **Observed tradeoffs**:
  1. `final_diff_from_last_partial` rose from `4/40 (10.0%)` to `9/40 (22.5%)` (mostly in `short_normal_abrupt` `3→7` and `normal_paused` `0→1`), even though overall non-monotonic transitions (`95.8% → 92.5%`) and retracted chars (`2.249 → 1.780`) improved and final text remained **40/40 identical**.
  2. On `normal_paused` (n=6), finish p50 improved (`71.2 → 26.4 ms`) while p95/max rose (`245.6/271.9 → 371.7/449.6 ms`) due to 1 clip taking an early preview cut before stop.
  3. At `SAYIT_ASR_THREADS=2`, continuous finish latency regressed to `1,677.8 ms` (`+165 ms`); `t=3` and `t=4` both improved continuous finish latency (`-894 ms` and `-143 ms`).
- **Limitations**:
  - Runner-only (200 ms frames, immediate `request_finish`; excludes native 30 ms WASAPI direct capture, WebView2/IPC, overlay paint, AI polish, paste).
  - Long 30–120 s clips are synthetic compositions (`n=3` paused, `n=3` continuous); the 2/3/4-thread sweep is `n=2` (1 paused + 1 continuous).
  - Disjoint held-out suite (`benchmarks/wave3/heldout`) was intentionally NOT run for this streaming comparison and remains reserved for post-tuning repair evaluation.
