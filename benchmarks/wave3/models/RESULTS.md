# Wave 3 Round 2: Alternative Local GGUF Model Comparison (`0.4.0-alpha.2.1` / `093a267`)

> **Provenance:** `simulated` -- recorded public/synthetic dev WAV fixtures (`FLEURS` + `ASCEND` + synthetic `tech-*`, not C's held-out set) fed through the app's production GGUF + `local_stream` Rust code (200 ms simulated frame pacing; no live microphone/WASAPI, no UI paint, no paste).

- **Host:** `Windows-10-10.0.26300-SP0`, `Intel64 Family 6 Model 170 Stepping 4, GenuineIntel`, 16P/22L CPUs, 31.5 GiB RAM
- **Verified native backend:** `transcribe.cpp 0.1.3`, `gpu_available=False` (CPU-only verified DLLs)
- **Primary configuration:** `threads=4`, `accelerator=cpu`, `language=auto`, `profile=full`
- **Contention gate (`<20%` max other CPU, `<12%` preflight):** `steps=21`, `idle_check_all=True`, `max_preflight_cpu=7.5%`, `max_mean_other_cpu=6.6%`, `peak_other_cpu=19.4%`, `plugged_in_all=True`

## Track A: Multilingual (`en / zh / mixed`) -- SenseVoice CPU vs Fun-ASR Nano 2512 Q8

### Offline Accuracy (token error %, lower is better; 95% bootstrap CI; `[diff]` vs SenseVoice)

| Set | Clips | Ref tokens | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 |
|---|--:|--:|--:|--:|
| `read-en` | 30 | 602 | 11.1 (7.1-16.1) | 7.6 (4.5-11.7) [-3.5] |
| `read-zh` | 30 | 906 | 5.3 (3.5-7.2) | 3.6 (1.8-5.7) [-1.7] |
| `talk-zh` | 15 | 249 | 6.4 (3.1-9.7) | 6.0 (2.8-9.1) [-0.4] |
| `talk-mixed` | 30 | 472 | 11.4 (8.1-14.8) | 7.8 (5.1-10.8) [-3.6] |
| `talk-en` | 15 | 148 | 17.6 (10.0-25.7) | 14.2 (8.4-20.2) [-3.4] |
| `tech-en` | 8 | 98 | 18.4 (12.6-24.5) | 9.2 (3.0-16.9) [-9.2] |
| `tech-mixed` | 8 | 107 | 9.3 (5.4-13.5) | 3.7 (0.0-8.7) [-5.6] |
| **Overall** | **136** | **2582** | **9.26** (7.73-11.06) | **6.39** (5.10-7.97) [-2.87, CI -3.80..-1.99] |
| Failed / Empty transcripts | - | - | 0 / 0 | 0 / 0 |

### Embedded Latin Recall in Mixed Clips

| Set | Latin words | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 |
|---|--:|--:|--:|
| `talk-mixed` | 64 | 40/64 (62.5%) | 50/64 (78.1%) |
| `tech-mixed` | 15 | 7/15 (46.7%) | 13/15 (86.7%) |

### Technical Terms (36 terms)

| Matching tier | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 |
|---|--:|--:|
| Squashed CI (`score.py`) | 19/36 | 31/36 |
| Word-boundary CI | 16/36 | 28/36 |

### Surface Formatting (Punctuation & English Capitalization)

| Surface check | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 |
|---|--:|--:|
| Clips with any punctuation | 136/136 | 135/136 |
| Clips with terminal punctuation | 136/136 | 132/136 |
| English clips with initial capital | 52/53 | 48/53 |

### Offline Speed, CPU & Private Memory

| Model | Backend | Audio s | RTF | Decode p50 / p95 ms | CPU ms / audio s | Median / Max Private MiB | Median / Peak WS MiB |
|---|---|--:|--:|--:|--:|--:|--:|
| SenseVoice Small Q8_0 | `CPU` | 888.8 | 0.0467 | 278 / 492 | 176 | 440 / 448 | 275 / 309 |
| Fun-ASR Nano 2512 Q8_0 | `CPU` | 888.8 | 0.1130 | 682 / 1261 | 427 | 1648 / 1650 | 1315 / 1317 |

### Track A Live Streaming (`en / zh / mixed`) (`simulated` 200 ms feed, n=60 clips)

| Metric | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 |
|---|--:|--:|
| Failed / Empty final transcripts | 0 / 0 | 0 / 0 |
| First caption from speech onset p50 / p95 ms | 735 / 1521 | 859 / 1644 |
| First caption from feed start p50 / p95 ms | 891 / 1727 | 1038 / 1921 |
| Clips with no caption before stop key | 0 | 0 |
| Caption update gap p50 / p95 ms | 486 / 855 | 722 / 1349 |
| Stop key to final text p50 / p95 ms | 286 / 698 | 846 / 1634 |
| Paused (1 s) stop to final p50 / p95 ms | 214 / 536 | 776 / 1345 |
| Preview cuts / consolidations | 0 / 0 | 0 / 0 |
| Live CPU ms / audio s | 1357 | 2343 |
| Live final error % | 9.75 | 7.23 |
| Median / Max Private MiB | 249 / 445 | 1646 / 1648 |
| Max WS / Peak WS MiB | 280 / 319 | 1314 / 1321 |

## Track B: English-Only (`en`) -- SenseVoice CPU vs Fun-ASR Nano 2512 Q8 vs Parakeet Unified EN Q4_K_M

### Offline Accuracy (token error %, lower is better; 95% bootstrap CI; `[diff]` vs SenseVoice)

| Set | Clips | Ref tokens | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 | Parakeet Unified EN Q4_K_M |
|---|--:|--:|--:|--:|--:|
| `read-en` | 30 | 602 | 11.1 (7.2-16.2) | 7.6 (4.4-11.6) [-3.5] | 7.8 (4.3-13.1) [-3.3] |
| `talk-en` | 15 | 148 | 17.6 (9.5-25.7) | 14.2 (8.2-20.6) [-3.4] | 20.3 (13.9-26.9) [+2.7] |
| `tech-en` | 8 | 98 | 18.4 (13.0-24.4) | 9.2 (3.0-17.0) [-9.2] | 7.1 (3.0-11.5) [-11.2] |
| **Overall** | **53** | **848** | **13.09** (9.67-17.18) | **8.96** (6.18-12.31) [-4.13, CI -6.22..-2.15] | **9.91** (6.86-14.14) [-3.18, CI -5.09..-1.20] |
| Failed / Empty transcripts | - | - | 0 / 0 | 0 / 0 | 0 / 0 |

### Technical Terms (22 terms)

| Matching tier | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 | Parakeet Unified EN Q4_K_M |
|---|--:|--:|--:|
| Squashed CI (`score.py`) | 13/22 | 18/22 | 18/22 |
| Word-boundary CI | 10/22 | 16/22 | 17/22 |

### Surface Formatting (Punctuation & English Capitalization)

| Surface check | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 | Parakeet Unified EN Q4_K_M |
|---|--:|--:|--:|
| Clips with any punctuation | 53/53 | 53/53 | 42/53 |
| Clips with terminal punctuation | 53/53 | 51/53 | 34/53 |
| English clips with initial capital | 52/53 | 48/53 | 50/53 |

### Offline Speed, CPU & Private Memory

| Model | Backend | Audio s | RTF | Decode p50 / p95 ms | CPU ms / audio s | Median / Max Private MiB | Median / Peak WS MiB |
|---|---|--:|--:|--:|--:|--:|--:|
| SenseVoice Small Q8_0 | `CPU` | 374.8 | 0.0461 | 293 / 503 | 174 | 440 / 448 | 274 / 309 |
| Fun-ASR Nano 2512 Q8_0 | `CPU` | 374.8 | 0.1139 | 770 / 1274 | 431 | 1648 / 1650 | 1315 / 1317 |
| Parakeet Unified EN Q4_K_M | `CPU` | 374.8 | 0.0725 | 439 / 853 | 277 | 1033 / 1034 | 871 / 875 |

### Track B Live Streaming (`en`) (`simulated` 200 ms feed, n=20 clips)

| Metric | SenseVoice Small Q8_0 | Fun-ASR Nano 2512 Q8_0 | Parakeet Unified EN Q4_K_M |
|---|--:|--:|--:|
| Failed / Empty final transcripts | 0 / 0 | 0 / 0 | 0 / 0 |
| First caption from speech onset p50 / p95 ms | 638 / 1436 | 793 / 1562 | 645 / 1464 |
| First caption from feed start p50 / p95 ms | 874 / 1734 | 1023 / 1859 | 883 / 1754 |
| Clips with no caption before stop key | 0 | 0 | 0 |
| Caption update gap p50 / p95 ms | 511 / 735 | 780 / 1447 | 596 / 1025 |
| Stop key to final text p50 / p95 ms | 322 / 734 | 1050 / 1660 | 655 / 1354 |
| Paused (1 s) stop to final p50 / p95 ms | 214 / 598 | 946 / 1313 | 608 / 902 |
| Preview cuts / consolidations | 0 / 0 | 0 / 0 | 0 / 0 |
| Live CPU ms / audio s | 1479 | 2490 | 1975 |
| Live final error % | 10.97 | 10.00 | 8.39 |
| Median / Max Private MiB | 249 / 445 | 1646 / 1648 | 1028 / 1033 |
| Max WS / Peak WS MiB | 280 / 319 | 1314 / 1321 | 871 / 875 |

## Memory & Reload Lifecycle (median of fresh processes, clip `pause3s-en/1003119935936341070+10052240106321793346`)

### SenseVoice Small Q8_0 (n=3)

| Step | Step ms | Private MiB | WS MiB | Peak WS MiB |
|---|--:|--:|--:|--:|
| loaded | 448.0 | 247.6 | 254.3 | 269.6 |
| decode0 | 806.3 | 249.1 | 257.5 | 308.5 |
| working set emptied | 0.0 | 249.6 | 0.2 | 308.5 |
| first decode after emptying | 864.1 | 249.1 | 246.3 | 308.5 |
| unloaded | 8.6 | 3.8 | 4.8 | 308.5 |
| reloaded | 438.6 | 248.8 | 250.2 | 308.5 |
| first decode after reload | 793.7 | 249.2 | 250.7 | 308.5 |

### Fun-ASR Nano 2512 Q8_0 (n=3)

| Step | Step ms | Private MiB | WS MiB | Peak WS MiB |
|---|--:|--:|--:|--:|
| loaded | 1686.4 | 1297.3 | 1301.3 | 1301.3 |
| decode0 | 1841.0 | 1648.2 | 1314.4 | 1315.7 |
| working set emptied | 0.0 | 1648.2 | 0.2 | 1316.4 |
| first decode after emptying | 2048.0 | 1648.2 | 1085.5 | 1316.4 |
| unloaded | 93.1 | 4.3 | 5.4 | 1316.4 |
| reloaded | 1695.4 | 1299.2 | 1297.8 | 1316.4 |
| first decode after reload | 1917.8 | 1649.2 | 1308.0 | 1316.4 |

### Parakeet Unified EN Q4_K_M (n=3)

| Step | Step ms | Private MiB | WS MiB | Peak WS MiB |
|---|--:|--:|--:|--:|
| loaded | 934.8 | 782.1 | 787.8 | 794.8 |
| decode0 | 1279.1 | 1016.4 | 854.1 | 856.8 |
| working set emptied | 0.0 | 1016.3 | 0.2 | 857.8 |
| first decode after emptying | 1342.8 | 1016.5 | 691.3 | 857.8 |
| unloaded | 37.6 | 4.1 | 5.4 | 857.8 |
| reloaded | 946.6 | 783.8 | 784.4 | 857.8 |
| first decode after reload | 1297.3 | 1017.5 | 847.9 | 857.8 |

## Default App Thread Settings (`--threads auto`) vs Primary 4-Thread Run

App defaults (`gguf_asr.rs::resolve_session_threads`): SenseVoice caps CPU threads at `4`; Fun-ASR Nano and Parakeet use `performance_core_count().clamp(1, 8)` (6 threads on Core Ultra 9 185H).

| Model | Track | 4-thread RTF / p50 ms | Default-thread RTF / p50 ms | 4-thread CPU ms/s | Default-thread CPU ms/s | Error % (4T vs Default) | Median Private MiB (4T vs Default) |
|---|---|--:|--:|--:|--:|--:|--:|
| Fun-ASR Nano 2512 Q8_0 | `multilingual` | 0.1130 / 682 | 0.0984 / 596 | 427 | 548 | 6.39 vs 6.39 | 1648 vs 1649 |
| Parakeet Unified EN Q4_K_M | `english` | 0.0725 / 439 | 0.0586 / 356 | 277 | 331 | 9.91 vs 9.91 | 1033 vs 1033 |

## Verified Model Assets & Network Budget Ledger

- **Cumulative network bytes:** `1,368,545,408 / 1,500,000,000` bytes (headroom `131,454,592` bytes)

| Model ID | File | Size (bytes) | Network bytes | Source | Verified SHA-256 |
|---|---|--:|--:|---|---|
| `sensevoice-small-gguf` | `SenseVoiceSmall-Q8_0.gguf` | 252,684,608 | 0 | `cache:temp_asr_bench` | `6c759ee4c9748c9b3f7a5a60ca74f0f7e685fb9d45d1378fce7cfd62f59adf29` |
| `funasr-nano-2512-gguf` | `Fun-ASR-Nano-2512-Q8_0.gguf` | 891,270,912 | 891,270,912 | `HuggingFace` | `681caef6df15a2c0e153b40ca7fe4087fdf65751fa5e6fe605d8a75dff969e61` |
| `parakeet-unified-en-0.6b-gguf` | `parakeet-unified-en-0.6b-Q4_K_M.gguf` | 477,274,496 | 477,274,496 | `HuggingFace` | `a8bf3de2b393bd14ead5a858c3748d5e3b07a20fdeabdd3b498fba4f463fa929` |

## Unsupported Cases & Caveats

- **Parakeet Unified EN on `zh` and `mixed` (`read-zh`, `talk-zh`, `talk-mixed`, `tech-mixed`):** Explicitly unsupported (`languages = ["en"]`; non-English audio produces empty output). Excluded from Track A and evaluated strictly on Track B (`en` only) and the shared English memory clip.
- **GPU acceleration:** Not feasible with verified Alpha 2.1 Windows binaries (CPU-only `dynamic-backends`, no `ggml-vulkan.dll` / `ggml-cuda.dll`, no `VULKAN_SDK` / `CUDA_PATH`).
- **Simulated streaming:** Live runs feed 200 ms WAV frames into `local_stream::worker_loop_with_stats`; real microphone/WASAPI capture, overlay paint, and keyboard paste latency are out of scope.
- **Development fixtures only:** Measured on cached public/synthetic dev fixtures (`FLEURS` + `ASCEND` + synthetic `tech-*`); held-out accuracy evaluation remains with C.
