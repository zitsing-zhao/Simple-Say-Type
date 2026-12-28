# Results: SenseVoice Small and TinyASR

28 December 2026. Intel Core Ultra 9 185H (16 cores, 22 threads), 31.5 GB, Windows 11, on mains power, CPU only.
TinyASR `39021c5`, models `7a22af6`. SenseVoice Small Q8_0 through the app's code at `eb594b6`.

## Recommendation

**Keep SenseVoice as the default. Do not integrate TinyASR now.** TinyASR is much lighter, but it makes more mistakes in
Chinese and in accented or mixed conversation, and it needs to be told the language first.

| | SenseVoice | TinyASR |
|---|--:|--:|
| Model file (download) | 241 MiB | 32 MiB English + 36 MiB Chinese + 6 MiB language detection and VAD |
| Private memory, loaded | 248 MB | 64 MB for one language, 122 MB for both and language detection |
| Decode 5-10 s of audio, p50 / p95 | 363 / 560 ms | 123 / 151 ms |
| Key to final text, live, p50 / p95 (45 clips) | 307 / 726 ms | 184 / 331 ms; 290 / 481 ms with second pass |
| First caption after speech starts, p50 / p95 | 724 / 1492 ms | 604 / 1587 ms |
| CPU time per second of live dictation | 1400 ms | 444 ms |
| Error, read Chinese (30 clips) | **5.3%** | 7.7% |
| Error, mixed conversation (30) | **11.4%** | 17.6% |
| Error, accented English conversation (15) | **17.6%** | 32.4% |
| Error, read English (30) | 11.1% | 9.6% (within noise) |
| Technical terms, synthetic speech (36) | 19 | 29; 33 with its phrase list |

## What to improve in the app, best first

1. **Repair Latin words (largest accuracy gain found).** SenseVoice's number formatting (`itn = On`, which the app needs
   for punctuation) damages Latin words: "assemblymbly", "parentsent", "opport", "TypeSscript". With formatting off the same
   audio gives "assembly", "parents", "opportunity", "typescript". Keeping the formatted text and taking only its Latin
   words from a second, unformatted pass cut mixed-conversation errors from 11.4% to 9.3% and raised technical terms
   from 19 to 25 of 36. Over 136 clips, 19 got better, 6 worse, 111 did not change; pure Chinese text is untouched.
   `repair()` in `score.py` is the tested rule. The cost is one more decode (about 0.4 s for 5-10 s of audio), so run it
   only for the final text, only when it contains Latin words, and preferably in the pause before the key. That delay has
   not been measured live, and the rule was chosen and tested on the same clips.
2. **Unload the model when idle, 10 minutes by default** (now: never). It returns about 245 MB of private memory.
   Reloading took 440 ms (median of 3), and the app already preloads when recording starts, while a first caption needs about 0.7 s of
   speech anyway. The file was in the Windows cache here; test a cold disk first. Trimming the working set instead only
   moves the number in Task Manager: private memory stays at 249 MB.
3. **Vocabulary.** The SenseVoice engine takes no word list. Its CTC scores are already on the host, so a biased search is
   possible, but means patching `transcribe.cpp`. Item 1 comes first because it is simpler. If a bias is added later, TinyASR
   shows the risk: at its default strength (1.5) a list of absent terms wrote none of them in 120 clips; at 3 it
   wrote 6, at 5 it wrote 188 and errors rose to 58%.
4. **Keep the 150 ms tail for now.** No clip of 24 lost accuracy when the recording ended at or after the last word;
   3 did at 150 ms before it. So 150 ms covers a key released up to 150 ms early. "150-400 ms, stop after 80 ms of quiet"
   would cut the clips still clipped at 200 ms early from 100% to 12%, but holds the microphone longer while someone is
   still speaking, which is the case that made 200 ms catch the next word. First log locally how often speech is still
   active when the tail ends; the release times here are assumed, not observed.
5. **CPU use.** Live SenseVoice keeps about 1.4 cores busy because it re-decodes the open sentence. Two threads instead of
   four used 25% less CPU per decode but took 43% longer. Worth trying for captions only, or on battery.

