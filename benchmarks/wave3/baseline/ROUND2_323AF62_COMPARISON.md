# Wave 3 Final Streaming Comparison: `323af62` vs `093a267` and `d3f3378`

Controlled CPU-only SenseVoice Small Q8_0 comparison on the frozen 40-clip Wave 3 dev suite (`564.41 s`, `4afb1f70a17ce8a2264aba9bef8ccecbdec4a070caa3ba8da453e66eab2d3923`), reusing the clean `093a267` (`run-093a267-v2`) and `d3f3378` (`run-d3f3378-t4`) trials alongside a fresh `323af62` run (`run-323af62-t4`) with identical `SAYIT_ASR_THREADS=4`, 200 ms frames, bit-for-bit identical pinned engine DLLs (`2bdd40870a50dd5fdda4de6271f999e6c97e5c5321fed5c980190c5cc87758ec`), and fixed contention gates.

Machine-readable paired data (`323af62` vs `093a267`): [`round2_323af62_paired.json`](round2_323af62_paired.json).

## 1. Provenance, Forwarding Verification, and Contention Checks

- **`323af62` build**: `323af62134a39b70c7a4a1c53923a09f8d89500f` (runner SHA-256 `2e2ada67af59d3e78c01e64212c7494c1276d8f44a4f4919284a2d6ff97b30cb`), `has_early_preview_cuts=true`, `forwards_early_preview_cuts=true`, `SAYIT_STREAM_WORK_STATS=1` verified (`44` preview cuts, `1,080` ok decodes, `0` aborted decodes, `254` cache hits, `24` consolidations).
- **Contention checks** (unloosened gates; 1 busy first `323af62` attempt at `max=52.4% / consec_ge20=5` was discarded):
  - `093a267` (40 clips, 200 ms): `587.5 s`, preflight `1.4%`, mean/p95/max other `1.9% / 6.2% / 14.0%`, `0` ≥20%.
  - `d3f3378` (40 clips, 200 ms): `586.8 s`, preflight `5.2%`, mean/p95/max other `1.7% / 5.2% / 12.6%`, `0` ≥20%.
  - `323af62` (40 clips, 200 ms): `586.6 s`, preflight `6.5%`, mean/p95/max other `4.8% / 11.5% / 28.1%`, `1` ≥20% (`consec=1`).

## 2. Primary 3-Way Comparison (40 Clips, 200 ms Frames, 4 Threads)

| Metric | `093a267` (Baseline) | `d3f3378` | `323af62` (12 s gate) | `323af62` vs `093a267` |
|---|---:|---:|---:|---:|
| **Pooled Long CPU (`n=6`, 369.8 s)** | **1,879.5 ms/s** | **1,347.4 ms/s** | **1,437.2 ms/s** | **-442.3 (-23.5%)** |
| Long Paused CPU (`n=3`, 185.3 s) | 1,649.3 ms/s | 1,271.1 ms/s | **1,373.0 ms/s** | **-276.3 (-16.8%)** |
| Long Continuous CPU (`n=3`, 184.5 s) | 2,110.7 ms/s | 1,424.0 ms/s | **1,501.8 ms/s** | **-608.9 (-28.8%)** |
| **Overall CPU (`n=40`, 564.4 s)** | **1,655.8 ms/s** | **1,307.3 ms/s** | **1,358.7 ms/s** | **-297.1 (-17.9%)** |
| Short/Normal Abrupt (`n=28`) / Normal Paused (`n=6`) CPU | 1,233.6 / 1,222.0 | 1,224.4 / 1,250.5 | 1,202.6 / 1,229.3 | -31.0 / +7.3 |
| Exact finals live-to-live | baseline | 40/40 (100%) | **40/40 (100%)** | **0 changed** (40/40 vs both) |
| Token error % (`1,726` ref tokens, `asr_score_py`) | 15.70% | 15.70% | 15.70% | 0.00% |
| Decode amplification / `[stream-work]` ratio | 8.88× / n/a | 6.70× / 6.691× | **6.90× / 6.901×** | **-1.98×** |
| Preview cuts (all / `<12 s` clips / long) | 17 / 0 / 17 | 48 / 2 / 46 | **44 / 0 / 44** | +27 (0 on `<12 s`) |
| Aborted decodes (`[stream-work]`) | n/a | 1 (`2.60 s`) | **0** | — |
| First caption from onset p50 / p95 ms | 553.6 / 1,304.5 | 558.5 / 1,306.6 | 559.2 / 1,305.6 | +5.6 / +1.1 ms |
| **Finish (`final_ms`) overall p50 / p95 / max ms** | 228.8 / 539.3 / 1,167.5 | 214.3 / 468.9 / 1,024.1 | **221.1 / 375.7 / 926.1** | **-7.7 / -163.6 / -241.4 ms** |
| Finish abrupt (`n=31`) p50 / p95 / max ms | 235.7 / 574.2 / 1,167.5 | 223.4 / 576.5 / 1,024.1 | **229.1 / 384.9 / 926.1** | -6.6 / **-189.3** / -241.4 ms |
| Finish paused (`n=9`) p50 / p95 / max ms | 5.5 / 427.8 / 531.8 | 7.1 / 404.0 / 449.6 | **13.8 / 238.9 / 247.5** | +8.3 / **-188.9** / -284.3 ms |
| Caption frequency (`partials/s`) | 1.410 | 1.664 | **1.626** | +15.3% |
| Non-monotonic transitions / retracted chars per final char | 95.8% / 2.249 | 92.5% / 1.780 | **92.7% / 1.742** | -3.1 pp / -22.5% |

