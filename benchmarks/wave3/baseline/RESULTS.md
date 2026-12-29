# Wave 3 CPU SenseVoice Baseline (Commit `093a267`)

Measured with an isolated release `sensevoice-runner` built directly from pinned commit `093a267` (CPU-only, 4 threads, `language=auto`, SenseVoice Small Q8_0).
Scorer backend: `asr_score_py`.

## 1. Host, Build Provenance, and Contamination Checks

- **Host**: `Windows-10-10.0.26300-SP0`, `22` logical / `16` physical CPUs, `31.51` GiB RAM, AC plugged=`True`.
- **Runner SHA-256**: `a18c156fb1b0342b9514fd11210b71c5ced6061b4acc98739c5cde8c98877d9d` (CountingDecoder instrumented=`True`).
- **Engine DLL bundle SHA-256**: `2bdd40870a50dd5fdda4de6271f999e6c97e5c5321fed5c980190c5cc87758ec`.
- **Suite audio bundle SHA-256**: `4afb1f70a17ce8a2264aba9bef8ccecbdec4a070caa3ba8da453e66eab2d3923` (`40` clips, `564.41` s).

| Trial | Wall s | Preflight CPU % | Mean other CPU % | p95 other CPU % | Max other CPU % | Samples >=20% | Contaminated |
|---|--:|--:|--:|--:|--:|--:|---|
| `offline` | 25.3 | 1.6 | 1.6 | 3.1 | 5.7 | 0/24 | False |
| `live` | 587.5 | 1.4 | 1.9 | 6.2 | 14.0 | 0/581 | False |
| `memory-0` | 8.1 | 1.0 | 0.9 | 1.2 | 1.3 | 0/7 | False |
| `memory-1` | 8.1 | 2.9 | 1.0 | 1.6 | 1.8 | 0/7 | False |
| `memory-2` | 8.1 | 1.3 | 5.9 | 9.6 | 10.3 | 0/7 | False |

## 2. Frame Cadence and Scope (Runner vs App)

| Dimension | Benchmark Runner (`sensevoice-runner`) | App Native Direct Capture (Windows WASAPI) | App Browser Route (`LocalProvider.ts`) |
|---|---|---|---|
| Input frame cadence | 200 ms (`3200` samples @ 16 kHz, real-time `sleep_until`) | 30 ms (`480` samples @ 16 kHz, `feed_native`) | 200 ms (`STREAM_FLUSH_MS = 200`, IPC `local_stream_feed`) |
| Worker stream loop | Production `local_stream::worker_loop_with_stats` | Production `local_stream::worker_loop_with_stats` | Production `local_stream::worker_loop_with_stats` |
| Stop / tail behavior | Immediate `request_finish` after final frame (clip carries 150 ms or 1200 ms tail) | Native capture shutdown + tail policy | Browser capture stop + tail policy |
| Excluded from runner | Hotkey, WASAPI open/gap, IPC/WebView2, overlay paint, AI polish, paste/insert | Included in full app | Included in full app |

Inside `local_stream.rs` (`093a267`): `MIN_NEW_AUDIO_IDLE=125 ms`, `MIN_NEW_AUDIO=250 ms`, `MIN_INTERVAL=300 ms` (rest = `max(300 ms, spent / 2)` after decode), `FIRST_PARTIAL_MIN_VOICED_MS=250 ms`, `STREAM_CHUNK_SEC=20 s`, `TENTATIVE_BUDGET=500 ms` (`SOFT_COMMIT_MIN_SEC=6 s`, `SOFT_COMMIT_MIN_PREFIX_SEC=3 s`).

## 3. Overall Live vs Offline Summary

| Metric | Live (real-time 200 ms frames) | Offline (whole-clip `finish()`) |
|---|--:|--:|
| Clips / Audio s | 40 / 564.41 s | 40 / 564.41 s |
| Non-empty finals | 40/40 | 40/40 |
| Exact finals (live == offline) | 35/40 | baseline |
| Token error % (ref tokens=1726) | 15.7% | 15.64% |
| CPU ms per audio sec | 1655.8 | 157.0 |
| First caption from speech onset p50 / p95 ms | 553.6 / 1304.5 | n/a |
| First caption from feed start p50 / p95 ms | 856.3 / 1482.6 | n/a |
| Clips with no caption before stop | 0 | n/a |
| Finish (`final_ms`) p50 / p95 ms | 228.8 / 539.3 | 232.9 / 1953.6 |
| Caption frequency (partials / audio s) | 1.41 | n/a |
| Inter-caption interval p50 / p95 ms | 535.6 / 1382.9 | n/a |
| Non-monotonic caption transitions | 724/756 (95.8%) | n/a |
| Retracted chars / final char | 2.249 | n/a |
| Final differs from last partial | 4/40 (10.0%) | n/a |
| Post-clip memory (median / max private MiB) | 443.5 / 448.4 | n/a |
| Post-clip memory (median / max WS MiB) | 278.1 / 280.8 | n/a |
| Decoded audio volume (decode + finalize s / amplification) | 5014.41 + 655.49 = 5669.9 s (10.05x) | 1.0x (single pass) |
| Model calls (decode / finalize) | 940 / 78 | n/a |
| Stream events (preview cuts / consolidations / VAD ms/s) | 17 / 23 / 2.5 | n/a |