Look at TinyASR again if a low-memory or English-only option is wanted, or when a better Chinese model appears. Its licence
(GPL-3.0-or-later) can be combined with the app's AGPL-3.0; its credits and source would have to ship too.

## Limits

- Small samples: 6-30 clips per set. p95 of the live run rests on 45 clips. Look at the intervals, not only the averages.
- One PC. No battery run and no low-end CPU.
- No real dictation: FLEURS is read speech, ASCEND is conversation, and technical terms are Windows' synthetic voices.
  Both engines may have seen public corpora in training.
- TinyASR was given the right language. `tinylid` picked it correctly for all 60 read clips and 29 of 30 talk clips when it
  heard everything, but called 7 of 38 mixed clips English. After 1 s many read clips had not started speaking yet.
- Error rates count what a person may not mind ("web socket" for "WebSocket"). Punctuation is not scored.
- Noise, quiet speech, pauses and cuts are generated from the FLEURS clips. Cut points use an energy detector.
- Whether the number-formatting damage is in SenseVoice itself or in this conversion is unknown. It is not a
  CPU-kernel fault: 131 of 138 clips were identical with the plain x64 kernels, and errors were about the same.
- First-run mistakes were corrected before these numbers: one live block ran beside the lead's tests and one thread test
  beside our scoring (both repeated), and TinyASR's second pass first ran greedy instead of beam 4 (all repeated).

## All tables

#### Final text, whole recording (error %, 95% bootstrap interval)

| Set | Clips | Ref tokens | SenseVoice | TinyASR second pass | Paired difference (Tiny - SV) |
|---|--:|--:|--:|--:|--:|
| read-en | 30 | 602 | 11.1 (7.1-16.4) | 9.6 (5.6-15.2) | -1.5 (-3.0 to +0.0) |
| read-zh | 30 | 906 | 5.3 (3.5-7.2) | 7.7 (5.3-10.3) | +2.4 (+0.9 to +4.0) |
| talk-zh | 15 | 249 | 6.4 (3.0-10.0) | 8.0 (4.1-11.9) | +1.6 (-0.8 to +5.1) |
| talk-mixed | 30 | 472 | 11.4 (8.1-15.1) | 17.6 (12.8-22.7) | +6.1 (+2.7 to +10.3) |
| talk-en | 15 | 148 | 17.6 (9.9-26.2) | 32.4 (21.9-44.2) | +14.9 (+7.1 to +22.0) |
| tech-en | 8 | 98 | 18.4 (12.7-24.4) | 13.3 (6.9-20.8) | -5.1 (-7.3 to -2.2) |
| tech-mixed | 8 | 107 | 9.3 (5.4-13.6) | 8.4 (2.6-15.8) | -0.9 (-4.9 to +2.9) |
| quiet-en | 12 | 254 | 11.0 (4.4-22.7) | 10.2 (3.4-21.4) | -0.8 (-3.5 to +1.9) |
| babble5dB-en | 12 | 254 | 28.0 (16.8-40.2) | 29.1 (15.3-46.7) | +1.2 (-9.7 to +16.6) |
| hiss10dB-en | 12 | 254 | 12.2 (5.0-23.8) | 13.8 (6.2-26.1) | +1.6 (-2.3 to +5.1) |
| pause3s-en | 6 | 254 | 13.8 (7.2-23.9) | 9.4 (3.1-16.9) | -4.3 (-8.5 to +0.0) |
| quiet-zh | 12 | 324 | 5.2 (2.2-8.6) | 6.5 (2.6-10.9) | +1.2 (-1.0 to +4.1) |
| babble5dB-zh | 12 | 324 | 36.4 (19.2-54.5) | 37.3 (18.8-56.6) | +0.9 (-14.9 to +15.5) |
| hiss10dB-zh | 12 | 324 | 7.4 (3.8-11.0) | 11.4 (6.7-15.9) | +4.0 (+1.0 to +7.4) |
| pause3s-zh | 6 | 324 | 6.5 (3.0-9.9) | 8.6 (5.0-12.8) | +2.2 (-0.3 to +5.4) |

#### Latin words inside Chinese sentences

