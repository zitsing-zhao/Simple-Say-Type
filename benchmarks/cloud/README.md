# Cloud speech recognition: Groq Whisper, 2026-12-29

Question: should dictation send audio to Groq instead of recognising it on the PC? **Not on these results.**

`groq.py` sends public or synthetic benchmark clips one at a time and records text and wait; `score.py` scores them with
the metric of `benchmarks/asr/score.py` next to the Wave 3 local results. Prompt as in `asr_groq.rs`, language detected.

| Error % (clips) | SenseVoice | Fun-ASR Nano | Parakeet EN | Whisper v3 turbo | Whisper v3 |
|---|--:|--:|--:|--:|--:|
| English, read, conversation, terms (37) | 14.7 | 10.6 | 12.1 | 13.2 | 13.9 |
| Chinese with English words (28) | 11.6 | 6.8 | - | 14.6 | 16.3 |
| All (65) | 13.3 | 9.0 | - | 13.8 | 14.9 |
| Technical terms right, of 36 | 19 | 31 | English only | 33 | 31 |

- The 95% intervals of SenseVoice and Whisper overlap in every row.
- English conversation (15 clips) without the bilingual prompt and with `language=en`: turbo 26.4 -> 21.6, v3 29.1 -> 20.3
  (SenseVoice 17.6). Much of what is left is Whisper dropping repeats or correcting grammar, and mistakes in the reference.
- In mixed speech Whisper sometimes translates or invents: "play basketball" became "为啥玩游戏", "history老师" "历史学生".
- Upload to answer, kept-open connection, 59 clips: turbo 757 / 1394 ms, v3 600 / 1176 ms (p50 / p95). Clips of
  40-44 s took 2.2-3.8 s and of 101 s 5.0-20.4 s. Free plan, one evening, one location in Europe.
- Free plan limits seen in the answers: 100 requests a day per model and account, also for the polish model.

Not covered: pure Chinese, a real microphone, the paid plan, the user's own voice.
