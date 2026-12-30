# Qwen 4 ASR Streaming vs 3.1 Message · 2026-12-30

**Keep 3.1 Message as the default.** Qwen 4 improved raw recognition modestly and produced faster Light replies in this run. The two longer recordings erased the short-clip advantage in Light transcript fidelity. Skip the tested custom prompt.

All 250 requests returned text. This was an API comparison with benchmark audio. No microphone, live insertion or Voice Edit actions were tested.

## Short clips

| Configuration | English | Mixed | Overall | Terms | Median wait | p95 wait | Maximum |
|---|---:|---:|---:|---:|---:|---:|---:|
| 3.1 Raw | 7.71% | 4.85% | 43/672 (6.40%) | 34/36 | 450 ms | 791 ms | 1,015 ms |
| 4 Raw | 6.34% | 4.21% | 36/672 (5.36%) | 35/36 | 448 ms | 721 ms | 903 ms |
| 3.1 Light | 9.92% | 9.39% | 65/672 (9.67%) | 34/36 | 492 ms | 1,204 ms | 1,615 ms |
| 4 Light | 9.92% | 7.44% | 59/672 (8.78%) | 35/36 | 448 ms | 619 ms | 812 ms |
| 4 custom | 11.02% | 14.56% | 85/672 (12.65%) | 35/36 | 439 ms | 557 ms | 760 ms |

Raw errors fell 16.3%, below the proposed 20% threshold. Qwen 4 improved 7 clips, tied 40 and regressed on 1. In Light, it improved 5 clips, tied 41 and regressed on 2. A paired bootstrap resampling 48 clips with replacement 10,000 times gave 95% intervals for the change in error rate (4 minus 3.1) of −2.28 to +0.15 percentage points for Raw and −2.46 to +0.46 for Light. Both include zero.

- In the English Kubernetes example, 3.1 Light produced “QButtonNet's” and 4 Light got Kubernetes right. Both missed Tauri.
- On a Chinese sentence containing “play basketball”, 3.1 Light translated that phrase to Chinese. Both 4 cleanup settings retained the English words.
- Only 4 Raw preserved Guangzhou in the reference to Guangzhou, Guangdong Province. The custom prompt also dropped the lead-in “刚忘了讲” (forgot to mention) from a question.

## Longer clips

Each cell gives the reference differences and wait. The mixed clip ran for 43.57 seconds and the English clip for 40.46 seconds.

| Configuration | Mixed, 88 units | English, 99 words | All 50 combined |
|---|---:|---:|---:|
| 3.1 Raw | 2 · 277 ms | 3 · 224 ms | 48/859 (5.59%) |
| 4 Raw | 5 · 376 ms | 3 · 371 ms | 44/859 (5.12%) |
| 3.1 Light | 5 · 230 ms | 2 · 390 ms | 72/859 (8.38%) |
| 4 Light | 11 · 259 ms | 4 · 255 ms | 74/859 (8.61%) |
| 4 custom | 5 · 272 ms | 4 · 356 ms | 94/859 (10.94%) |

## Cost

The API reported tokens for 3.1 and billable seconds for 4. Applying [Singapore list prices](https://docs.qwencloud.com/developer-guides/getting-started/model-prices) of $0.93 per million input tokens and $0.70 per million output tokens for 3.1 Message, and $0.00005 per second for 4 Streaming, gives **$0.0603 total** before credits. No account invoice was checked. On the 346.27 seconds of source audio per configuration, Light cost $0.0483 per source hour for 3.1 and $0.1783 for 4. The 3.1 figure supersedes the earlier $0.039 estimate for Message at these rates.

## How to read these results

- The [per-clip measurements](qwen4-metrics.csv) cover the same 50 clips for each configuration. The short set contains 11 English conversations, 8 English read passages, 8 English and 8 mixed synthetic technical examples, and 13 mixed conversations. See [audio sources](../asr/README.md#audio) for provenance. The two longer recordings combine existing material, so they are reported separately.
- The [scorer](../asr/score.py) counts substitutions, deletions and insertions against 363 English words and 309 mixed units (Chinese characters and Latin words). It normalizes case, punctuation, numbers and a fixed set of conversational hesitations. It can penalize useful corrections and removed repetitions. Raw scores are the best comparison of recognition. For Light, also inspect what was added or omitted. Technical term matches use the 36 existing phrases after stripping non-alphanumeric characters and ignoring case.
- The timing starts when the last 100 ms audio frame has been sent and ends at the server's task-finished event. It excludes the app's 150 ms recording tail, insertion and any separate AI polish. The median and 95th percentile use linear interpolation across the 48 short clips. Each configuration ran once, with up to four concurrent streams, in separate batches after checking the first clip. Network and service variation can affect the ranking.
- The [streaming harness](qwen_stream.py) sent 16 kHz mono PCM at speaking speed to QwenCloud Singapore using automatic language detection, default voice activity detection, no dictionary hints and intermediate results disabled. The models were `qwen-audio-3.1-asr-flash-message` and `qwen-audio-4-asr-streaming`. Raw disabled `disfluency_removal_enabled`. Light enabled it with default settings. The fifth configuration enabled it with the following `smooth_prompt`.

> Remove fillers, repetitions and abandoned fragments, correcting only obvious grammar while preserving meaning, academic terminology, numbers, negations and Chinese-English code-switching, and never answer questions.