| Set | Latin words | SenseVoice found | TinyASR found |
|---|--:|--:|--:|
| talk-mixed | 64 | 62% | 69% |
| tech-mixed | 15 | 47% | 67% |

#### Technical terms (16 synthetic clips, 36 terms)

| | Terms right |
|---|--:|
| SenseVoice | 19/36 |
| TinyASR | 29/36 |
| TinyASR + its phrase list | 33/36 |

#### Decode time, whole recording after the stop key (ms)

| Audio | Clips | SenseVoice p50 / p95 | TinyASR second pass p50 / p95 |
|---|--:|--:|--:|
| 0-5 s | 97 | 251 / 311 | 82 / 110 |
| 5-10 s | 220 | 363 / 560 | 123 / 151 |
| 10-15 s | 134 | 531 / 683 | 142 / 239 |
| 15-40 s | 11 | 980 / 1100 | 209 / 286 |

CPU time per second of audio, one pass: SenseVoice 188 ms, TinyASR 42 ms

#### Where the recording is cut, against the end of the last word

Clips that lose accuracy compared with the same clip cut at +300 ms, of 24 (12 English, 12 Chinese).

| Engine | -300 | -200 | -150 | -100 | -50 | +0 | +50 | +100 | +150 |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| SenseVoice | 4 | 4 | 3 | 2 | 1 | 0 | 0 | 0 | 0 |
| TinyASR | 5 | 4 | 3 | 1 | 0 | 0 | 0 | 0 | 0 |

#### Tail policies, simulated on 60 read clips (key released d ms from the end of the last word)

| Policy | d=-300 | d=-200 | d=-100 | d=+0 | d=+300 | Mean wait |
|---|--:|--:|--:|--:|--:|--:|
| fixed 150 ms (now) | 100% | 100% | 0% | 0% | 0% | 150 ms |
| fixed 300 ms | 0% | 0% | 0% | 0% | 0% | 300 ms |
| 60-400 ms, stop after 80 ms quiet | 48% | 32% | 10% | 0% | 0% | 173 ms |
| 60-400 ms, stop after 160 ms quiet | 17% | 10% | 5% | 0% | 0% | 257 ms |
| 150-400 ms, stop after 80 ms quiet | 37% | 12% | 0% | 0% | 0% | 225 ms |
| 150-400 ms, stop after 160 ms quiet | 12% | 5% | 0% | 0% | 0% | 282 ms |

Cells: share of clips still cut before the last word ended.

#### Real-time feed (200 ms frames, key released 150 ms after the last word)

| | SenseVoice | TinyASR live | TinyASR live + second pass |
|---|--:|--:|--:|
| Clips | 45 | 45 | 45 |
| First caption after speech starts, p50 / p95 ms | 724 / 1492 | 604 / 1587 | same |
| Clips with no caption before the key | 0 | 0 | same |
| Time between caption changes, p50 / p95 ms | 498 / 898 | 398 / 617 | same |
| Key to final text, p50 / p95 ms | 307 / 726 | 184 / 331 | 290 / 481 |
| Same after a 1 s pause (n=15), p50 / p95 ms | 189 / 488 | 133 / 275 | |
| CPU time per second of audio, ms | 1400 | 444 | |
| Error %, read-en (n=15) | 11.0 | 10.6 | 11.3 |
| Error %, read-zh (n=15) | 6.3 | 8.0 | 8.0 |
| Error %, talk-mixed (n=15) | 14.4 | 19.7 | 19.7 |

#### tinylid, Chinese or English (oracle for mixed clips: Chinese)

| Heard | Clips | Read right | Talk right | Mixed as Chinese | p50 / p95 ms |
|---|--:|--:|--:|--:|--:|
| 1 s | 136 | 16/60 | 27/30 | 32/38 | 4 / 5 |
| 2 s | 136 | 52/60 | 30/30 | 28/38 | 8 / 9 |
| all | 136 | 60/60 | 29/30 | 31/38 | 21 / 45 |

#### Memory, sv (median of 3 fresh processes)