## 4. Per-Bucket Breakdown (Live)

Buckets `long-30-60s-*` and `long-90-120s-*` are **synthetic compositions** of existing local clips.

| Bucket | n | Audio s | Err % (Live / Off) | Exact Finals | CPU ms/s | First Cap Onset p50/p95 ms | Finish p50/p95 ms | Partials/s | Non-Mono % | Audio Amp | Priv Med MiB |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| `short-abrupt` | 6 | 25.3 | 5.21% / 5.21% | 6/6 | 1092.5 | 910.6 / 1437.8 | 220.2 / 368.4 | 1.7 | 100.0% | 6.33x | 444.2 |
| `normal-abrupt` | 6 | 42.6 | 5.88% / 5.88% | 6/6 | 1328.0 | 559.3 / 980.1 | 325.9 / 611.7 | 1.644 | 96.9% | 7.98x | 248.8 |
| `normal-paused` | 6 | 48.9 | 5.88% / 5.88% | 6/6 | 1222.0 | 557.4 / 977.8 | 71.2 / 245.6 | 1.453 | 96.9% | 7.28x | 248.8 |
| `tech-en` | 8 | 39.9 | 18.37% / 18.37% | 8/8 | 1209.6 | 337.0 / 547.2 | 239.1 / 258.1 | 2.029 | 100.0% | 6.87x | 448.3 |
| `tech-mixed` | 8 | 37.9 | 9.35% / 9.35% | 8/8 | 1247.1 | 518.0 / 740.9 | 227.3 / 397.1 | 1.846 | 100.0% | 6.81x | 448.3 |
| `long-30-60s-paused` | 2 | 84.3 | 7.11% / 7.11% | 1/2 | 1531.0 | 583.6 / 678.4 | 5.2 / 5.5 | 1.365 | 94.7% | 9.8x | 251.6 |
| `long-30-60s-continuous` | 2 | 82.9 | 27.72% / 23.6% | 0/2 | 2070.5 | 1038.2 / 1177.9 | 641.5 / 1114.9 | 1.158 | 95.7% | 12.35x | 251.5 |
| `long-90-120s-paused` | 1 | 101.0 | 20.61% / 21.49% | 0/1 | 1747.9 | 494.0 / 494.0 | 531.8 / 531.8 | 1.326 | 92.5% | 10.93x | 256.6 |
| `long-90-120s-continuous` | 1 | 101.6 | 19.63% / 21.48% | 0/1 | 2143.6 | 1347.7 / 1347.7 | 5.8 / 5.8 | 1.142 | 93.0% | 13.06x | 254.9 |

## 5. Stop-Kind and Language Slices (Live)

| Slice | n | Audio s | Err % (Live / Off) | CPU ms/s | Finish p50 / p95 ms | Audio Amp |
|---|--:|--:|--:|--:|--:|--:|
| `stop:abrupt` | 31 | 330.2 | 17.59% / 17.33% | 1723.7 | 235.7 / 574.2 | 10.25x |
| `stop:paused` | 9 | 234.2 | 12.05% / 12.39% | 1560.1 | 5.5 / 427.8 | 9.76x |
| `lang:en` | 15 | 127.5 | 12.58% / 11.94% | 1497.7 | 235.7 / 489.8 | 9.0x |
| `lang:zh` | 9 | 227.3 | 17.81% / 17.69% | 1838.6 | 210.6 / 814.6 | 11.07x |
| `lang:mixed` | 16 | 209.6 | 13.96% / 14.34% | 1553.7 | 219.8 / 482.8 | 9.57x |

## 6. Technical Terms (36 terms across 16 synthetic tech clips)

| Mode | Squashed (`score.py`) | Word CI | Exact Case + Word |
|---|--:|--:|--:|
| `live` | 19/36 | 16/36 | 12/36 |
| `offline` | 19/36 | 16/36 | 12/36 |

## 7. Memory Lifecycle (Median of 3 Fresh Processes on `tech-en/0`)

| Step | Median ms | Individual ms | Median Private MiB | Median WS MiB | Median Peak WS MiB |
|---|--:|---|--:|--:|--:|
| `process start` | n/a | n/a | 1.3 | 8.0 | 8.0 |
| `loaded` | 439.0 | [436.0, 439.0, 441.0] | 247.5 | 254.6 | 270.1 |
| `decode0` | 244.6 | [244.6, 246.0, 241.6] | 442.7 | 278.6 | 279.6 |
| `working set emptied` | 0.0 | [0.0, 0.0, 0.0] | 442.2 | 0.2 | 279.9 |
| `idle 5 s after emptying` | 0.0 | [0.0, 0.0, 0.0] | 442.2 | 0.4 | 279.9 |
| `first decode after emptying` | 267.9 | [263.6, 267.9, 286.8] | 442.2 | 266.2 | 279.9 |
| `unloaded` | n/a | n/a | 2.6 | 3.5 | 279.9 |
| `reloaded` | 421.0 | [412.0, 427.0, 421.0] | 247.6 | 248.9 | 279.9 |
| `first decode after reload` | 254.0 | [259.5, 254.0, 237.7] | 442.7 | 271.4 | 279.9 |