## 3. Resolution of the Two `<12 s` Early-Cut Finish Regressions

`323af62`'s 12-second cumulative audio gate (`EARLY_PREVIEW_MIN_SAMPLES = 12 * SR`) completely eliminated both `<12 s` early-cut finish spikes seen in `d3f3378`:

| Clip | Duration | `093a267` Finish / Cuts / CPU | `d3f3378` Finish / Cuts / CPU | `323af62` Finish / Cuts / CPU |
|---|--:|---|---|---|
| `normal-abrupt/zh-0` | 6.42 s | `285.2 ms` / `0` / `1,367.8` | `456.9 ms` / `1` / `1,477.3` | **`304.6 ms` / `0` / `1,380.0`** |
| `normal-paused/zh-0` | 7.47 s | `271.9 ms` / `0` / `1,397.3` | `449.6 ms` / `1` / `1,520.7` | **`247.5 ms` / `0` / `1,393.1`** |

## 4. Last-Partial Differences: Pre-Stop (`t <= stop_ms`) vs Late Post-Stop Callbacks (`t > stop_ms`)

Using each clip's feed-end timestamp (`stop_ms = sec * 1000`), we separate true pre-stop captions from late partial callbacks emitted by an in-flight worker tick after `request_finish`:

| Commit | Final ≠ last partial (any `t`) | Final ≠ last **pre-stop** partial (`t <= stop_ms`) | Clips with late post-stop callback (`t > stop_ms`) | Late callbacks that matched final |
|---|--:|--:|--:|--:|
| `093a267` | 4/40 (10.0%) | **13/40 (32.5%)** | 10/40 | 9/10 |
| `d3f3378` | 9/40 (22.5%) | **14/40 (35.0%)** | 5/40 | 5/5 |
| `323af62` | 6/40 (15.0%) | **14/40 (35.0%)** | 8/40 | 8/8 |

True pre-stop last-partial agreement is essentially unchanged across all three commits (`13/40` vs `14/40` vs `14/40`); the raw `4 → 9 → 6` difference in `diff_vs_last_any` was driven by how often an in-flight tick happened to emit a late callback after `request_finish`.

## 5. Separate Simulated 30 ms Feed Sanity Check (`n=2`, Simulated Native Cadence)

*Clearly labeled as simulated runner feed (`SST_BENCH_FRAME_MS=30`, `480` samples @ 16 kHz) — NOT real WASAPI capture, and kept separate from the primary 200 ms comparison.* Pinned identical DLLs, `SAYIT_ASR_THREADS=4`, both trials clean (`mean_other=3.9% / 2.6%`, `max_other=12.7% / 6.5%`, `ge20=0`).

| Clip (`n=2`, 83.14 s) | `093a267` (30 ms sim) CPU / Finish / Cuts / Amp | `323af62` (30 ms sim) CPU / Finish / Cuts / SW Ratio | Exact Final Match |
|---|---|---|---|
| `long-mid-paused/zh-0` (40.70 s) | `1,506.8 ms/s` / `6.0 ms` / `2` / `8.22×` | **`1,285.7 ms/s`** / `4.3 ms` / `2` / `7.10×` | True |
| `long-mid-cont/zh-0` (42.44 s) | `2,244.7 ms/s` / `1,049.9 ms` / `1` / `13.07×` | **`1,603.0 ms/s`** / `1,130.1 ms` / `7` / `8.65×` | True |
| **Pooled `n=2` (83.14 s)** | **1,883.5 ms/s** | **1,447.7 ms/s (-435.8, -23.1%)** | **2/2** |

## 6. Caveats
- `run-323af62-t4` had slightly higher background CPU (`4.8%` mean, `11.5%` p95, `1` spike at `28.1%`) than `run-093a267-v2` (`1.9%` mean) and `run-d3f3378-t4` (`1.7%` mean), still well inside the fixed contention gates.
- Runner-only scope (no real WASAPI open/discontinuity, WebView2/IPC, overlay paint, AI polish, or paste); long 30–120 s clips are synthetic compositions (`n=6`), and the simulated 30 ms check is `n=2`.