| Step | Working set MB | Private MB | Peak MB | Step ms |
|---|--:|--:|--:|--:|
| loaded | 254 | 248 | 270 | 452 |
| decode0 | 258 | 249 | 327 | 969 |
| decode1 | 258 | 250 | 327 | 911 |
| decode2 | 258 | 249 | 327 | 914 |
| working set emptied | 0 | 249 | 327 | 0 |
| idle 5 s after emptying | 0 | 249 | 327 | 0 |
| first decode after emptying | 246 | 249 | 327 | 911 |
| second decode after emptying | 246 | 249 | 327 | 922 |
| unloaded | 5 | 4 | 327 | 0 |
| reloaded | 250 | 249 | 327 | 440 |
| first decode after reload | 251 | 249 | 327 | 873 |
| process start | 8 | 1 | 8 | 0 |

#### Memory, tiny (median of 3 fresh processes)

| Step | Working set MB | Private MB | Peak MB | Step ms |
|---|--:|--:|--:|--:|
| loaded | 67 | 64 | 75 | 163 |
| decode0 | 73 | 72 | 100 | 268 |
| decode1 | 74 | 72 | 100 | 266 |
| decode2 | 74 | 73 | 102 | 270 |
| second language model loaded too | 122 | 118 | 124 | 146 |
| and tinylid | 126 | 122 | 130 | 0 |
| unloaded | 12 | 11 | 130 | 0 |
| process start | 4 | 1 | 4 | 0 |

#### Threads, 60 read clips (median decode ms / CPU ms per second of audio)

| Threads | SenseVoice | TinyASR |
|--:|--:|--:|
| 1 | 926 / 103 | 236 / 29 |
| 2 | 567 / 123 | 157 / 32 |
| 4 | 396 / 165 | 116 / 42 |
| 6 | 364 / 233 | 111 / 48 |

#### What changes SenseVoice's errors (engine called directly, whole clip)

| Set | base | noitn | zh | pad0 | x64 |
|---|--:|--:|--:|--:|--:|
| read-en (30) | 9.6 | 10.1 | 10.1 | 9.5 | 9.8 |
| read-zh (30) | 5.4 | 5.4 | 5.3 | 5.5 | 5.4 |
| talk-zh (15) | 6.4 | 6.4 | 6.4 | 6.8 | 6.4 |
| talk-mixed (30) | 11.4 | 9.3 | 11.7 | 11.4 | 11.4 |
| talk-en (15) | 17.6 | 18.2 | 27.7 | 18.9 | 16.9 |
| tech-en (8) | 18.4 | 16.3 | 17.3 | 19.4 | 18.4 |
| tech-mixed (8) | 9.3 | 7.5 | 8.4 | 9.3 | 9.3 |

#### Repairing Latin words from a second pass without number formatting

| | now | take plain words | only if 50% alike | TinyASR second pass |
|---|--:|--:|--:|--:|
| error %, read-en (30) | 9.6 | 9.8 | 9.8 | 9.6 |
| error %, read-zh (30) | 5.4 | 5.4 | 5.4 | 7.7 |
| error %, talk-zh (15) | 6.4 | 6.4 | 6.4 | 8.0 |
| error %, talk-mixed (30) | 11.4 | 9.3 | 9.3 | 17.6 |
| error %, talk-en (15) | 17.6 | 16.9 | 16.9 | 32.4 |
| error %, tech-en (8) | 18.4 | 16.3 | 16.3 | 13.3 |
| error %, tech-mixed (8) | 9.3 | 7.5 | 8.4 | 8.4 |
| technical terms right, of 36 | 19 | 25 | 24 | 29 |

Clips better / worse / same after taking plain words: 19 / 6 / 111. Clips whose text has a Latin word: 93 of 136.

#### TinyASR phrase-list strength

| Strength | Terms right | Clips changed by a list of absent terms | Absent terms written | Error % on those clips |
|--:|--:|--:|--:|--:|
| 1.5 | 33/36 | 7/120 | 0 | 11.7 |
| 3 | 36/36 | 20/120 | 6 | 12.8 |
| 5 | 36/36 | 90/120 | 188 | 58.3 |
| 8 | 36/36 | 120/120 | 482 | 170.0 |
| off | | | | 11.7 |
